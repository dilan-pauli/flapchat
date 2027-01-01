//! What must survive the app being killed at any moment: photos waiting to be opened, sent or
//! deleted, and which ones have already been seen.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use matrix_sdk::ruma::{
    OwnedEventId, OwnedRoomId, OwnedTransactionId, OwnedUserId, events::room::EncryptedFile,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, MutexGuard};

use crate::{Result, files::Files};

pub(crate) const FILE: &str = "journal";
/// Enough to recognise anything the server could plausibly send again.
const OPENED_KEPT: usize = 2000;
const UNREADABLE_KEPT: usize = 200;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Contents {
    /// How far the server's history has been dealt with. Ours rather than the SDK's, which moves
    /// on before we've had the chance to record what arrived.
    pub since: Option<String>,
    pub inbox: Vec<Received>,
    pub opened: VecDeque<OwnedEventId>,
    pub burns: Vec<Burn>,
    pub outbox: Vec<Outgoing>,
    /// Photos already uploaded for something still in the outbox.
    pub uploads: BTreeMap<String, EncryptedFile>,
    /// The latest photo sent to each person.
    pub sent: BTreeMap<OwnedUserId, Sent>,
    pub unreadable: VecDeque<Unreadable>,
    /// Friend requests the person has seen or been notified of.
    pub told_invites: BTreeSet<OwnedRoomId>,
    /// Where this phone wants to be told about new things.
    pub endpoint: Option<String>,
    /// Where the server thinks that is.
    pub reached: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Received {
    pub event: OwnedEventId,
    pub room: OwnedRoomId,
    pub from: OwnedUserId,
    pub file: EncryptedFile,
    pub seconds: u32,
    /// Milliseconds since 1970, according to the server.
    pub at: u64,
    /// The person has seen that it's there, or been notified of it.
    #[serde(default)]
    pub told: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Burn {
    pub room: OwnedRoomId,
    pub event: OwnedEventId,
    /// Kept between tries, so the server can tell a repeat from a second request.
    pub txn: OwnedTransactionId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Outgoing {
    pub to: OwnedUserId,
    /// Name of the sealed photo. Shared by everyone it was sent to in one go.
    pub photo: String,
    pub seconds: u32,
    pub at: u64,
    pub txn: OwnedTransactionId,
    #[serde(default)]
    pub tries: u32,
    /// Why it was given up on, if it was.
    #[serde(default)]
    pub failed: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Sent {
    pub event: OwnedEventId,
    pub at: u64,
    pub opened: bool,
}

/// Something that arrived before the key to read it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Unreadable {
    pub room: OwnedRoomId,
    pub event: OwnedEventId,
    pub json: Box<serde_json::value::RawValue>,
}

impl Contents {
    pub fn remember_opened(&mut self, event: OwnedEventId) {
        if !self.opened.contains(&event) {
            self.opened.push_back(event);
        }
        while self.opened.len() > OPENED_KEPT {
            self.opened.pop_front();
        }
    }

    pub fn knows(&self, event: &OwnedEventId) -> bool {
        self.opened.contains(event) || self.inbox.iter().any(|r| &r.event == event)
    }

    pub fn set_aside(&mut self, unreadable: Unreadable) {
        if self.unreadable.iter().any(|u| u.event == unreadable.event) {
            return;
        }
        self.unreadable.push_back(unreadable);
        while self.unreadable.len() > UNREADABLE_KEPT {
            self.unreadable.pop_front();
        }
    }
}

pub(crate) struct Journal {
    files: Files,
    contents: Mutex<Contents>,
}

impl Journal {
    pub async fn open(files: Files) -> Self {
        let contents = match files.read(FILE).await {
            Ok(Some(json)) => serde_json::from_slice(&json).unwrap_or_else(|error| {
                tracing::error!(%error, "starting a new journal: the old one can't be understood");
                Contents::default()
            }),
            Ok(None) => Contents::default(),
            Err(error) => {
                tracing::error!(error = error.detail(), "starting a new journal");
                Contents::default()
            }
        };
        Self {
            files,
            contents: Mutex::new(contents),
        }
    }

    pub async fn read(&self) -> MutexGuard<'_, Contents> {
        self.contents.lock().await
    }

    /// Makes a change and returns once it is safely on disk. If it can't be saved, nothing changed.
    pub async fn update<T>(&self, change: impl FnOnce(&mut Contents) -> T) -> Result<T> {
        let mut contents = self.contents.lock().await;
        let mut next = contents.clone();
        let result = change(&mut next);
        let json = serde_json::to_vec(&next).expect("the journal has only string keys");
        self.files.write(FILE, json).await?;
        *contents = next;
        Ok(result)
    }
}
