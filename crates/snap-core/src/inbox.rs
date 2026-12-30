//! Photos waiting to be opened, once.

use std::sync::Arc;

use matrix_sdk::{
    media::{MediaFormat, MediaRequestParameters},
    ruma::{EventId, TransactionId, events::room::MediaSource},
};

use crate::{
    Error, Result,
    account::Account,
    error::is_temporary,
    journal::{Burn, Received},
};

/// Kept ready in memory, about half a megabyte each. The rest follow as these are opened.
const HELD: usize = 20;

impl Account {
    /// A photo that is ready, or on screen now.
    pub fn photo(&self, id: &EventId) -> Option<Arc<[u8]>> {
        self.photos.lock().unwrap().get(id).cloned()
    }

    /// Uses up a photo. It may only be shown if this returns true, which happens at most once,
    /// even if the app is killed the moment after.
    pub async fn reveal(&self, id: &EventId) -> Result<bool> {
        if self.photo(id).is_none() {
            return Ok(false);
        }
        let revealed = self
            .journal
            .update(|journal| {
                let Some(index) = journal.inbox.iter().position(|r| r.event == id) else {
                    return false;
                };
                let received = journal.inbox.remove(index);
                use_up(journal, received);
                true
            })
            .await?;
        self.nudges.burns.notify_one();
        self.nudges.photos.notify_one();
        self.changed();
        Ok(revealed)
    }

    /// Forgets a photo that has left the screen.
    pub fn close(&self, id: &EventId) {
        self.photos.lock().unwrap().remove(id);
    }

    /// Deletes opened photos from the server, which is also how their senders find out.
    pub(crate) async fn keep_burning(self: Arc<Self>) {
        let mut failures = 0;
        loop {
            let Some(burn) = self.journal.read().await.burns.first().cloned() else {
                self.nudges.burns.notified().await;
                continue;
            };
            let outcome = match self.client.get_room(&burn.room) {
                Some(room) => room
                    .redact(&burn.event, None, Some(burn.txn.clone()))
                    .await
                    .map(drop)
                    .map_err(Error::from),
                None => Ok(()),
            };
            match outcome {
                Err(error) if is_temporary(&error) => {
                    self.back_off(failures, &self.nudges.burns).await;
                    failures += 1;
                    continue;
                }
                Err(error) => {
                    tracing::warn!(error = error.detail(), "the server kept an opened photo");
                }
                Ok(()) => {}
            }
            failures = 0;
            let done = self
                .journal
                .update(|j| j.burns.retain(|b| b.event != burn.event))
                .await;
            if done.is_err() {
                self.back_off(3, &self.nudges.burns).await;
            }
        }
    }

    /// Downloads and decrypts photos before they're asked for, so opening one never waits.
    pub(crate) async fn keep_fetching(self: Arc<Self>) {
        let mut failures = 0;
        loop {
            let wanted = self.wanted().await;
            let mut stuck = false;
            for received in wanted {
                match self.fetch(&received).await {
                    Ok(photo) => {
                        let mut photos = self.photos.lock().unwrap();
                        photos.insert(received.event, photo);
                        drop(photos);
                        self.changed();
                    }
                    Err(Fetch::Later) => stuck = true,
                    Err(Fetch::Never) => {
                        let dropped = self
                            .journal
                            .update(|journal| {
                                journal.inbox.retain(|r| r.event != received.event);
                                use_up(journal, received);
                            })
                            .await;
                        stuck |= dropped.is_err();
                        self.nudges.burns.notify_one();
                        self.changed();
                    }
                }
            }
            if stuck {
                self.back_off(failures, &self.nudges.photos).await;
                failures += 1;
            } else {
                failures = 0;
                self.nudges.photos.notified().await;
            }
        }
    }

    /// The oldest photos not yet downloaded, because those are opened first.
    async fn wanted(&self) -> Vec<Received> {
        let mut inbox = self.journal.read().await.inbox.clone();
        inbox.sort_by_key(|r| r.at);
        let photos = self.photos.lock().unwrap();
        inbox
            .into_iter()
            .take(HELD)
            .filter(|r| !photos.contains_key(&r.event))
            .collect()
    }

    async fn fetch(&self, received: &Received) -> Result<Arc<[u8]>, Fetch> {
        let request = MediaRequestParameters {
            source: MediaSource::Encrypted(Box::new(received.file.clone())),
            format: MediaFormat::File,
        };
        match self.client.media().get_media_content(&request, false).await {
            Ok(photo) if photo.starts_with(&[0xFF, 0xD8, 0xFF]) => Ok(photo.into()),
            Ok(_) => {
                tracing::warn!("dropped something that isn't a photo");
                Err(Fetch::Never)
            }
            Err(error) => {
                let error = Error::from(error);
                tracing::warn!(error = error.detail(), "couldn't download a photo");
                // A server far away may need a while to pass the photo on. After a day it has
                // been cleaned up, and won't be coming back.
                let old = now().saturating_sub(received.at) > 24 * 60 * 60 * 1000;
                match error {
                    Error::Server(_) | Error::Other(_) if old => Err(Fetch::Never),
                    _ => Err(Fetch::Later),
                }
            }
        }
    }
}

enum Fetch {
    Later,
    Never,
}

fn use_up(journal: &mut crate::journal::Contents, received: Received) {
    journal.remember_opened(received.event.clone());
    journal.burns.push(Burn {
        room: received.room,
        event: received.event,
        txn: TransactionId::new(),
    });
}

/// Milliseconds since 1970.
pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
