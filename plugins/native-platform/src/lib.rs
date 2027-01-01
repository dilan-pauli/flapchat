//! The parts of the operating system the app needs besides the camera: build identity, secret
//! storage, notifications, and the browser round trip for sign-in.
//!
//! The functions here work even when a push has started the app with nothing on screen. What needs
//! a screen is on [`NativePlatform`].

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{
    Manager, Runtime,
    plugin::{Builder, TauriPlugin},
};

#[cfg(target_os = "android")]
mod android;
#[cfg(not(mobile))]
mod desktop;
#[cfg(mobile)]
mod mobile;

#[cfg(target_os = "android")]
use android as phone;
#[cfg(not(mobile))]
use desktop::{self as phone, Backend};
#[cfg(mobile)]
use mobile::Backend;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[cfg(mobile)]
    #[error(transparent)]
    Native(#[from] tauri::plugin::mobile::PluginInvokeError),
    #[cfg(target_os = "android")]
    #[error("Android answered with an error: {0}")]
    Android(String),
    #[cfg(target_os = "android")]
    #[error("the app hasn't been started properly")]
    NotStarted,
    #[error("not available on this platform")]
    Unsupported,
}

/// Who this build says it is. Fixed when the app is built and never written in the source.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub name: String,
    pub id: String,
    /// Shown by servers at sign-in, and must match [`Identity::return_scheme`].
    pub website: String,
    /// Scheme of the link that brings the browser back to the app.
    pub return_scheme: String,
    /// Passes notifications on from Matrix servers to phones' push services.
    pub push_relay: String,
}

impl Identity {
    /// Where OAuth servers send people back to. Private-use schemes carry no host.
    pub fn return_url(&self) -> String {
        format!("{}:/oauth", self.return_scheme)
    }
}

pub fn identity() -> Result<Identity, Error> {
    phone::identity()
}

/// Where the app keeps its files. No other app can read them.
pub fn folder() -> Result<PathBuf, Error> {
    phone::folder()
}

/// Reads a value kept in the phone's hardware-backed storage.
pub fn secret(key: &str) -> Result<Option<String>, Error> {
    phone::secret(key)
}

pub fn set_secret(key: &str, value: &str) -> Result<(), Error> {
    phone::set_secret(key, value)
}

pub fn remove_secret(key: &str) -> Result<(), Error> {
    phone::remove_secret(key)
}

/// Clears what's showing and tells the push service to send nothing more. For signing out.
pub fn forget_notifications() -> Result<(), Error> {
    phone::forget_notifications()
}

/// What only works while the app is on screen.
pub struct NativePlatform<R: Runtime>(Backend<R>);

impl<R: Runtime> NativePlatform<R> {
    /// Opens a sign-in page in the system browser, on top of the app.
    pub fn open_browser(&self, url: &str) -> Result<(), Error> {
        self.0.open_browser(url)
    }

    /// Calls `handler` with every link that brings someone back from the browser.
    pub fn on_return(&self, handler: impl Fn(String) + Send + Sync + 'static) -> Result<(), Error> {
        self.0.on_return(handler)
    }
}

pub trait NativePlatformExt<R: Runtime> {
    fn native_platform(&self) -> &NativePlatform<R>;
}

impl<R: Runtime, T: Manager<R>> NativePlatformExt<R> for T {
    fn native_platform(&self) -> &NativePlatform<R> {
        self.state::<NativePlatform<R>>().inner()
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("native-platform")
        .setup(|app, api| {
            app.manage(NativePlatform(Backend::new(api)?));
            Ok(())
        })
        .build()
}
