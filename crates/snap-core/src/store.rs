//! Where an account lives on the phone.

use std::{path::PathBuf, sync::Arc, time::Duration};

use base64::{Engine, prelude::BASE64_STANDARD};
use matrix_sdk::{
    AuthSession, Client, ClientBuilder, SqliteStoreConfig,
    authentication::{matrix::MatrixSession, oauth::OAuthSession},
    config::RequestConfig,
    encryption::{BackupDownloadStrategy, EncryptionSettings},
};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{Error, Result, files::Files};

const ENTRY: &str = "account";
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Hardware-backed storage for the few secrets that protect everything else.
pub trait Vault: Send + Sync + 'static {
    /// `Ok(None)` only if there is nothing there. A failure to read must be an error, because
    /// "nothing there" signs the person out.
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn remove(&self, key: &str) -> Result<(), String>;
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum StoredSession {
    Matrix(MatrixSession),
    OAuth(Box<OAuthSession>),
}

impl StoredSession {
    pub fn of(client: &Client) -> Option<Self> {
        match client.session()? {
            AuthSession::Matrix(session) => Some(Self::Matrix(session)),
            AuthSession::OAuth(session) => Some(Self::OAuth(session)),
            _ => None,
        }
    }
}

impl From<StoredSession> for AuthSession {
    fn from(session: StoredSession) -> Self {
        match session {
            StoredSession::Matrix(session) => Self::Matrix(session),
            StoredSession::OAuth(session) => Self::OAuth(session),
        }
    }
}

/// Everything needed to open an account again. Lives in the vault.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Stored {
    pub home: Home,
    pub session: StoredSession,
}

/// One account's folder and the keys to it.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Home {
    pub folder: String,
    pub homeserver: Url,
    database_key: String,
    files_key: String,
}

impl Home {
    pub fn new(homeserver: Url) -> Result<Self> {
        let mut name = [0; 8];
        getrandom::fill(&mut name).map_err(|e| Error::Storage(e.to_string()))?;
        Ok(Self {
            folder: name.iter().map(|b| format!("{b:02x}")).collect(),
            homeserver,
            database_key: new_key()?,
            files_key: new_key()?,
        })
    }

    pub fn path(&self, root: &std::path::Path) -> PathBuf {
        root.join(&self.folder)
    }

    pub async fn client(&self, root: &std::path::Path) -> Result<Client> {
        let path = self.path(root).join("matrix");
        std::fs::create_dir_all(&path).map_err(|e| Error::Storage(e.to_string()))?;
        // A random key, not a passphrase: stretching one would add a second to every launch.
        let config = SqliteStoreConfig::with_low_memory_config(path)
            .key(Some(&decode_key(&self.database_key)?));
        Ok(builder()?
            .homeserver_url(&self.homeserver)
            .sqlite_store_with_config_and_cache_path(config, None::<PathBuf>)
            .handle_refresh_tokens()
            // Messages are never kept: photos have to be gone once seen.
            .with_event_cache(false)
            .with_encryption_settings(EncryptionSettings {
                auto_enable_cross_signing: true,
                backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure,
                auto_enable_backups: true,
            })
            .build()
            .await?)
    }

    pub fn files(&self, root: &std::path::Path) -> Result<Files> {
        Files::open(self.path(root).join("files"), &decode_key(&self.files_key)?)
    }

    pub async fn delete(&self, root: &std::path::Path) {
        if let Err(error) = tokio::fs::remove_dir_all(self.path(root)).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "couldn't delete an account's folder");
        }
    }
}

pub(crate) fn builder() -> Result<ClientBuilder> {
    Ok(Client::builder()
        .user_agent("viewonce")
        .request_config(RequestConfig::new().timeout(REQUEST_TIMEOUT).retry_limit(2)))
}

fn new_key() -> Result<String> {
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(|e| Error::Storage(e.to_string()))?;
    Ok(BASE64_STANDARD.encode(key))
}

fn decode_key(key: &str) -> Result<[u8; 32]> {
    BASE64_STANDARD
        .decode(key)
        .ok()
        .and_then(|key| key.try_into().ok())
        .ok_or_else(|| Error::Storage("an account key is damaged".into()))
}

pub(crate) async fn load(vault: &Arc<dyn Vault>) -> Result<Option<Stored>> {
    let vault = vault.clone();
    let json = off_thread(move || vault.get(ENTRY)).await?;
    json.map(|json| serde_json::from_str(&json).map_err(|e| Error::Storage(e.to_string())))
        .transpose()
}

pub(crate) async fn save(vault: &Arc<dyn Vault>, stored: &Stored) -> Result<()> {
    let vault = vault.clone();
    let json = to_json(stored);
    off_thread(move || vault.set(ENTRY, &json)).await
}

/// For the SDK's callback, which isn't async.
pub(crate) fn save_now(vault: &Arc<dyn Vault>, stored: &Stored) -> Result<(), String> {
    vault.set(ENTRY, &to_json(stored))
}

pub(crate) async fn forget(vault: &Arc<dyn Vault>) -> Result<()> {
    let vault = vault.clone();
    off_thread(move || vault.remove(ENTRY)).await
}

fn to_json(stored: &Stored) -> String {
    serde_json::to_string(stored).expect("sessions serialize")
}

async fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| Error::Other(e.to_string()))?
        .map_err(Error::Storage)
}

/// Removes what sign-ins that never finished left behind.
pub(crate) async fn tidy(root: &std::path::Path, keep: Option<&str>) {
    let Ok(mut entries) = tokio::fs::read_dir(root).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if entry.file_name().to_str() != keep {
            let _ = tokio::fs::remove_dir_all(entry.path()).await;
        }
    }
}
