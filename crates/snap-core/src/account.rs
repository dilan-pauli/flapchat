//! A signed-in account that looks after itself.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};

use matrix_sdk::{
    Client,
    encryption::recovery::RecoveryState,
    ruma::{OwnedEventId, UserId},
};
use serde::Serialize;
use tokio::{
    sync::{Notify, watch},
    task::JoinHandle,
};

use crate::{
    App, Friend, Invite, Result, Vault,
    files::Files,
    journal::Journal,
    people::People,
    store::{self, Stored, StoredSession},
};

/// Everything there is to show, ready to hand to an interface.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub id: String,
    pub server: String,
    pub connection: Connection,
    /// False until the server has told us who our friends are for the first time.
    pub synced: bool,
    /// The server ended this session. Nothing will work until signing in again.
    pub expired: bool,
    pub recovery: Recovery,
    /// The server knows how to reach this phone while the app is closed.
    pub reachable: bool,
    pub friends: Vec<Friend>,
    pub invites: Vec<Invite>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Connection {
    Connecting,
    Online,
    Offline,
}

/// Whether this account could be moved to a new phone.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Recovery {
    /// Still finding out.
    Unknown,
    /// Nothing is set up. Losing this phone loses the account's keys.
    Missing,
    /// Set up elsewhere, and this phone hasn't been given the key.
    Locked,
    Ready,
}

pub(crate) struct Status {
    pub connection: Connection,
    pub synced: bool,
    pub expired: bool,
}

/// Wakes a worker early, instead of letting it sit out its wait.
#[derive(Default)]
pub(crate) struct Nudges {
    pub sync: Notify,
    pub outbox: Notify,
    pub burns: Notify,
    pub photos: Notify,
    pub reach: Notify,
}

impl Nudges {
    pub fn all(&self) {
        for nudge in [&self.sync, &self.outbox, &self.burns, &self.photos] {
            nudge.notify_one();
        }
    }
}

pub struct Account {
    pub(crate) client: Client,
    pub(crate) files: Files,
    pub(crate) journal: Journal,
    pub(crate) people: RwLock<People>,
    /// Decrypted photos. Only ever held in memory.
    pub(crate) photos: Mutex<HashMap<OwnedEventId, Arc<[u8]>>>,
    pub(crate) status: Mutex<Status>,
    pub(crate) nudges: Nudges,
    /// Held while asking the server what's new. Two answers at once would undo each other.
    pub(crate) syncing: tokio::sync::Mutex<()>,
    /// True while the app is on screen.
    pub(crate) awake: watch::Sender<bool>,
    changes: watch::Sender<()>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
    pub(crate) app: App,
    vault: Arc<dyn Vault>,
    stored: Stored,
    root: PathBuf,
}

impl Account {
    pub(crate) async fn open(
        client: Client,
        stored: Stored,
        root: PathBuf,
        vault: Arc<dyn Vault>,
        app: App,
    ) -> Result<Arc<Self>> {
        let files = stored.home.files(&root)?;
        let journal = Journal::open(files.clone()).await;
        let synced = journal.read().await.since.is_some();

        // Refreshed tokens replace the old ones, which stop working. Losing them signs you out.
        let (reload, save) = (vault.clone(), vault.clone());
        let template = stored.clone();
        client.set_session_callbacks(
            Box::new(move |_| {
                let json = reload.get("account")?.ok_or("nobody is signed in")?;
                let stored: Stored = serde_json::from_str(&json)?;
                Ok(match stored.session {
                    StoredSession::Matrix(session) => session.tokens,
                    StoredSession::OAuth(session) => session.user.tokens,
                })
            }),
            Box::new(move |client| {
                let session = StoredSession::of(&client).ok_or("nobody is signed in")?;
                let stored = Stored {
                    session,
                    ..template.clone()
                };
                Ok(store::save_now(&save, &stored)?)
            }),
        )?;

        let account = Arc::new(Self {
            people: RwLock::new(People::read(&client).await),
            client,
            files,
            journal,
            photos: Mutex::default(),
            status: Mutex::new(Status {
                connection: Connection::Connecting,
                synced,
                expired: false,
            }),
            nudges: Nudges::default(),
            syncing: tokio::sync::Mutex::default(),
            awake: watch::Sender::new(false),
            changes: watch::Sender::new(()),
            tasks: Mutex::default(),
            app,
            vault,
            stored,
            root,
        });
        account.sweep().await;
        account.start();
        Ok(account)
    }

