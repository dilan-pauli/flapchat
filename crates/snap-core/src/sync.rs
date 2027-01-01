//! Keeping up with the server.

use std::{sync::Arc, time::Duration};

use matrix_sdk::{
    Room,
    config::SyncSettings,
    deserialized_responses::{TimelineEvent, TimelineEventKind},
    room::MessagesOptions,
    ruma::{
        OwnedEventId, OwnedUserId,
        api::{
            Direction,
            client::{
                filter::Filter, filter::FilterDefinition, filter::RoomEventFilter,
                sync::sync_events::v3,
            },
        },
        presence::PresenceState,
        uint,
    },
    store::{StateStoreDataKey, StateStoreDataValue},
    sync::SyncResponse,
};
use serde::Deserialize;

use crate::{
    Connection, Error, PhotoEventContent, Result,
    account::Account,
    journal::{Contents, Received, Unreadable},
};

const LONG_POLL: Duration = Duration::from_secs(30);
/// A big account's first sync can take minutes to prepare.
const FIRST_SYNC: Duration = Duration::from_secs(240);
/// How far back to look for photos missed while away: this many pages of 100 events.
const PAGES: usize = 10;

impl Account {
    pub(crate) async fn keep_synced(self: Arc<Self>) {
        let mut awake = self.awake.subscribe();
        let mut failures = 0;
        loop {
            if awake.wait_for(|awake| *awake).await.is_err() {
                return;
            }
            // Nudges are for requests already under way, so an older one has nothing to do.
            tokio::select! {
                biased;
                () = self.nudges.sync.notified() => {}
                () = std::future::ready(()) => {}
            }
            // Until we know we're connected, an answer now beats waiting for something to happen.
            let online = self.status.lock().unwrap().connection == Connection::Online;
            let patience = if online { LONG_POLL } else { Duration::ZERO };
            let sync = async {
                let _turn = self.syncing.lock().await;
                self.sync_once(patience).await
            };
            // Coming back to the app cancels a request that may have died in the background.
            let synced = tokio::select! {
                synced = sync => synced,
                () = self.nudges.sync.notified() => continue,
            };
            match synced {
                Ok(()) => {
                    failures = 0;
                    if self.set_connection(Connection::Online) {
                        // Whatever was waiting for a connection can go ahead.
                        self.nudges.outbox.notify_one();
                        self.nudges.burns.notify_one();
                        self.nudges.photos.notify_one();
                    }
                }
                Err(error) => {
                    tracing::warn!(error = error.detail(), "sync failed");
                    self.set_connection(Connection::Offline);
                    if matches!(error, Error::SignedOut) {
                        self.status.lock().unwrap().expired = true;
                        self.changed();
                        return;
                    }
                    self.back_off(failures, &self.nudges.sync).await;
                    failures += 1;
                }
            }
        }
    }

    /// Returns whether that's news.
    fn set_connection(&self, connection: Connection) -> bool {
        let news = {
            let mut status = self.status.lock().unwrap();
            std::mem::replace(&mut status.connection, connection) != connection
        };
        if news {
            self.changed();
        }
        news
    }

    /// Only for whoever holds `syncing`. With nothing new, the server takes up to `patience` to
    /// say so.
    pub(crate) async fn sync_once(&self, patience: Duration) -> Result<()> {
        let since = self.make_up().await?;
        let mut settings = SyncSettings::new()
            .filter(v3::Filter::FilterDefinition(filter()))
            // Using this app says nothing about whether you want to chat.
            .set_presence(PresenceState::Offline);
        settings = match &since {
            Some(since) => settings.token(since.clone()).timeout(patience),
            None => settings.timeout(FIRST_SYNC),
        };
        let response = self.client.sync_once(settings).await?;
        self.take_in(response, since).await
    }

