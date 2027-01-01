//! Enough of a stand-in to run the app's logic on a computer during development.
//! Secrets live in memory only, so nothing sensitive is written in the clear.

use std::{collections::BTreeMap, marker::PhantomData, path::PathBuf, sync::Mutex};

use tauri::{Runtime, plugin::PluginApi};

use crate::{Error, Identity};

static SECRETS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

pub fn identity() -> Result<Identity, Error> {
    Ok(Identity {
        name: "View Once".into(),
        id: "example.viewonce.client".into(),
        website: "https://viewonce.example".into(),
        return_scheme: "example.viewonce.client".into(),
        push_relay: "https://push.viewonce.example/_matrix/push/v1/notify".into(),
    })
}

pub fn folder() -> Result<PathBuf, Error> {
    Ok(std::env::temp_dir().join("viewonce"))
}

pub fn secret(key: &str) -> Result<Option<String>, Error> {
    Ok(SECRETS.lock().unwrap().get(key).cloned())
}

pub fn set_secret(key: &str, value: &str) -> Result<(), Error> {
    SECRETS.lock().unwrap().insert(key.into(), value.into());
    Ok(())
}

pub fn remove_secret(key: &str) -> Result<(), Error> {
    SECRETS.lock().unwrap().remove(key);
    Ok(())
}

pub fn forget_notifications() -> Result<(), Error> {
    Ok(())
}

pub(crate) struct Backend<R: Runtime>(PhantomData<fn() -> R>);

impl<R: Runtime> Backend<R> {
    pub fn new(_api: PluginApi<R, ()>) -> Result<Self, Error> {
        Ok(Self(PhantomData))
    }

    pub fn open_browser(&self, _url: &str) -> Result<(), Error> {
        Err(Error::Unsupported)
    }

    pub fn on_return(
        &self,
        _handler: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<(), Error> {
        Ok(())
    }
}
