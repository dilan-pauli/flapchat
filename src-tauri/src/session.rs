//! Who is signed in, and telling the page about it.

use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;
use snap_core::{Account, App, Error, Result, SignIn, State, Vault};
use tauri::{AppHandle, Emitter, Manager, Url};
use tauri_plugin_native_platform::NativePlatformExt;
use tokio::sync::OnceCell;

/// Everything the page shows that doesn't come from the camera.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Everything {
    phase: Phase,
    /// Someone is signing in on their server's page.
    in_browser: bool,
    /// What went wrong, if that happened when nothing on the page was waiting for an answer.
    problem: Option<String>,
    account: Option<State>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Starting,
    SignedOut,
    SignedIn,
    /// There is an account on this phone, but it wouldn't open.
    Stuck,
}

#[derive(Default)]
struct Progress {
    phase: Phase,
    in_browser: bool,
    problem: Option<String>,
}

pub struct Session {
    app: AppHandle,
    sign_in: OnceCell<SignIn>,
    account: RwLock<Option<Arc<Account>>>,
    progress: Mutex<Progress>,
    shown: tokio::sync::Mutex<Option<Everything>>,
}

impl Session {
    /// Starts opening the last account. The camera doesn't wait for this.
    pub fn begin(app: &AppHandle) {
        app.manage(Self {
            app: app.clone(),
            sign_in: OnceCell::new(),
            account: RwLock::default(),
            progress: Mutex::default(),
            shown: tokio::sync::Mutex::default(),
        });
        let handle = app.clone();
        tauri::async_runtime::spawn(async move { handle.state::<Self>().restore().await });

        let handle = app.clone();
        let watching = app.native_platform().on_return(move |link| {
            let handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                handle.state::<Self>().returned(&link).await;
            });
        });
        if let Err(error) = watching {
            tracing::error!(%error, "signing in through a browser is unavailable");
        }
    }

    pub async fn restore(&self) {
        self.show(Progress::default()).await;
        let restored = match self.sign_in().await {
            Ok(sign_in) => sign_in.restore().await,
            Err(error) => Err(error),
        };
        match restored {
            Ok(Some(account)) => self.adopt(account).await,
            Ok(None) => self.show(Progress::signed_out(None)).await,
            Err(error) => {
                tracing::error!(error = error.detail(), "couldn't open the account");
                self.show(Progress {
                    phase: Phase::Stuck,
                    problem: Some(error.to_string()),
                    in_browser: false,
                })
                .await;
            }
        }
    }

    pub async fn sign_in(&self) -> Result<&SignIn> {
        self.sign_in
            .get_or_try_init(|| async {
                let app = self.app.clone();
                // Asks Android, which answers from another thread.
                tauri::async_runtime::spawn_blocking(move || prepare(&app))
                    .await
                    .map_err(|e| Error::Other(e.to_string()))?
            })
            .await
    }

    pub fn account(&self) -> Option<Arc<Account>> {
        self.account.read().unwrap().clone()
    }

    pub async fn adopt(&self, account: Arc<Account>) {
        let mut changes = account.changes();
        *self.account.write().unwrap() = Some(account);
        self.show(Progress {
            phase: Phase::SignedIn,
            ..Default::default()
        })
        .await;
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            // Ends once the account is closed and nothing holds it any more.
            while changes.changed().await.is_ok() {
                app.state::<Self>().publish().await;
            }
        });
    }

    pub async fn went_to_browser(&self) {
        self.show(Progress {
            in_browser: true,
            ..Progress::signed_out(None)
        })
        .await;
    }

    async fn returned(&self, link: &str) {
        let outcome = async {
            let link = Url::parse(link).map_err(|_| Error::Interrupted)?;
            self.sign_in().await?.returned(link).await
        };
        match outcome.await {
            Ok(account) => self.adopt(account).await,
            // An old link, opened again. Nothing to do with the account that's here.
            Err(_) if self.account().is_some() => {}
            Err(error) => {
                tracing::warn!(error = error.detail(), "sign-in failed");
                self.show(Progress::signed_out(Some(error))).await;
            }
        }
    }

    pub async fn cancel_sign_in(&self) -> Result<()> {
        self.sign_in().await?.cancel().await;
        self.show(Progress::signed_out(None)).await;
        Ok(())
    }

    pub async fn sign_out(&self) -> Result<()> {
        match self.account() {
            Some(account) => account.sign_out().await?,
            None => self.sign_in().await?.wipe().await?,
        }
        *self.account.write().unwrap() = None;
        self.show(Progress::signed_out(None)).await;
        Ok(())
    }

    async fn show(&self, progress: Progress) {
        *self.progress.lock().unwrap() = progress;
        self.publish().await;
    }

    pub async fn everything(&self) -> Everything {
        let account = match self.account() {
            Some(account) => Some(account.state().await),
            None => None,
        };
        let progress = self.progress.lock().unwrap();
        Everything {
            phase: progress.phase,
            in_browser: progress.in_browser,
            problem: progress.problem.clone(),
            account,
        }
    }

    async fn publish(&self) {
        // Held throughout, so that the page always hears about changes in order.
        let mut shown = self.shown.lock().await;
        let now = self.everything().await;
        if shown.as_ref() != Some(&now) {
            if let Err(error) = self.app.emit("state", &now) {
                tracing::error!(%error, "the page can't be told about a change");
            }
            *shown = Some(now);
        }
    }
}

impl Progress {
    fn signed_out(problem: Option<Error>) -> Self {
        Self {
            phase: Phase::SignedOut,
            in_browser: false,
            problem: problem.map(|e| e.to_string()),
        }
    }
}

fn prepare(app: &AppHandle) -> Result<SignIn> {
    let broken = |e: &dyn std::error::Error| Error::Other(e.to_string());
    let identity = app.native_platform().identity().map_err(|e| broken(&e))?;
    let root = app.path().app_local_data_dir().map_err(|e| broken(&e))?;
    Ok(SignIn::new(
        root.join("accounts"),
        Arc::new(PhoneVault(app.clone())),
        App {
            return_url: Url::parse(&identity.return_url()).map_err(|e| broken(&e))?,
            website: Url::parse(&identity.website).map_err(|e| broken(&e))?,
            name: identity.name,
        },
    ))
}

struct PhoneVault(AppHandle);

impl Vault for PhoneVault {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        self.0
            .native_platform()
            .secret(key)
            .map_err(|e| e.to_string())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.0
            .native_platform()
            .set_secret(key, value)
            .map_err(|e| e.to_string())
    }

    fn remove(&self, key: &str) -> Result<(), String> {
        self.0
            .native_platform()
            .remove_secret(key)
            .map_err(|e| e.to_string())
    }
}
