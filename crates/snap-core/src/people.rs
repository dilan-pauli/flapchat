//! Who photos can go to, and who is asking.

use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

use matrix_sdk::{
    Client, Room,
    ruma::{OwnedEventId, OwnedRoomId, OwnedUserId, UserId, events::room::member::MembershipState},
};
use serde::Serialize;

use crate::{
    Error, Result,
    account::Account,
    error::is_temporary,
    journal::{Contents, Outgoing},
};

const CONFIRMATION: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Friend {
    pub id: OwnedUserId,
    pub name: String,
    /// False until they've accepted. Photos can already be sent, and will be waiting for them.
    pub accepted: bool,
    /// Unopened photos from them, oldest first.
    pub waiting: Vec<Waiting>,
    /// The latest photo sent to them.
    pub activity: Option<Activity>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    pub id: OwnedEventId,
    pub seconds: u32,
    pub at: u64,
    /// Downloaded, decrypted and in memory.
    pub ready: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub kind: ActivityKind,
    pub at: u64,
    /// Why it failed.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityKind {
    Sending,
    Failed,
    Sent,
    Opened,
}

/// Someone who wants to be added.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Invite {
    pub room: OwnedRoomId,
    pub from: OwnedUserId,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Person {
    pub id: OwnedUserId,
    pub name: String,
}

/// What the server knows about our friends, kept so that showing it never has to wait.
#[derive(Debug, Clone, Default)]
pub(crate) struct People {
    pub friends: BTreeMap<OwnedUserId, (String, bool)>,
    pub invites: Vec<Invite>,
}

impl People {
    pub async fn read(client: &Client) -> Self {
        let mut people = Self::default();
        for room in client.joined_rooms() {
            let Some(user) = other_person(&room) else {
                continue;
            };
            let member = room.get_member_no_sync(&user).await.ok().flatten();
            let (accepted, name) = match &member {
                Some(member) => match member.membership() {
                    MembershipState::Join => (true, member.display_name()),
                    MembershipState::Invite => (false, member.display_name()),
                    // They said no, or left. They're not a friend any more.
                    _ => continue,
                },
                None => (room.joined_members_count() > 1, None),
            };
            let name = name.map_or_else(|| user.localpart().to_owned(), ToOwned::to_owned);
            let entry = people.friends.entry(user).or_insert((name, false));
            entry.1 |= accepted;
        }
        for room in client.invited_rooms() {
            // Invitations to groups are for other apps.
            if !room.is_direct().await.unwrap_or(false) {
                continue;
            }
            let Ok(invite) = room.invite_details().await else {
                continue;
            };
            let name = invite.inviter.as_ref().and_then(|m| m.display_name());
            people.invites.push(Invite {
                room: room.room_id().to_owned(),
                name: name.unwrap_or(invite.inviter_id.localpart()).to_owned(),
                from: invite.inviter_id,
            });
        }
        people
    }

