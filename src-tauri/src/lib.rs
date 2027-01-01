mod commands;
mod live;
#[cfg(target_os = "android")]
mod push;
mod session;

use std::sync::Once;

use live::LIVE;
use session::Session;
use snap_core::EventId;
use tauri::http::{Response, StatusCode, header};
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

/// The Matrix library is kept quiet: it mentions people and rooms.
fn log_to_phone() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let filter = Targets::new()
            .with_target("snap_core", tracing::Level::INFO)
            .with_target("client_lib", tracing::Level::INFO)
            .with_target("matrix_sdk", tracing::Level::ERROR);
        let output = tracing_subscriber::fmt::layer()
            .without_time()
            .with_ansi(false);
        tracing_subscriber::registry()
            .with(output)
            .with(filter)
            .init();
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    log_to_phone();
    tauri::Builder::default()
        .plugin(tauri_plugin_native_camera::init())
        .plugin(tauri_plugin_native_platform::init())
        // Photos reach the page as ordinary images. The browser decodes them off the main thread,
        // and they skip the message bridge, which on Android turns bytes into JSON.
        .register_uri_scheme_protocol("snap", |_, request| {
            let id = request.uri().path().trim_start_matches('/');
            let id = percent_encoding::percent_decode_str(id).decode_utf8_lossy();
            let photo = EventId::parse(&*id)
                .ok()
                .and_then(|id| LIVE.account()?.photo(&id));
            let response = Response::builder().header(header::CACHE_CONTROL, "no-store");
            match photo {
                Some(jpeg) => response
                    .header(header::CONTENT_TYPE, "image/jpeg")
                    .body(jpeg.to_vec()),
                None => response.status(StatusCode::NOT_FOUND).body(Vec::new()),
            }
            .expect("static headers are valid")
        })
        .setup(|app| {
            Session::begin(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::about,
            commands::state,
            commands::restore,
            commands::find_server,
            commands::sign_in,
            commands::sign_in_with_browser,
            commands::cancel_sign_in,
            commands::sign_out,
            commands::create_recovery_key,
            commands::use_recovery_key,
            commands::send_photo,
            commands::retry,
            commands::discard_failed,
            commands::reveal,
            commands::close,
            commands::find_people,
            commands::add_friend,
            commands::remove_friend,
            commands::accept_invite,
            commands::decline_invite,
            commands::network_changed,
        ])
        .run(tauri::generate_context!())
        .expect("the app could not start");
}
