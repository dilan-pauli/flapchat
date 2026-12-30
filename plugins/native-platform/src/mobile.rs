use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{
    Runtime,
    ipc::{Channel, InvokeResponseBody},
    plugin::{PluginApi, PluginHandle},
};

use crate::{Error, Identity};

pub(crate) struct Backend<R: Runtime>(PluginHandle<R>);

#[derive(Deserialize)]
struct SecretReply {
    value: Option<String>,
}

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

    pub fn identity(&self) -> Result<Identity, Error> {
        Ok(self.0.run_mobile_plugin("identity", ())?)
    }

    pub fn secret(&self, key: &str) -> Result<Option<String>, Error> {
        let reply: SecretReply = self.0.run_mobile_plugin("secret", json!({ "key": key }))?;
        Ok(reply.value)
    }

    pub fn set_secret(&self, key: &str, value: &str) -> Result<(), Error> {
        Ok(self
            .0
            .run_mobile_plugin("setSecret", json!({ "key": key, "value": value }))?)
    }

    pub fn remove_secret(&self, key: &str) -> Result<(), Error> {
        Ok(self
            .0
            .run_mobile_plugin("removeSecret", json!({ "key": key }))?)
    }

    pub fn open_browser(&self, url: &str) -> Result<(), Error> {
        Ok(self
            .0
            .run_mobile_plugin("openBrowser", json!({ "url": url }))?)
    }

    pub fn visit_return_link(&self) -> Result<(), Error> {
        Ok(self.0.run_mobile_plugin("visitReturnLink", ())?)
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