    /// Friends with what's going on between us, most recent first.
    pub fn friends(
        &self,
        journal: &Contents,
        ready: impl Fn(&OwnedEventId) -> bool,
    ) -> Vec<Friend> {
        let mut waiting: HashMap<&UserId, Vec<Waiting>> = HashMap::new();
        for received in &journal.inbox {
            waiting.entry(&received.from).or_default().push(Waiting {
                id: received.event.clone(),
                seconds: received.seconds,
                at: received.at,
                ready: ready(&received.event),
            });
        }
        let mut friends: Vec<_> = self
            .friends
            .iter()
            .map(|(id, (name, accepted))| {
                let mut waiting = waiting.remove(&**id).unwrap_or_default();
                waiting.sort_by_key(|w| w.at);
                Friend {
                    id: id.clone(),
                    name: name.clone(),
                    accepted: *accepted,
                    waiting,
                    activity: activity(journal, id),
                }
            })
            .collect();
        let latest = |f: &Friend| {
            let received = f.waiting.last().map_or(0, |w| w.at);
            received.max(f.activity.as_ref().map_or(0, |a| a.at))
        };
        friends.sort_by(|a, b| {
            latest(b)
                .cmp(&latest(a))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        friends
    }
}

fn activity(journal: &Contents, to: &UserId) -> Option<Activity> {
    let queued = || journal.outbox.iter().filter(|o| o.to == to);
    let of = |kind, outgoing: &Outgoing| Activity {
        kind,
        at: outgoing.at,
        reason: outgoing.failed.clone(),
    };
    // A failure needs doing something about, so it's never hidden by anything newer.
    if let Some(failed) = queued().rfind(|o| o.failed.is_some()) {
        return Some(of(ActivityKind::Failed, failed));
    }
    if let Some(sending) = queued().next_back() {
        return Some(of(ActivityKind::Sending, sending));
    }
    journal.sent.get(to).map(|sent| Activity {
        kind: if sent.opened {
            ActivityKind::Opened
        } else {
            ActivityKind::Sent
        },
        at: sent.at,
        reason: None,
    })
}

/// The other half of a direct chat, or nobody if this is any other kind of room.
pub(crate) fn other_person(room: &Room) -> Option<OwnedUserId> {
    let targets = room.direct_targets();
    let mut others = targets
        .iter()
        .filter_map(|t| t.as_user_id())
        .filter(|id| *id != room.own_user_id());
    let other = others.next()?.to_owned();
    (others.next().is_none() && room.active_members_count() <= 2).then_some(other)
}

impl Account {
    /// People whose name or ID matches, from the server's directory.
    pub async fn search(&self, typed: &str) -> Result<Vec<Person>> {
        let typed = typed.trim();
        if typed.is_empty() {
            return Ok(Vec::new());
        }
        // A whole ID works even for people the directory has never heard of.
        if let Ok(id) = UserId::parse(typed) {
            return Ok(vec![self.look_up(id).await?]);
        }
        let found = self.client.search_users(typed, 20).await?;
        Ok(found
            .results
            .into_iter()
            .filter(|user| Some(&*user.user_id) != self.client.user_id())
            .map(|user| Person {
                name: user
                    .display_name
                    .unwrap_or_else(|| user.user_id.localpart().to_owned()),
                id: user.user_id,
            })
            .collect())
    }

    async fn look_up(&self, id: OwnedUserId) -> Result<Person> {
        let profile = match self.client.account().fetch_user_profile_of(&id).await {
            Ok(profile) => profile,
            Err(error) => {
                return Err(match Error::from(error) {
                    Error::Server(_) => Error::NoSuchPerson,
                    other => other,
                });
            }
        };
        let name = profile
            .get("displayname")
            .and_then(|name| name.as_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(id.localpart())
            .to_owned();
        Ok(Person { id, name })
    }

    /// Adds someone, or accepts them if they asked first.
    pub async fn add_friend(&self, id: &UserId) -> Result<()> {
        if Some(id) == self.client.user_id() {
            return Err(Error::Yourself);
        }
        if self.people().friends.contains_key(id) {
            return Ok(());
        }
        let asked = self.people().invites.iter().find(|i| i.from == id).cloned();
        if let Some(invite) = asked {
            return self.accept(&invite.room).await;
        }
        self.look_up(id.to_owned()).await?;
        self.start_chat(id).await?;
        Ok(())
    }

    /// Makes a private room with someone, and returns once the server has confirmed it. Before
    /// that it doesn't count as a chat with them, and anything sent would start another.
    pub(crate) async fn start_chat(&self, with: &UserId) -> Result<Room> {
        let mut changes = self.changes();
        let room = self.client.create_dm(with).await?;
        let confirmed = async {
            while other_person(&room).as_deref() != Some(with) {
                if changes.changed().await.is_err() {
                    return;
                }
            }
        };
        tokio::time::timeout(CONFIRMATION, confirmed)
            .await
            .map_err(|_| Error::Offline)?;
        self.refresh_people().await;
        Ok(room)
    }

    pub async fn accept(&self, room: &matrix_sdk::ruma::RoomId) -> Result<()> {
        let room = self.client.join_room_by_id(room).await?;
        self.refresh_people().await;
        // Photos may have been waiting since before we joined.
        if let Err(error) = self.catch_up(&room).await {
            tracing::warn!(error = error.detail(), "couldn't look for earlier photos");
        }
        Ok(())
    }

    /// Turns an invitation down. Blocking also hides anything they send from now on.
    pub async fn decline(&self, room: &matrix_sdk::ruma::RoomId, block: bool) -> Result<()> {
        let from = self
            .people()
            .invites
            .iter()
            .find(|i| i.room == room)
            .map(|i| i.from.clone());
        let room = self.client.get_room(room).ok_or(Error::Interrupted)?;
        room.leave().await?;
        let _ = room.forget().await;
        if let (true, Some(from)) = (block, from) {
            self.client.account().ignore_user(&from).await?;
        }
        self.refresh_people().await;
        Ok(())
    }

    /// Stops photos going either way, and discards any from them that are still unopened.
    pub async fn remove_friend(&self, id: &UserId, block: bool) -> Result<()> {
        if block {
            self.client.account().ignore_user(id).await?;
        }
        for room in self.client.joined_rooms() {
            if other_person(&room).as_deref() == Some(id) {
                room.leave().await?;
                let _ = room.forget().await;
            }
        }
        let (gone, unsent) = self
            .journal
            .update(|j| {
                let gone: Vec<_> = j
                    .inbox
                    .extract_if(.., |r| r.from == id)
                    .map(|r| r.event)
                    .collect();
                for event in &gone {
                    j.remember_opened(event.clone());
                }
                let unsent: Vec<_> = j
                    .outbox
                    .extract_if(.., |o| o.to == id)
                    .map(|o| o.photo)
                    .collect();
                j.sent.remove(id);
                (gone, unsent)
            })
            .await?;
        for event in &gone {
            self.close(event);
        }
        for photo in &unsent {
            self.finished_with(photo).await;
        }
        self.refresh_people().await;
        Ok(())
    }

    pub(crate) async fn refresh_people(&self) {
        let people = People::read(&self.client).await;
        // Two people adding each other is as good as an answer.
        let mutual: Vec<_> = people
            .invites
            .iter()
            .filter(|i| people.friends.contains_key(&i.from))
            .map(|i| i.room.clone())
            .collect();
        *self.people.write().unwrap() = people;
        self.changed();
        for room in mutual {
            match self.client.join_room_by_id(&room).await {
                Ok(room) => {
                    let _ = self.catch_up(&room).await;
                    *self.people.write().unwrap() = People::read(&self.client).await;
                    self.changed();
                }
                Err(error) => {
                    let error = Error::from(error);
                    tracing::warn!(
                        error = error.detail(),
                        retry = is_temporary(&error),
                        "couldn't join a friend's room"
                    );
                }
            }
        }
    }
}
