//! Hearing about photos while the app is closed.
//!
//! The server tells a push service that something happened, and the push service wakes the phone.
//! Neither of them can know what it was, so the phone has to fetch and decrypt it before there is
//! anything to say: it may be a photo, or an ordinary message meant for another app.

use std::{collections::BTreeSet, sync::Arc, time::Duration};

use matrix_sdk::ruma::{
    EventId, OwnedUserId,
    api::client::push::{PusherIds, PusherInit, PusherKind},
    push::{HttpPusherData, PushFormat},
};
use serde::{Deserialize, Serialize};

use crate::{Error, Result, account::Account, error::is_temporary};

/// How long to wait for a message's key each time, when the message has overtaken it.
const KEY_WAIT: Duration = Duration::from_secs(5);

/// Something worth interrupting someone for.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Notice {
    /// A friend sent photos. Counts every unopened one, not only the latest.
    Photos {
        from: OwnedUserId,
        name: String,
        count: usize,
    },
    /// Someone wants to be added.
    Invite { from: OwnedUserId, name: String },
}

/// Which event a push is about, if it says. `None` if it isn't about one at all: servers also
/// push when a number of unread messages changes.
pub fn read_push(message: &[u8]) -> Option<Option<matrix_sdk::ruma::OwnedEventId>> {
    #[derive(Deserialize)]
    struct Push {
        notification: Notification,
    }
    #[derive(Deserialize)]
    struct Notification {
        event_id: Option<String>,
    }
    match serde_json::from_slice::<Push>(message) {
        Ok(push) => push.notification.event_id.map(|id| EventId::parse(id).ok()),
        // Relays may wrap or shorten it. That it arrived is still reason enough to look.
        Err(_) => Some(None),
    }
}

impl Account {
    /// Asks the server what's new, and returns what the person hasn't been told about yet. Each
    /// thing is returned once, and nothing is while the app is on screen.
    ///
    /// `event` is what the push was about. An error means there may be something, but that there
    /// was no way to find out.
    pub async fn check(&self, event: Option<&EventId>, within: Duration) -> Result<Vec<Notice>> {
        let looked = tokio::time::timeout(within, self.look(event)).await;
        let news = self.news().await?;
        if !news.is_empty() || *self.awake.borrow() {
            return Ok(news);
        }
        match looked {
            Ok(Ok(())) => Ok(news),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(Error::Offline),
        }
    }

    async fn look(&self, event: Option<&EventId>) -> Result<()> {
        let mut failures = 0;
        let mut patience = Duration::ZERO;
        // If the app died while asking, the server may give the next one to ask the same answer,
        // from before this push. Synapse does for two minutes. That answer moves us on, so only
        // the first can be a repeat.
        let mut repeat = true;
        while !*self.awake.borrow() {
            // A request from when the app was on screen may have died since. It gives way.
            self.nudges.sync.notify_one();
            let turn = self.syncing.lock().await;
            let synced = self.sync_once(patience).await;
            drop(turn);
            match synced {
                Ok(()) => {}
                Err(Error::SignedOut) => return Err(Error::SignedOut),
                Err(error) if is_temporary(&error) => {
                    tracing::warn!(error = error.detail(), "couldn't look yet");
                    tokio::time::sleep(Duration::from_secs(1 << failures.min(3))).await;
                    failures += 1;
                    continue;
                }
                Err(error) => return Err(error),
            }
            if std::mem::take(&mut repeat) {
                continue;
            }
            let locked = match event {
                Some(event) => {
                    let journal = self.journal.read().await;
                    journal.unreadable.iter().any(|u| u.event == event)
                }
                None => false,
            };
            if !locked {
                break;
            }
            patience = KEY_WAIT;
        }
        Ok(())
    }

    async fn news(&self) -> Result<Vec<Notice>> {
        let people = self.people();
        let awake = self.awake.subscribe();
        self.journal
            .update(|journal| {
                let mut news = Vec::new();
                // On screen now, which is better than being told.
                if *awake.borrow() {
                    return news;
                }
                for (id, (name, _)) in &people.friends {
                    let waiting = || journal.inbox.iter().filter(|r| r.from == *id);
                    if waiting().any(|r| !r.told) {
                        news.push(Notice::Photos {
                            from: id.clone(),
                            name: name.clone(),
                            count: waiting().count(),
                        });
                    }
                }
                for invite in &people.invites {
                    if !journal.told_invites.contains(&invite.room) {
                        news.push(Notice::Invite {
                            from: invite.from.clone(),
                            name: invite.name.clone(),
                        });
                    }
                }
                journal.inbox.iter_mut().for_each(|r| r.told = true);
                journal.told_invites = people.invites.iter().map(|i| i.room.clone()).collect();
                news
            })
            .await
    }

