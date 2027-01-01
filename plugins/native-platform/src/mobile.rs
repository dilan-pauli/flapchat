use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{
    Runtime,
    ipc::{Channel, InvokeResponseBody},
    plugin::{PluginApi, PluginHandle},
};

use crate::Error;

pub(crate) struct Backend<R: Runtime>(PluginHandle<R>);

#[derive(Serialize)]
struct ReturnArgs {
    handler: Channel,
}

#[derive(Deserialize)]
struct Returned {
    url: String,
}

impl<R: Runtime> Backend<R> {
    pub fn new(api: PluginApi<R, ()>) -> Result<Self, Error> {
        #[cfg(target_os = "android")]
        let handle = api.register_android_plugin("viewonce.platform", "PlatformPlugin")?;
        #[cfg(target_os = "ios")]
        compile_error!("the iOS platform layer has not been written yet");
        Ok(Self(handle))
    }

    pub fn open_browser(&self, url: &str) -> Result<(), Error> {
        Ok(self
            .0
            .run_mobile_plugin("openBrowser", json!({ "url": url }))?)
    }

    pub fn on_return(&self, handler: impl Fn(String) + Send + Sync + 'static) -> Result<(), Error> {
        let handler = Channel::new(move |body| {
            if let InvokeResponseBody::Json(body) = body
                && let Ok(returned) = serde_json::from_str::<Returned>(&body)
            {
                handler(returned.url);
            }
            Ok(())
        });
        Ok(self
            .0
            .run_mobile_plugin("onReturn", ReturnArgs { handler })?)
    }
}
