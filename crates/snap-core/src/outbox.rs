//! Photos on their way out. Queued on disk first, so sending survives anything.

use std::{io::Cursor, sync::Arc};

use matrix_sdk::{
    Room,
    ruma::{
        OwnedUserId, TransactionId, UserId,
        events::room::{EncryptedFile, member::MembershipState},
    },
};

use crate::{
    Error, PhotoEventContent, Result,
    account::Account,
    error::is_temporary,
    inbox::now,
    journal::{Outgoing, Sent},
    people::other_person,
};

/// For problems that might be passing. Being offline doesn't count as a try.
const MAX_TRIES: u32 = 5;

impl Account {
    /// Queues a finished photo and returns once it can't be lost.
    pub async fn send(&self, jpeg: Vec<u8>, seconds: u32, to: Vec<OwnedUserId>) -> Result<()> {
        let photo = TransactionId::new().to_string();
        self.files.write(&photo, jpeg).await?;
        let at = now();
        self.journal
            .update(|journal| {
                journal.outbox.extend(to.into_iter().map(|to| Outgoing {
                    to,
                    photo: photo.clone(),
                    seconds,
                    at,
                    txn: TransactionId::new(),
                    tries: 0,
                    failed: None,
                }));
            })
            .await?;
        self.nudges.outbox.notify_one();
        self.changed();
        Ok(())
    }

    /// Has another go at everything to this person that was given up on.
    pub async fn retry(&self, to: &UserId) -> Result<()> {
        self.journal
            .update(|journal| {
                for outgoing in journal.outbox.iter_mut().filter(|o| o.to == to) {
                    outgoing.failed = None;
                    outgoing.tries = 0;
                }
            })
            .await?;
        self.nudges.outbox.notify_one();
        self.changed();
        Ok(())
    }

    /// Throws away what couldn't be sent to this person.
    pub async fn discard_failed(&self, to: &UserId) -> Result<()> {
        let discarded = self
            .journal
            .update(|j| {
                j.outbox
                    .extract_if(.., |o| o.to == to && o.failed.is_some())
                    .map(|o| o.photo)
                    .collect::<Vec<_>>()
            })
            .await?;
        for photo in discarded {
            self.finished_with(&photo).await;
        }
        self.changed();
        Ok(())
    }

    pub(crate) async fn keep_sending(self: Arc<Self>) {
        let mut failures = 0;
        loop {
            let pending: Vec<_> = {
                let journal = self.journal.read().await;
                journal
                    .outbox
                    .iter()
                    .filter(|o| o.failed.is_none())
                    .cloned()
                    .collect()
            };
            if pending.is_empty() {
                failures = 0;
                self.nudges.outbox.notified().await;
                continue;
            }
            let mut stuck = false;
            for outgoing in pending {
                stuck |= !self.deliver(outgoing).await;
            }
            if stuck {
                self.back_off(failures, &self.nudges.outbox).await;
                failures += 1;
            } else {
                failures = 0;
            }
        }
    }

    /// Returns false if it should be tried again.
    async fn deliver(&self, outgoing: Outgoing) -> bool {
        let sent = self.try_deliver(&outgoing).await;
        let mut done = true;
        let recorded = self
            .journal
            .update(|journal| {
                let Some(index) = journal.outbox.iter().position(|o| o.txn == outgoing.txn) else {
                    return;
                };
                match &sent {
                    Ok(event) => {
                        journal.outbox.remove(index);
                        journal.sent.insert(
                            outgoing.to.clone(),
                            Sent {
                                event: event.clone(),
                                at: outgoing.at,
                                opened: false,
                            },
                        );
                    }
                    Err(error) => {
                        tracing::warn!(error = error.detail(), "couldn't send a photo");
                        let entry = &mut journal.outbox[index];
                        if !is_temporary(error) {
                            entry.tries += 1;
                        }
                        let hopeless = matches!(error, Error::Server(_) | Error::NotAFriend);
                        if hopeless || entry.tries >= MAX_TRIES {
                            entry.failed = Some(error.to_string());
                        } else {
                            done = false;
                        }
                    }
                }
            })
            .await;
        if done {
            self.finished_with(&outgoing.photo).await;
        }
        self.changed();
        done && recorded.is_ok()
    }

    async fn try_deliver(&self, outgoing: &Outgoing) -> Result<matrix_sdk::ruma::OwnedEventId> {
        let file = self.upload(&outgoing.photo).await?;
        let room = self.room_with(&outgoing.to).await?;
        let photo = PhotoEventContent {
            file,
            seconds: outgoing.seconds,
            extra: Default::default(),
        };
        let sent = room
            .send(photo)
            // The same every time, so the server drops a repeat if its answer got lost.
            .with_transaction_id(outgoing.txn.clone())
            .await?;
        Ok(sent.response.event_id)
    }

    async fn upload(&self, photo: &str) -> Result<EncryptedFile> {
        if let Some(file) = self.journal.read().await.uploads.get(photo) {
            return Ok(file.clone());
        }
        let jpeg = self
            .files
            .read(photo)
            .await?
            .ok_or_else(|| Error::Server("the photo is missing".into()))?;
        let file = self
            .client
            .upload_encrypted_file(&mut Cursor::new(jpeg))
            .await?;
        self.journal
            .update(|j| j.uploads.insert(photo.to_owned(), file.clone()))
            .await?;
        Ok(file)
    }

    /// A private, encrypted room with this person where they're allowed to delete what we send.
    async fn room_with(&self, to: &UserId) -> Result<Room> {
        let mut invited = None;
        let mut rooms: Vec<_> = self
            .client
            .joined_rooms()
            .into_iter()
            .filter(|room| other_person(room).as_deref() == Some(to))
            .collect();
        // Both sides should settle on the same one.
        rooms.sort_by(|a, b| a.room_id().cmp(b.room_id()));
        for room in rooms {
            if !room.latest_encryption_state().await?.is_encrypted()
                || !room
                    .power_levels_or_default()
                    .await
                    .user_can_redact_event_of_other(to)
            {
                continue;
            }
            match room.get_member(to).await?.map(|m| m.membership().clone()) {
                Some(MembershipState::Join) => return Ok(room),
                Some(MembershipState::Invite) => invited = invited.or(Some(room)),
                _ => {}
            }
        }
        if let Some(room) = invited {
            return Ok(room);
        }
        if !self.people().friends.contains_key(to) {
            return Err(Error::NotAFriend);
        }
        // There's a chat already, but not one that keeps photos private.
        self.start_chat(to).await
    }

    /// Deletes a sealed photo, unless it's still going to someone else.
    pub(crate) async fn finished_with(&self, photo: &str) {
        let done = self
            .journal
            .update(|journal| {
                let done = journal.outbox.iter().all(|o| o.photo != photo);
                if done {
                    journal.uploads.remove(photo);
                }
                done
            })
            .await;
        if matches!(done, Ok(true)) {
            self.files.remove(photo).await;
        }
    }

    /// Clears out photos left by a crash. Only safe before anything can be sent.
    pub(crate) async fn sweep(&self) {
        let used: Vec<_> = {
            let journal = self.journal.read().await;
            journal.outbox.iter().map(|o| o.photo.clone()).collect()
        };
        for name in self.files.names() {
            if name != crate::journal::FILE && !used.contains(&name) {
                self.files.remove(&name).await;
            }
        }
    }
}
