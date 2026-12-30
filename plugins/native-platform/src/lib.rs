//! The parts of the operating system the app needs besides the camera: build identity,
//! secret storage, the browser round trip for sign-in, and TLS setup.

use serde::{Deserialize, Serialize};
use tauri::{
    Manager, Runtime,
    plugin::{Builder, TauriPlugin},
};

#[cfg(target_os = "android")]
mod android_tls;
#[cfg(not(mobile))]
mod desktop;
#[cfg(mobile)]
mod mobile;

#[cfg(not(mobile))]
use desktop::Backend;
#[cfg(mobile)]
use mobile::Backend;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[cfg(mobile)]
    #[error(transparent)]
    Native(#[from] tauri::plugin::mobile::PluginInvokeError),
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
}

impl Identity {
    /// Where OAuth servers send people back to. Private-use schemes carry no host.
    pub fn return_url(&self) -> String {
        format!("{}:/oauth", self.return_scheme)
    }
}

pub struct NativePlatform<R: Runtime>(Backend<R>);

impl<R: Runtime> NativePlatform<R> {
    pub fn identity(&self) -> Result<Identity, Error> {
        self.0.identity()
    }

    /// Reads a value kept in the phone's hardware-backed storage.
    pub fn secret(&self, key: &str) -> Result<Option<String>, Error> {
        self.0.secret(key)
    }

    pub fn set_secret(&self, key: &str, value: &str) -> Result<(), Error> {
        self.0.set_secret(key, value)
    }

    pub fn remove_secret(&self, key: &str) -> Result<(), Error> {
        self.0.remove_secret(key)
    }

    /// Opens a sign-in page in the system browser, on top of the app.
    pub fn open_browser(&self, url: &str) -> Result<(), Error> {
        self.0.open_browser(url)
    }

    /// Opens [`Identity::return_url`] as a browser would. Only useful for checking that it works.
    pub fn visit_return_link(&self) -> Result<(), Error> {
        self.0.visit_return_link()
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