    /// The Matrix library saves each answer before we can, and ignores it if the server repeats
    /// it. When something came between the two, this gets what was in it another way. Returns
    /// where to go on from.
    async fn make_up(&self) -> Result<Option<String>> {
        let since = self.journal.read().await.since.clone();
        let reached = self
            .client
            .state_store()
            .get_kv_data(StateStoreDataKey::SyncToken)
            .await
            .map_err(matrix_sdk::Error::from)?
            .and_then(StateStoreDataValue::into_sync_token);
        if reached.is_none() || reached == since {
            return Ok(since);
        }
        tracing::warn!("making up for an answer that was never written down");
        // A first sync doesn't go far back either.
        let pages = if since.is_some() { PAGES } else { 1 };
        let mut events = Vec::new();
        for room in self.client.joined_rooms() {
            if room.active_members_count() <= 2 {
                events.extend(self.missed(&room, None, since.as_ref(), pages).await?);
            }
        }
        self.record(events, reached.clone()).await?;
        self.refresh_people().await;
        self.read_again().await;
        Ok(reached)
    }

    async fn take_in(&self, response: SyncResponse, since: Option<String>) -> Result<()> {
        let quiet = response.rooms.is_empty() && response.account_data.is_empty();
        let mut events = Vec::new();
        for (id, update) in response.rooms.joined {
            let Some(room) = self.client.get_room(&id) else {
                continue;
            };
            if room.active_members_count() > 2 {
                continue;
            }
            if let (true, Some(from), Some(since)) =
                (update.timeline.limited, update.timeline.prev_batch, &since)
            {
                events.extend(self.missed(&room, Some(from), Some(since), PAGES).await?);
            }
            events.extend(
                update
                    .timeline
                    .events
                    .into_iter()
                    .map(|e| (room.clone(), e)),
            );
        }
        let new_keys = !response.to_device.is_empty();
        // Recorded in the same write as the photos themselves, so neither can happen alone.
        self.record(events, Some(response.next_batch)).await?;
        let first = !std::mem::replace(&mut self.status.lock().unwrap().synced, true);
        if !quiet || first {
            self.refresh_people().await;
        }
        if new_keys {
            self.read_again().await;
        }
        Ok(())
    }

    /// Events between `from` and `to`, oldest first.
    async fn missed(
        &self,
        room: &Room,
        from: Option<String>,
        to: Option<&String>,
        pages: usize,
    ) -> Result<Vec<(Room, TimelineEvent)>> {
        let mut events = Vec::new();
        let mut from = from;
        for _ in 0..pages {
            let mut options = MessagesOptions::new(Direction::Backward);
            options.from = from;
            options.to = to.cloned();
            options.limit = uint!(100);
            let page = room.messages(options).await?;
            let empty = page.chunk.is_empty();
            events.extend(page.chunk.into_iter().map(|e| (room.clone(), e)));
            from = page.end;
            if from.is_none() || empty {
                break;
            }
        }
        events.reverse();
        Ok(events)
    }

    /// Looks for photos sent before we were in the room.
    pub(crate) async fn catch_up(&self, room: &Room) -> Result<()> {
        let events = self.missed(room, None, None, PAGES).await?;
        self.record(events, None).await
    }

    async fn record(
        &self,
        events: Vec<(Room, TimelineEvent)>,
        since: Option<String>,
    ) -> Result<()> {
        let me = self.id().to_owned();
        let news: Vec<_> = events
            .into_iter()
            .filter_map(|(room, event)| News::read(&room, &event, &me))
            .collect();
        if news.is_empty() && since.is_none() {
            return Ok(());
        }
        let anything = !news.is_empty();
        let withdrawn = self
            .journal
            .update(|journal| {
                if since.is_some() {
                    journal.since = since;
                }
                news.into_iter()
                    .filter_map(|n| n.apply(journal))
                    .collect::<Vec<_>>()
            })
            .await?;
        for event in &withdrawn {
            self.photos.lock().unwrap().remove(event);
        }
        if anything {
            self.nudges.photos.notify_one();
            self.changed();
        }
        Ok(())
    }

    /// Tries again to read events that arrived before their keys did.
    pub(crate) async fn read_again(&self) {
        let waiting: Vec<_> = self
            .journal
            .read()
            .await
            .unreadable
            .iter()
            .cloned()
            .collect();
        let mut events = Vec::new();
        for unreadable in waiting {
            let Some(room) = self.client.get_room(&unreadable.room) else {
                continue;
            };
            let raw = matrix_sdk::ruma::serde::Raw::from_json(unreadable.json);
            if let Ok(event) = room.decrypt_event(&raw, None).await
                && !event.kind.is_utd()
            {
                events.push((room, event));
            }
        }
        if let Err(error) = self.record(events, None).await {
            tracing::warn!(error = error.detail(), "couldn't record late photos");
        }
    }
}

