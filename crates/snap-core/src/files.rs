//! Small encrypted files: photos waiting to be sent, and the record of what has been opened.
//!
//! The Matrix SDK encrypts its own databases, but keeps values it is handed by an app as they
//! are, so these are sealed here.

use std::{io::Write, path::PathBuf, sync::Arc};

use chacha20poly1305::{
    Key, KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};

use crate::{Error, Result};

const NONCE: usize = 24;

#[derive(Clone)]
pub(crate) struct Files {
    folder: Arc<PathBuf>,
    cipher: XChaCha20Poly1305,
}

impl Files {
    pub fn open(folder: PathBuf, key: &[u8; 32]) -> Result<Self> {
        std::fs::create_dir_all(&folder).map_err(storage)?;
        Ok(Self {
            folder: Arc::new(folder),
            cipher: XChaCha20Poly1305::new(&Key::from(*key)),
        })
    }

    /// Replaces the whole file or leaves it alone, even if the phone dies halfway.
    pub async fn write(&self, name: &str, contents: Vec<u8>) -> Result<()> {
        let (this, name) = (self.clone(), name.to_owned());
        blocking(move || {
            let mut nonce = [0; NONCE];
            getrandom::fill(&mut nonce).map_err(storage)?;
            // The name is bound in, so one file can't be passed off as another.
            let sealed = this
                .cipher
                .encrypt(
                    &XNonce::from(nonce),
                    Payload {
                        msg: &contents,
                        aad: name.as_bytes(),
                    },
                )
                .map_err(storage)?;
            let draft = this.folder.join(format!("{name}.new"));
            let mut file = std::fs::File::create(&draft).map_err(storage)?;
            file.write_all(&nonce).map_err(storage)?;
            file.write_all(&sealed).map_err(storage)?;
            file.sync_all().map_err(storage)?;
            std::fs::rename(&draft, this.folder.join(&name)).map_err(storage)
        })
        .await
    }

    pub async fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let (this, name) = (self.clone(), name.to_owned());
        blocking(move || {
            let sealed = match std::fs::read(this.folder.join(&name)) {
                Ok(sealed) => sealed,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(storage(error)),
            };
            let (nonce, sealed) = sealed
                .split_first_chunk::<NONCE>()
                .ok_or_else(|| Error::Storage(format!("{name} is cut short")))?;
            this.cipher
                .decrypt(
                    &XNonce::from(*nonce),
                    Payload {
                        msg: sealed,
                        aad: name.as_bytes(),
                    },
                )
                .map(Some)
                .map_err(storage)
        })
        .await
    }

    pub fn names(&self) -> Vec<String> {
        std::fs::read_dir(&*self.folder)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect()
    }

    pub async fn remove(&self, name: &str) {
        let _ = tokio::fs::remove_file(self.folder.join(name)).await;
    }
}

fn storage(error: impl std::fmt::Display) -> Error {
    Error::Storage(error.to_string())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(storage)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn files_are_sealed_and_bound_to_their_name() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::open(folder.path().into(), &[7; 32]).unwrap();
        files.write("photo", b"a secret".to_vec()).await.unwrap();

        assert_eq!(files.read("photo").await.unwrap().unwrap(), b"a secret");
        let raw = std::fs::read(folder.path().join("photo")).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"secret"));

        std::fs::rename(folder.path().join("photo"), folder.path().join("other")).unwrap();
        assert!(files.read("other").await.is_err());
        assert!(files.read("photo").await.unwrap().is_none());
        let stranger = Files::open(folder.path().into(), &[8; 32]).unwrap();
        assert!(stranger.read("other").await.is_err());
    }
}