    /// Whatever arrives while the app is on screen doesn't need a notification later.
    pub(crate) async fn keep_told(self: Arc<Self>) {
        let mut awake = self.awake.subscribe();
        let mut changes = self.changes();
        loop {
            if awake.wait_for(|awake| *awake).await.is_err() {
                return;
            }
            let invites: BTreeSet<_> = self.people().invites.into_iter().map(|i| i.room).collect();
            let untold = {
                let journal = self.journal.read().await;
                journal.told_invites != invites || journal.inbox.iter().any(|r| !r.told)
            };
            if untold {
                let told = self.journal.update(|journal| {
                    journal.inbox.iter_mut().for_each(|r| r.told = true);
                    journal.told_invites = invites;
                });
                if let Err(error) = told.await {
                    tracing::warn!(error = error.detail(), "may mention old photos again");
                }
            }
            tokio::select! {
                _ = changes.changed() => {}
                _ = awake.changed() => {}
            }
        }
    }

    /// Where this phone's push service takes messages for it, or `None` to stop them. The server
    /// is told in the background, and again each time this is called, in case it has forgotten.
    pub async fn set_endpoint(&self, endpoint: Option<String>) -> Result<()> {
        self.journal.update(|j| j.endpoint = endpoint).await?;
        self.nudges.reach.notify_one();
        self.changed();
        Ok(())
    }

    pub(crate) async fn keep_reachable(self: Arc<Self>) {
        let mut failures = 0;
        let mut again = false;
        loop {
            let (wanted, known) = {
                let journal = self.journal.read().await;
                (journal.endpoint.clone(), journal.reached.clone())
            };
            if wanted == known && !(again && wanted.is_some()) {
                self.nudges.reach.notified().await;
                again = true;
                continue;
            }
            match self.reach(wanted.as_deref(), known.as_deref()).await {
                Err(error) if is_temporary(&error) => {
                    self.back_off(failures, &self.nudges.reach).await;
                    failures += 1;
                    continue;
                }
                Err(error) => {
                    tracing::error!(
                        error = error.detail(),
                        "the server won't send notifications"
                    );
                    self.nudges.reach.notified().await;
                }
                Ok(()) => {
                    failures = 0;
                    again = false;
                    if let Err(error) = self.journal.update(|j| j.reached = wanted).await {
                        tracing::warn!(
                            error = error.detail(),
                            "will have to tell the server again"
                        );
                        self.back_off(3, &self.nudges.reach).await;
                    }
                    self.changed();
                }
            }
        }
    }

    async fn reach(&self, wanted: Option<&str>, known: Option<&str>) -> Result<()> {
        let pushers = self.client.pusher();
        let ids = |endpoint: &str| PusherIds::new(endpoint.to_owned(), self.app.id.clone());
        if let Some(known) = known.filter(|known| Some(*known) != wanted) {
            pushers.delete(ids(known)).await?;
        }
        let Some(wanted) = wanted else {
            return Ok(());
        };
        let mut relay = HttpPusherData::new(self.app.push_relay.to_string());
        // Otherwise the relay would also be given who sent it and the name of the chat.
        relay.format = Some(PushFormat::EventIdOnly);
        let pusher = PusherInit {
            ids: ids(wanted),
            kind: PusherKind::Http(relay),
            app_display_name: self.app.name.clone(),
            device_display_name: self.app.name.clone(),
            profile_tag: None,
            lang: "en".to_owned(),
        };
        Ok(pushers.set(pusher.into(), false).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pushes_say_which_event_they_are_about() {
        let about = br#"{"notification":{"event_id":"$a","room_id":"!b","prio":"high"}}"#;
        assert_eq!(read_push(about), Some(EventId::parse("$a").ok()));
        // Nothing but a new number of unread messages.
        let count = br#"{"notification":{"id":"","counts":{"unread":1}}}"#;
        assert_eq!(read_push(count), None);
        assert_eq!(read_push(b"something else"), Some(None));
    }
}
