//! What the page can ask for.

use std::sync::Arc;

use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use snap_core::{
    Account, Browser, Error, OwnedEventId, OwnedRoomId, OwnedUserId, Person, ServerInfo,
};
use tauri::{AppHandle, State};
use tauri_plugin_native_camera::{Caption, NativeCameraExt};
use tauri_plugin_native_platform::NativePlatformExt;

use crate::session::{Everything, Session};

/// What the page sees when something fails: one sentence, ready to show.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    message: String,
    needs_client_id: bool,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        tracing::warn!(error = error.detail(), "a request failed");
        Self {
            needs_client_id: matches!(error, Error::NeedsClientId),
            message: error.to_string(),
        }
    }
}

type Answer<T = ()> = Result<T, Failure>;

fn unexpected(error: impl std::error::Error) -> Failure {
    Error::Other(error.to_string()).into()
}

fn account(session: &Session) -> Answer<Arc<Account>> {
    session.account().ok_or_else(|| Error::SignedOut.into())
}

#[derive(Serialize)]
pub struct About {
    name: String,
    version: String,
}

#[tauri::command(async)]
pub fn about(app: AppHandle) -> Answer<About> {
    Ok(About {
        name: app.native_platform().identity().map_err(unexpected)?.name,
        version: app.package_info().version.to_string(),
    })
}

#[tauri::command]
pub async fn state(session: State<'_, Session>) -> Answer<Everything> {
    Ok(session.everything().await)
}

/// Tries again to open an account that wouldn't.
#[tauri::command]
pub async fn restore(session: State<'_, Session>) -> Answer {
    session.restore().await;
    Ok(())
}

// Signing in ----------------------------------------------------------------------------------

#[tauri::command]
pub async fn find_server(session: State<'_, Session>, typed: String) -> Answer<ServerInfo> {
    Ok(session.sign_in().await?.find_server(&typed).await?)
}

#[tauri::command]
pub async fn sign_in(session: State<'_, Session>, username: String, password: String) -> Answer {
    let sign_in = session.sign_in().await?;
    let account = sign_in.with_password(&username, &password).await?;
    session.adopt(account).await;
    Ok(())
}

/// Opens the server's own sign-in page. The answer arrives later, with the link back.
#[tauri::command]
pub async fn sign_in_with_browser(
    app: AppHandle,
    session: State<'_, Session>,
    how: Browser,
) -> Answer {
    let page = session.sign_in().await?.with_browser(how).await?;
    session.went_to_browser().await;
    let opened = tauri::async_runtime::spawn_blocking(move || {
        app.native_platform().open_browser(page.as_str())
    });
    if let Err(error) = opened.await.map_err(unexpected)? {
        session.cancel_sign_in().await?;
        return Err(unexpected(error));
    }
    Ok(())
}

#[tauri::command]
pub async fn cancel_sign_in(session: State<'_, Session>) -> Answer {
    Ok(session.cancel_sign_in().await?)
}

#[tauri::command]
pub async fn sign_out(session: State<'_, Session>) -> Answer {
    Ok(session.sign_out().await?)
}

#[tauri::command]
pub async fn create_recovery_key(session: State<'_, Session>) -> Answer<String> {
    Ok(account(&session)?.create_recovery_key().await?)
}

#[tauri::command]
pub async fn use_recovery_key(session: State<'_, Session>, key: String) -> Answer {
    Ok(account(&session)?.use_recovery_key(&key).await?)
}

// Photos --------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct CaptionInput {
    /// Base64, because Android's bridge can't carry raw bytes.
    png: String,
    top: f32,
}

/// Finishes the photo and queues it. The page doesn't wait for this: it is already back at the
/// camera.
#[tauri::command]
pub async fn send_photo(
    app: AppHandle,
    session: State<'_, Session>,
    shot: u32,
    caption: Option<CaptionInput>,
    to: Vec<OwnedUserId>,
    seconds: u32,
) -> Answer {
    let account = account(&session)?;
    let caption = caption
        .map(|c| {
            BASE64_STANDARD
                .decode(c.png)
                .map(|png| Caption { png, top: c.top })
        })
        .transpose()
        .map_err(unexpected)?;
    let photo = app
        .native_camera()
        .compose(shot, caption)
        .await
        .map_err(unexpected)?;
    Ok(account.send(photo.jpeg, seconds, to).await?)
}

#[tauri::command]
pub async fn retry(session: State<'_, Session>, to: OwnedUserId) -> Answer {
    Ok(account(&session)?.retry(&to).await?)
}

#[tauri::command]
pub async fn discard_failed(session: State<'_, Session>, to: OwnedUserId) -> Answer {
    Ok(account(&session)?.discard_failed(&to).await?)
}

/// Must return true before a photo is shown, which happens once for each.
#[tauri::command]
pub async fn reveal(session: State<'_, Session>, id: OwnedEventId) -> Answer<bool> {
    Ok(account(&session)?.reveal(&id).await?)
}

#[tauri::command]
pub fn close(session: State<Session>, id: OwnedEventId) -> Answer {
    account(&session)?.close(&id);
    Ok(())
}

// Friends -------------------------------------------------------------------------------------

#[tauri::command]
pub async fn find_people(session: State<'_, Session>, typed: String) -> Answer<Vec<Person>> {
    Ok(account(&session)?.search(&typed).await?)
}

#[tauri::command]
pub async fn add_friend(session: State<'_, Session>, id: OwnedUserId) -> Answer {
    Ok(account(&session)?.add_friend(&id).await?)
}

#[tauri::command]
pub async fn remove_friend(session: State<'_, Session>, id: OwnedUserId, block: bool) -> Answer {
    Ok(account(&session)?.remove_friend(&id, block).await?)
}

#[tauri::command]
pub async fn accept_invite(session: State<'_, Session>, room: OwnedRoomId) -> Answer {
    Ok(account(&session)?.accept(&room).await?)
}

#[tauri::command]
pub async fn decline_invite(session: State<'_, Session>, room: OwnedRoomId, block: bool) -> Answer {
    Ok(account(&session)?.decline(&room, block).await?)
}

// Coming and going ----------------------------------------------------------------------------

#[tauri::command]
pub fn set_awake(session: State<Session>, awake: bool) {
    if let Some(account) = session.account() {
        account.set_awake(awake);
    }
}

#[tauri::command]
pub fn network_changed(session: State<Session>) {
    if let Some(account) = session.account() {
        account.network_changed();
    }
}
