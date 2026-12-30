use std::sync::atomic::{AtomicU32, Ordering};

use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_native_camera::{Caption, NativeCameraExt};
use tauri_plugin_native_platform::{Identity, NativePlatformExt};

use crate::snaps::{Snaps, Summary};

/// What the page sees when something fails: one sentence, ready to show.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Failure(String);

impl<E: std::error::Error> From<E> for Failure {
    fn from(error: E) -> Self {
        Self(error.to_string())
    }
}

#[derive(Deserialize)]
pub struct CaptionInput {
    /// Base64, because Android's bridge can't carry raw bytes.
    png: String,
    top: f32,
}

#[tauri::command(async)]
pub fn identity(app: AppHandle) -> Result<Identity, Failure> {
    Ok(app.native_platform().identity()?)
}

/// Finishes the photo and sends it. The page doesn't wait for this: it is already back at the
/// camera. For now every snap loops straight back to this phone's own inbox.
#[tauri::command]
pub async fn send_snap(
    app: AppHandle,
    shot: u32,
    caption: Option<CaptionInput>,
    to: Vec<String>,
    seconds: u32,
) -> Result<(), Failure> {
    static NEXT: AtomicU32 = AtomicU32::new(1);

    let caption = caption
        .map(|c| {
            Ok::<_, base64::DecodeError>(Caption {
                png: BASE64_STANDARD.decode(c.png)?,
                top: c.top,
            })
        })
        .transpose()?;
    let photo = app.native_camera().compose(shot, caption).await?;
    let snaps = app.state::<Snaps>();
    for name in to {
        let id = NEXT.fetch_add(1, Ordering::Relaxed).to_string();
        snaps.add(
            Summary {
                id,
                from: name,
                seconds,
                opened: false,
            },
            photo.jpeg.clone(),
        );
    }
    app.emit("inbox-changed", ())?;
    Ok(())
}

#[tauri::command]
pub fn inbox(snaps: State<Snaps>) -> Vec<Summary> {
    snaps.unopened()
}

/// Must succeed before the photo is shown, so a snap can never be opened twice.
#[tauri::command]
pub fn reveal(snaps: State<Snaps>, id: String) -> bool {
    snaps.reveal(&id)
}

#[tauri::command]
pub fn burn(app: AppHandle, snaps: State<Snaps>, id: String) -> Result<(), Failure> {
    snaps.burn(&id);
    app.emit("inbox-changed", ())?;
    Ok(())
}
