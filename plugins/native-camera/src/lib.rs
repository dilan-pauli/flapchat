//! A native camera preview that sits underneath a transparent webview.
//!
//! The webview draws the controls and the caption. The photo itself stays native from the
//! shutter until [`NativeCamera::compose`] hands the finished JPEG to Rust.

use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use tauri::{
    Manager, Runtime,
    plugin::{Builder, TauriPlugin},
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[cfg(mobile)]
    #[error(transparent)]
    Native(#[from] tauri::plugin::mobile::PluginInvokeError),
    #[error("the camera returned a damaged photo")]
    Encoding(#[from] base64::DecodeError),
    #[error("the native camera is only available on phones")]
    Unsupported,
}

/// A caption already rendered to a transparent PNG as wide as the screen.
#[derive(Debug, Clone)]
pub struct Caption {
    pub png: Vec<u8>,
    /// Top edge of the caption as a fraction of the photo height.
    pub top: f32,
}

#[derive(Serialize)]
#[cfg_attr(not(mobile), allow(dead_code))]
struct ComposeArgs {
    id: u32,
    caption: Option<String>,
    top: f32,
}

#[derive(Deserialize)]
#[cfg_attr(not(mobile), allow(dead_code))]
struct ComposeReply {
    jpeg: String,
    width: u32,
    height: u32,
}

#[derive(Debug, Clone)]
pub struct Photo {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub struct NativeCamera<R: Runtime> {
    #[cfg(mobile)]
    handle: tauri::plugin::PluginHandle<R>,
    #[cfg(not(mobile))]
    _runtime: std::marker::PhantomData<fn() -> R>,
}

impl<R: Runtime> NativeCamera<R> {
    /// Burns the caption into the shot and returns the finished JPEG. The shot is consumed.
    ///
    /// Safe to call straight after the shutter: it waits for the full-quality capture.
    pub async fn compose(&self, id: u32, caption: Option<Caption>) -> Result<Photo, Error> {
        let args = ComposeArgs {
            id,
            top: caption.as_ref().map_or(0.0, |c| c.top),
            caption: caption.map(|c| BASE64_STANDARD.encode(c.png)),
        };
        let reply = self.call_compose(args).await?;
        Ok(Photo {
            jpeg: BASE64_STANDARD.decode(reply.jpeg)?,
            width: reply.width,
            height: reply.height,
        })
    }

    #[cfg(mobile)]
    async fn call_compose(&self, args: ComposeArgs) -> Result<ComposeReply, Error> {
        Ok(self.handle.run_mobile_plugin_async("compose", args).await?)
    }

    #[cfg(not(mobile))]
    async fn call_compose(&self, _args: ComposeArgs) -> Result<ComposeReply, Error> {
        Err(Error::Unsupported)
    }
}

pub trait NativeCameraExt<R: Runtime> {
    fn native_camera(&self) -> &NativeCamera<R>;
}

impl<R: Runtime, T: Manager<R>> NativeCameraExt<R> for T {
    fn native_camera(&self) -> &NativeCamera<R> {
        self.state::<NativeCamera<R>>().inner()
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("native-camera")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            let camera = NativeCamera {
                handle: api.register_android_plugin("viewonce.camera", "CameraPlugin")?,
            };
            #[cfg(target_os = "ios")]
            compile_error!("the iOS camera layer has not been written yet");
            #[cfg(not(mobile))]
            let camera = {
                let _ = api;
                NativeCamera::<R> {
                    _runtime: std::marker::PhantomData,
                }
            };
            app.manage(camera);
            Ok(())
        })
        .build()
}
