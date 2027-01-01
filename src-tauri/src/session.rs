//! Who is signed in, and telling the page about it.

use std::sync::{Arc, Mutex};

use serde::Serialize;
use snap_core::{Account, Error, Result, State};
use tauri::{AppHandle, Emitter, Manager, Url};
use tauri_plugin_native_platform::NativePlatformExt;

use crate::live::LIVE;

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
    progress: Mutex<Progress>,
    shown: tokio::sync::Mutex<Option<Everything>>,
}

impl Session {
    /// Starts opening the last account. The camera doesn't wait for this.
    pub fn begin(app: &AppHandle) {
        app.manage(Self {
            app: app.clone(),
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
        match LIVE.open().await {
            Ok(Some(account)) => self.show_account(&account).await,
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

    pub async fn show_account(&self, account: &Arc<Account>) {
        let mut changes = account.changes();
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
            LIVE.returned(link).await
        };
        match outcome.await {
            Ok(account) => self.show_account(&account).await,
            // An old link, opened again. Nothing to do with the account that's here.
            Err(_) if LIVE.account().is_some() => {}
            Err(error) => {
                tracing::warn!(error = error.detail(), "sign-in failed");
                self.show(Progress::signed_out(Some(error))).await;
            }
        }
    }

    pub async fn cancel_sign_in(&self) -> Result<()> {
        LIVE.sign_in().await?.cancel().await;
        self.show(Progress::signed_out(None)).await;
        Ok(())
    }

    pub async fn sign_out(&self) -> Result<()> {
        LIVE.sign_out().await?;
        self.show(Progress::signed_out(None)).await;
        Ok(())
    }

    async fn show(&self, progress: Progress) {
        *self.progress.lock().unwrap() = progress;
        self.publish().await;
    }

    pub async fn everything(&self) -> Everything {
        let account = match LIVE.account() {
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
