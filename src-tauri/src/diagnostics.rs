//! Checks for the parts of a phone that can't be tested anywhere else.

use std::time::{Duration, Instant};

use serde_json::Value;
use tauri::{AppHandle, Emitter};
use tauri_plugin_native_platform::NativePlatformExt;

use crate::commands::Failure;

/// Makes a real HTTPS request, proving the certificate checker was set up.
#[tauri::command]
pub async fn check_https(server: String) -> Result<String, Failure> {
    let host = server
        .trim()
        .trim_start_matches("https://")
        .trim_end_matches('/');
    let started = Instant::now();
    let reply: Value = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(10))
        .build()?
        .get(format!("https://{host}/_matrix/client/versions"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let versions = reply["versions"].as_array().map_or(0, Vec::len);
    Ok(format!(
        "{versions} Matrix versions in {} ms",
        started.elapsed().as_millis()
    ))
}

#[tauri::command(async)]
pub fn check_storage(app: AppHandle) -> Result<bool, Failure> {
    const KEY: &str = "diagnostics";
    let platform = app.native_platform();
    platform.set_secret(KEY, "round trip")?;
    let kept = platform.secret(KEY)?.as_deref() == Some("round trip");
    platform.remove_secret(KEY)?;
    Ok(kept && platform.secret(KEY)?.is_none())
}

/// Follows the link a sign-in page would use to come back. `returned` fires if it worked.
#[tauri::command(async)]
pub fn check_return_link(app: AppHandle) -> Result<(), Failure> {
    Ok(app.native_platform().visit_return_link()?)
}

/// Tells the page a link came back, without passing the link on: it can carry sign-in codes.
pub fn watch_return_link(app: &AppHandle) {
    let handle = app.clone();
    let watching = app.native_platform().on_return(move |_url| {
        let _ = handle.emit("returned", ());
    });
    if let Err(error) = watching {
        eprintln!("return links are unavailable: {error}");
    }
}
