mod commands;
mod diagnostics;
mod snaps;

use snaps::Snaps;
use tauri::http::{Response, StatusCode, header};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_native_camera::init())
        .plugin(tauri_plugin_native_platform::init())
        .manage(Snaps::default())
        // Photos reach the page as ordinary images. The browser decodes them off the main thread,
        // and they skip the message bridge, which on Android turns bytes into JSON.
        .register_uri_scheme_protocol("snap", |context, request| {
            use tauri::Manager;
            let id = request.uri().path().trim_start_matches('/');
            let photo = context.app_handle().state::<Snaps>().photo(id);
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
            diagnostics::watch_return_link(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::identity,
            commands::send_snap,
            commands::inbox,
            commands::reveal,
            commands::burn,
            diagnostics::check_https,
            diagnostics::check_storage,
            diagnostics::check_return_link,
        ])
        .run(tauri::generate_context!())
        .expect("the app could not start");
}