    fn start(self: &Arc<Self>) {
        // Workers hold a reference of their own, so `stop` has to end them.
        *self.tasks.lock().unwrap() = vec![
            tokio::spawn(self.clone().keep_synced()),
            tokio::spawn(self.clone().keep_sending()),
            tokio::spawn(self.clone().keep_burning()),
            tokio::spawn(self.clone().keep_fetching()),
            tokio::spawn(self.clone().keep_told()),
            tokio::spawn(self.clone().keep_reachable()),
            tokio::spawn(self.clone().watch_recovery()),
            tokio::spawn(self.clone().watch_session()),
        ];
    }

    /// Ends all background work. The account can be opened again later.
    pub async fn stop(&self) {
        let tasks = std::mem::take(&mut *self.tasks.lock().unwrap());
        for task in &tasks {
            task.abort();
        }
        for task in tasks {
            let _ = task.await;
        }
    }

    pub fn id(&self) -> &UserId {
        self.client
            .user_id()
            .expect("only signed-in clients become accounts")
    }

    pub async fn state(&self) -> State {
        let id = self.id();
        let (friends, invites, reachable) = {
            let journal = self.journal.read().await;
            let people = self.people.read().unwrap();
            let photos = self.photos.lock().unwrap();
            (
                people.friends(&journal, |event| photos.contains_key(event)),
                people.invites.clone(),
                journal.endpoint.is_some() && journal.endpoint == journal.reached,
            )
        };
        let status = self.status.lock().unwrap();
        State {
            id: id.to_string(),
            server: id.server_name().to_string(),
            connection: status.connection,
            synced: status.synced,
            expired: status.expired,
            recovery: self.recovery(),
            reachable,
            friends,
            invites,
        }
    }

    /// Resolves each time [`Account::state`] may have changed.
    pub fn changes(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    pub(crate) fn changed(&self) {
        self.changes.send_replace(());
    }

    pub(crate) fn people(&self) -> People {
        self.people.read().unwrap().clone()
    }

    /// Call when the app comes on screen or leaves it. Accounts open as if it weren't. Off screen
    /// it finishes what it was doing and only asks for more when told to [`check`](Self::check).
    /// Coming back looks for photos straight away.
    pub fn set_awake(&self, awake: bool) {
        // First, so that it only interrupts a request from before.
        if awake {
            self.nudges.all();
        }
        self.awake.send_replace(awake);
    }

    /// Call when the network comes back.
    pub fn network_changed(&self) {
        self.nudges.all();
    }

    fn recovery(&self) -> Recovery {
        match self.client.encryption().recovery().state() {
            RecoveryState::Unknown => Recovery::Unknown,
            RecoveryState::Disabled => Recovery::Missing,
            RecoveryState::Incomplete => Recovery::Locked,
            RecoveryState::Enabled => Recovery::Ready,
        }
    }

    /// Sets up recovery and returns the key. It is shown once and kept nowhere on the phone.
    pub async fn create_recovery_key(&self) -> Result<String> {
        self.client
            .encryption()
            .wait_for_e2ee_initialization_tasks()
            .await;
        Ok(self.client.encryption().recovery().enable().await?)
    }

    /// Unlocks the account's keys with a key or passphrase made earlier, here or in another app.
    pub async fn use_recovery_key(&self, key: &str) -> Result<()> {
        self.client
            .encryption()
            .recovery()
            .recover(key.trim())
            .await?;
        self.read_again().await;
        Ok(())
    }

    /// Signs out and wipes everything from the phone, even if the server can't be told.
    pub async fn sign_out(&self) -> Result<()> {
        self.stop().await;
        let told = tokio::time::timeout(Duration::from_secs(10), self.client.logout()).await;
        if !matches!(told, Ok(Ok(()))) {
            tracing::warn!("signed out without telling the server");
        }
        store::forget(&self.vault).await?;
        self.photos.lock().unwrap().clear();
        self.stored.home.delete(&self.root).await;
        Ok(())
    }

    async fn watch_recovery(self: Arc<Self>) {
        use futures_core::Stream;
        let mut states = Box::pin(self.client.encryption().recovery().state_stream());
        while std::future::poll_fn(|cx| states.as_mut().poll_next(cx))
            .await
            .is_some()
        {
            self.changed();
        }
    }

    async fn watch_session(self: Arc<Self>) {
        let mut sessions = self.client.subscribe_to_session_changes();
        loop {
            match sessions.recv().await {
                Ok(matrix_sdk::SessionChange::UnknownToken(_)) => {
                    self.status.lock().unwrap().expired = true;
                    self.changed();
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => return,
            }
        }
    }

    /// Waits out a failure, longer each time, or until there's a reason to try sooner.
    pub(crate) async fn back_off(&self, failures: u32, nudge: &Notify) {
        let wait = Duration::from_secs(1 << failures.min(6));
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = nudge.notified() => {}
        }
    }
}