fn filter() -> FilterDefinition {
    let mut filter = FilterDefinition::with_lazy_loading();
    filter.presence = Filter::ignore_all();
    filter.room.ephemeral = RoomEventFilter::ignore_all();
    filter.room.timeline.limit = Some(uint!(30));
    filter
}

/// The parts of an event that mean something here.
enum News {
    Photo(Received),
    Locked(Unreadable, OwnedEventId),
    /// Readable now, and nothing to do with us.
    Irrelevant(OwnedEventId),
    /// Someone deleted an event: a photo was opened, or taken back.
    Deleted {
        event: OwnedEventId,
        by: OwnedUserId,
    },
}

#[derive(Deserialize)]
struct Outline {
    #[serde(rename = "type")]
    kind: String,
    event_id: OwnedEventId,
    sender: OwnedUserId,
    origin_server_ts: u64,
    #[serde(default)]
    unsigned: OutlineUnsigned,
    /// Where older rooms say what was deleted.
    redacts: Option<OwnedEventId>,
}

#[derive(Default, Deserialize)]
struct OutlineUnsigned {
    redacted_because: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct Redaction {
    redacts: Option<OwnedEventId>,
}

impl News {
    fn read(room: &Room, event: &TimelineEvent, me: &OwnedUserId) -> Option<Self> {
        let raw = event.raw();
        let outline: Outline = raw.deserialize_as_unchecked().ok()?;
        if outline.kind == "m.room.redaction" {
            let content = raw.get_field::<Redaction>("content").ok().flatten();
            return Some(Self::Deleted {
                event: content.and_then(|c| c.redacts).or(outline.redacts)?,
                by: outline.sender,
            });
        }
        if outline.unsigned.redacted_because.is_some() || outline.sender == *me {
            return None;
        }
        match &event.kind {
            TimelineEventKind::UnableToDecrypt { event, .. } => Some(Self::Locked(
                Unreadable {
                    room: room.room_id().to_owned(),
                    event: outline.event_id.clone(),
                    json: event.json().to_owned(),
                },
                outline.event_id,
            )),
            TimelineEventKind::Decrypted(_) if outline.kind == PhotoEventContent::TYPE => {
                let content = raw
                    .get_field::<PhotoEventContent>("content")
                    .ok()
                    .flatten()?;
                Some(Self::Photo(Received {
                    event: outline.event_id,
                    room: room.room_id().to_owned(),
                    from: outline.sender,
                    file: content.file,
                    seconds: content.seconds.clamp(1, 30),
                    at: outline.origin_server_ts,
                    told: false,
                }))
            }
            TimelineEventKind::Decrypted(_) => Some(Self::Irrelevant(outline.event_id)),
            // A photo that wasn't encrypted isn't one of ours.
            TimelineEventKind::PlainText { .. } => None,
        }
    }

    /// Returns a photo that must no longer be shown.
    fn apply(self, journal: &mut Contents) -> Option<OwnedEventId> {
        match self {
            Self::Photo(received) => {
                journal.unreadable.retain(|u| u.event != received.event);
                if !journal.knows(&received.event) {
                    journal.inbox.push(received);
                }
                None
            }
            Self::Locked(unreadable, event) => {
                if !journal.knows(&event) {
                    journal.set_aside(unreadable);
                }
                None
            }
            Self::Irrelevant(event) => {
                journal.unreadable.retain(|u| u.event != event);
                None
            }
            Self::Deleted { event, by } => {
                if let Some(sent) = journal.sent.get_mut(&by)
                    && sent.event == event
                {
                    sent.opened = true;
                }
                journal.unreadable.retain(|u| u.event != event);
                let before = journal.inbox.len();
                journal.inbox.retain(|r| r.event != event);
                (journal.inbox.len() < before).then_some(event)
            }
        }
    }
}
