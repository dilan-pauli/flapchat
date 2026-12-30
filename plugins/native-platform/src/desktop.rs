//! Enough of a stand-in to run the app's logic on a computer during development.
//! Secrets live in memory only, so nothing sensitive is written in the clear.

use std::{collections::HashMap, marker::PhantomData, sync::Mutex};

use tauri::{Runtime, plugin::PluginApi};

use crate::{Error, Identity};

pub(crate) struct Backend<R: Runtime> {
    secrets: Mutex<HashMap<String, String>>,
    _runtime: PhantomData<fn() -> R>,
}

impl<R: Runtime> Backend<R> {
    pub fn new(_api: PluginApi<R, ()>) -> Result<Self, Error> {
        Ok(Self {
            secrets: Mutex::default(),
            _runtime: PhantomData,
        })
    }

    pub fn identity(&self) -> Result<Identity, Error> {
        Ok(Identity {
            name: "View Once".into(),
            id: "example.viewonce.client".into(),
            website: "https://viewonce.example".into(),
            return_scheme: "example.viewonce.client".into(),
        })
    }

    pub fn secret(&self, key: &str) -> Result<Option<String>, Error> {
        Ok(self.secrets.lock().unwrap().get(key).cloned())
    }

    pub fn set_secret(&self, key: &str, value: &str) -> Result<(), Error> {
        self.secrets
            .lock()
            .unwrap()
            .insert(key.into(), value.into());
        Ok(())
    }

    pub fn remove_secret(&self, key: &str) -> Result<(), Error> {
        self.secrets.lock().unwrap().remove(key);
        Ok(())
    }

    pub fn open_browser(&self, _url: &str) -> Result<(), Error> {
        Err(Error::Unsupported)
    }

    pub fn visit_return_link(&self) -> Result<(), Error> {
        Err(Error::Unsupported)
    }

    pub fn on_return(
        &self,
        _handler: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<(), Error> {
        Ok(())
    }
}
