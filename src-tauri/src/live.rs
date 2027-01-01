//! The account this process looks after.
//!
//! The app may be on screen, or Android may have started it to hear a push, without any of Tauri.
//! Both come through here, so that an account is never open twice.

use std::sync::{
    Arc, RwLock,
    atomic::{AtomicBool, Ordering},
};

use snap_core::{Account, App, Error, Result, SignIn, Vault};
use tauri::Url;
use tauri_plugin_native_platform as platform;
use tokio::sync::{Mutex, OnceCell};

pub static LIVE: Live = Live {
    sign_in: OnceCell::const_new(),
    account: RwLock::new(None),
    turn: Mutex::const_new(()),
    // Android says when. A computer's window is there from the start.
    visible: AtomicBool::new(!cfg!(target_os = "android")),
};

pub struct Live {
    sign_in: OnceCell<SignIn>,
    account: RwLock<Option<Arc<Account>>>,
    /// Held while an account is opened or closed.
    turn: Mutex<()>,
    visible: AtomicBool,
}

impl Live {
    pub async fn sign_in(&self) -> Result<&SignIn> {
        self.sign_in
            .get_or_try_init(|| async {
                // Asks Android, which may have to ask its keystore.
                tauri::async_runtime::spawn_blocking(prepare)
                    .await
                    .map_err(|e| Error::Other(e.to_string()))?
            })
            .await
    }

    pub fn account(&self) -> Option<Arc<Account>> {
        self.account.read().unwrap().clone()
    }

    /// The account that's signed in, opened if it wasn't yet.
    pub async fn open(&self) -> Result<Option<Arc<Account>>> {
        let _turn = self.turn.lock().await;
        if let Some(account) = self.account() {
            return Ok(Some(account));
        }
        let restored = self.sign_in().await?.restore().await?;
        Ok(restored.map(|account| self.keep(account)))
    }

    pub async fn with_password(&self, username: &str, password: &str) -> Result<Arc<Account>> {
        let _turn = self.turn.lock().await;
        let sign_in = self.sign_in().await?;
        let account = sign_in.with_password(username, password).await?;
        Ok(self.keep(account))
    }

    /// Finishes signing in, with the link that came back from the browser.
    pub async fn returned(&self, link: Url) -> Result<Arc<Account>> {
        let _turn = self.turn.lock().await;
        let account = self.sign_in().await?.returned(link).await?;
        Ok(self.keep(account))
    }

    pub async fn sign_out(&self) -> Result<()> {
        let _turn = self.turn.lock().await;
        match self.account() {
            Some(account) => account.sign_out().await?,
            None => self.sign_in().await?.wipe().await?,
        }
        *self.account.write().unwrap() = None;
        let forgotten = tauri::async_runtime::spawn_blocking(platform::forget_notifications);
        if let Ok(Err(error)) = forgotten.await {
            tracing::warn!(%error, "the push service wasn't told");
        }
        Ok(())
    }

    #[cfg(target_os = "android")]
    pub fn set_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::SeqCst);
        if let Some(account) = self.account() {
            account.set_awake(visible);
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::SeqCst)
    }

    fn keep(&self, account: Arc<Account>) -> Arc<Account> {
        *self.account.write().unwrap() = Some(account.clone());
        // Read afterwards, so that a change in the meantime isn't missed by both sides.
        account.set_awake(self.is_visible());
        account
    }
}

fn prepare() -> Result<SignIn> {
    let broken = |e: &dyn std::error::Error| Error::Other(e.to_string());
    let identity = platform::identity().map_err(|e| broken(&e))?;
    let folder = platform::folder().map_err(|e| broken(&e))?;
    Ok(SignIn::new(
        folder.join("accounts"),
        Arc::new(PhoneVault),
        App {
            return_url: Url::parse(&identity.return_url()).map_err(|e| broken(&e))?,
            website: Url::parse(&identity.website).map_err(|e| broken(&e))?,
            push_relay: Url::parse(&identity.push_relay).map_err(|e| broken(&e))?,
            name: identity.name,
            id: identity.id,
        },
    ))
}

struct PhoneVault;

impl Vault for PhoneVault {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        platform::secret(key).map_err(|e| e.to_string())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        platform::set_secret(key, value).map_err(|e| e.to_string())
    }

    fn remove(&self, key: &str) -> Result<(), String> {
        platform::remove_secret(key).map_err(|e| e.to_string())
    }
}
