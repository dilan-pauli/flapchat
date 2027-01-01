//! Two people, two phones, one real server. Start it with `scripts/test_server.sh`, then run
//! `cargo test -p snap-core -- --ignored`.

mod common;

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use common::{PASSWORD, TestVault, plain_client, register, server, wait_for};
use matrix_sdk::{
    config::SyncSettings,
    ruma::{
        api::client::{push::get_pushers, room::create_room::v3 as create_room},
        events::room::message::RoomMessageEventContent,
    },
};
use snap_core::*;
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{mpsc, watch},
};

/// Starts like a JPEG, and is easy to recognise if it ever ends up on disk.
const PHOTO: &[u8] = b"\xFF\xD8\xFF\xE0 wish you were here, wish you were here";

/// A phone with a connection that can be cut.
struct Phone {
    folder: TempDir,
    vault: Arc<TestVault>,
    connected: watch::Sender<bool>,
    /// Answers to "what's new?" get lost on the way.
    deaf: Arc<AtomicBool>,
    address: String,
    push_relay: String,
}

impl Phone {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let connected = watch::Sender::new(true);
        let state = connected.subscribe();
        let deaf = Arc::new(AtomicBool::new(false));
        let deafness = deaf.clone();
        tokio::spawn(async move {
            while let Ok((near, _)) = listener.accept().await {
                let (mut state, deaf) = (state.clone(), deafness.clone());
                tokio::spawn(async move {
                    if !*state.borrow() {
                        return;
                    }
                    let far = TcpStream::connect(server()).await.unwrap();
                    tokio::select! {
                        () = carry(near, far, &deaf) => {}
                        _ = state.wait_for(|connected| !connected) => {}
                    }
                });
            }
        });
        Self {
            folder: TempDir::new().unwrap(),
            vault: Arc::default(),
            connected,
            deaf,
            address,
            push_relay: "http://127.0.0.1:9/_matrix/push/v1/notify".into(),
        }
    }

    fn sign_in(&self) -> SignIn {
        let app = App {
            name: "Test phone".into(),
            website: "https://viewonce.example".parse().unwrap(),
            return_url: "example.viewonce.client:/oauth".parse().unwrap(),
            id: "example.viewonce.client".into(),
            push_relay: self.push_relay.parse().unwrap(),
        };
        SignIn::new(self.folder.path().into(), self.vault.clone(), app)
    }

    async fn start(&self, name: &str) -> Arc<Account> {
        let sign_in = self.sign_in();
        let info = sign_in.find_server(&self.address).await.unwrap();
        assert!(info.password && !info.oauth);
        let account = sign_in.with_password(name, PASSWORD).await.unwrap();
        account.set_awake(true);
        account
    }

    /// Kills the app and opens it again.
    async fn restart(&self, account: Arc<Account>) -> Arc<Account> {
        let account = self.wake(account).await;
        account.set_awake(true);
        account
    }

    /// Kills the app, and starts it the way a push does: with nothing on screen.
    async fn wake(&self, account: Arc<Account>) -> Arc<Account> {
        account.stop().await;
        drop(account);
        self.sign_in()
            .restore()
            .await
            .unwrap()
            .expect("still signed in")
    }

    /// Where the app keeps its place.
    fn journal(&self) -> PathBuf {
        let accounts = std::fs::read_dir(self.folder.path()).unwrap();
        let mut journals = accounts.map(|a| a.unwrap().path().join("files/journal"));
        journals.find(|j| j.exists()).expect("signed in")
    }

    fn holds(&self, needle: &[u8]) -> bool {
        fn search(folder: &Path, needle: &[u8]) -> bool {
            std::fs::read_dir(folder).unwrap().any(|entry| {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    return search(&path, needle);
                }
                let contents = std::fs::read(path).unwrap();
                contents.windows(needle.len()).any(|w| w == needle)
            })
        }
        search(self.folder.path(), needle)
    }
}

async fn carry(near: TcpStream, far: TcpStream, deaf: &AtomicBool) {
    let (mut near_in, mut near_out) = near.into_split();
    let (mut far_in, mut far_out) = far.into_split();
    let asking = AtomicBool::new(false);
    let there = async {
        let mut chunk = vec![0; 1 << 16];
        while let Ok(n @ 1..) = near_in.read(&mut chunk).await {
            let sync = chunk[..n].starts_with(b"GET /_matrix/client/v3/sync");
            asking.store(sync, Ordering::SeqCst);
            if far_out.write_all(&chunk[..n]).await.is_err() {
                return;
            }
        }
    };
    let back = async {
        let mut chunk = vec![0; 1 << 16];
        while let Ok(n @ 1..) = far_in.read(&mut chunk).await {
            if asking.load(Ordering::SeqCst) && deaf.load(Ordering::SeqCst) {
                continue;
            }
            if near_out.write_all(&chunk[..n]).await.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = there => {}
        () = back => {}
    }
}

fn is(state: &State, friend: &UserId, kind: ActivityKind) -> bool {
    state
        .friends
        .iter()
        .any(|f| f.id == friend && f.activity.as_ref().is_some_and(|a| a.kind == kind))
}

fn ready(state: &State) -> Option<OwnedEventId> {
    let photo = state
        .friends
        .iter()
        .flat_map(|f| &f.waiting)
        .find(|w| w.ready)?;
    Some(photo.id.clone())
}

struct Pair {
    ann: (Phone, Arc<Account>, OwnedUserId),
    ben: (Phone, Arc<Account>, OwnedUserId),
}

/// Two people who are already friends.
async fn friends() -> Pair {
    let (ann, ben) = (register("ann").await, register("ben").await);
    let (ann_phone, ben_phone) = (Phone::new().await, Phone::new().await);
    let (ann_app, ben_app) =
        tokio::join!(ann_phone.start(ann.as_str()), ben_phone.start(ben.as_str()));
    wait_for(&ben_app, "ben's first sync", |s| s.synced).await;
    ann_app.add_friend(&ben).await.unwrap();
    let state = wait_for(&ben_app, "an invitation", |s| !s.invites.is_empty()).await;
    ben_app.accept(&state.invites[0].room).await.unwrap();
    wait_for(&ann_app, "ben accepting", |s| {
        s.friends.iter().any(|f| f.accepted)
    })
    .await;
    Pair {
        ann: (ann_phone, ann_app, ann),
        ben: (ben_phone, ben_app, ben),
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn a_photo_is_seen_once() {
    let (ann, ben) = (register("ann").await, register("ben").await);
    let (ann_phone, ben_phone) = (Phone::new().await, Phone::new().await);
    let (ann_app, ben_app) =
        tokio::join!(ann_phone.start(ann.as_str()), ben_phone.start(ben.as_str()));
    wait_for(&ben_app, "ben's first sync", |s| s.synced).await;

    // Sent before ben has agreed to anything.
    ann_app.add_friend(&ben).await.unwrap();
    ann_app
        .send(PHOTO.into(), 5, vec![ben.clone()])
        .await
        .unwrap();
    wait_for(&ann_app, "sent", |s| is(s, &ben, ActivityKind::Sent)).await;

    let state = wait_for(&ben_app, "an invitation", |s| !s.invites.is_empty()).await;
    assert_eq!(state.invites[0].from, ann);
    ben_app.accept(&state.invites[0].room).await.unwrap();
    let state = wait_for(&ben_app, "the photo", |s| ready(s).is_some()).await;
    let photo = ready(&state).unwrap();
    assert_eq!(state.friends[0].id, ann);
    assert_eq!(state.friends[0].waiting[0].seconds, 5);
    assert_eq!(ben_app.photo(&photo).as_deref(), Some(PHOTO));
    assert!(
        !ben_phone.holds(&PHOTO[4..]),
        "a photo was left on the phone"
    );

    assert!(ben_app.reveal(&photo).await.unwrap());
    assert!(!ben_app.reveal(&photo).await.unwrap(), "opened twice");
    // Still there while it's on screen, then gone.
    assert!(ben_app.photo(&photo).is_some());
    ben_app.close(&photo);
    assert!(ben_app.photo(&photo).is_none());

    wait_for(&ann_app, "opened", |s| is(s, &ben, ActivityKind::Opened)).await;
    assert!(ready(&ben_app.state().await).is_none());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn nothing_is_lost_or_replayed_when_the_app_dies() {
    let Pair {
        ann: (ann_phone, ann_app, ann),
        ben: (ben_phone, ben_app, ben),
    } = friends().await;

    // Sent without a connection, then killed.
    ann_phone.connected.send_replace(false);
    ann_app.network_changed();
    wait_for(&ann_app, "noticing", |s| {
        s.connection == Connection::Offline
    })
    .await;
    ann_app
        .send(PHOTO.into(), 3, vec![ben.clone()])
        .await
        .unwrap();
    wait_for(&ann_app, "sending", |s| is(s, &ben, ActivityKind::Sending)).await;
    assert!(!ann_phone.holds(&PHOTO[4..]), "the outbox isn't encrypted");
    let ann_app = ann_phone.restart(ann_app).await;
    assert!(is(&ann_app.state().await, &ben, ActivityKind::Sending));
    ann_phone.connected.send_replace(true);
    ann_app.network_changed();
    wait_for(&ann_app, "sent after a restart", |s| {
        is(s, &ben, ActivityKind::Sent)
    })
    .await;

    // Opened without a connection, then killed.
    let state = wait_for(&ben_app, "the photo", |s| ready(s).is_some()).await;
    let photo = ready(&state).unwrap();
    ben_phone.connected.send_replace(false);
    ben_app.network_changed();
    wait_for(&ben_app, "noticing", |s| {
        s.connection == Connection::Offline
    })
    .await;
    assert!(ben_app.reveal(&photo).await.unwrap());
    let ben_app = ben_phone.restart(ben_app).await;
    assert!(
        !ben_app.reveal(&photo).await.unwrap(),
        "opened again after a restart"
    );
    ben_phone.connected.send_replace(true);
    ben_app.network_changed();
    wait_for(&ann_app, "opened", |s| is(s, &ben, ActivityKind::Opened)).await;
    let state = wait_for(&ben_app, "online", |s| s.connection == Connection::Online).await;
    assert!(
        state
            .friends
            .iter()
            .all(|f| f.id == ann && f.waiting.is_empty())
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn photos_missed_while_away_are_found() {
    let Pair {
        ann: (_ann_phone, ann_app, _),
        ben: (ben_phone, ben_app, ben),
    } = friends().await;
    ben_app.stop().await;
    // More than one sync's worth.
    for _ in 0..45 {
        ann_app
            .send(PHOTO.into(), 3, vec![ben.clone()])
            .await
            .unwrap();
    }
    wait_for(&ann_app, "all sent", |s| is(s, &ben, ActivityKind::Sent)).await;
    let ben_app = ben_phone.restart(ben_app).await;
    let state = wait_for(&ben_app, "every photo", |s| {
        s.friends.iter().map(|f| f.waiting.len()).sum::<usize>() == 45
    })
    .await;
    // Oldest first, and those are the ones made ready.
    let waiting = &state.friends[0].waiting;
    assert!(waiting.is_sorted_by_key(|w| w.at));
    wait_for(&ben_app, "the first ones ready", |s| {
        s.friends[0].waiting[..20].iter().all(|w| w.ready)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn chats_that_arent_encrypted_are_never_used() {
    let (ann, ben) = (register("ann").await, register("ben").await);
    let other_app = plain_client().await;
    other_app
        .matrix_auth()
        .login_username(&ann, PASSWORD)
        .send()
        .await
        .unwrap();
    let mut request = create_room::Request::new();
    request.invite = vec![ben.clone()];
    request.is_direct = true;
    request.preset = Some(create_room::RoomPreset::TrustedPrivateChat);
    let open_chat = other_app.create_room(request).await.unwrap();

    let phone = Phone::new().await;
    let app = phone.start(ann.as_str()).await;
    wait_for(&app, "ben", |s| s.friends.iter().any(|f| f.id == ben)).await;
    app.send(PHOTO.into(), 5, vec![ben.clone()]).await.unwrap();
    wait_for(&app, "sent", |s| is(s, &ben, ActivityKind::Sent)).await;

    let messages = open_chat
        .messages(matrix_sdk::room::MessagesOptions::backward())
        .await
        .unwrap();
    let kinds: Vec<String> = messages
        .chunk
        .iter()
        .filter_map(|e| e.raw().get_field("type").ok()?)
        .collect();
    assert!(!kinds.is_empty());
    assert!(
        !kinds
            .iter()
            .any(|k| k == "m.room.encrypted" || k == PhotoEventContent::TYPE)
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn adding_each_other_is_enough() {
    let (ann, ben) = (register("ann").await, register("ben").await);
    let (ann_phone, ben_phone) = (Phone::new().await, Phone::new().await);
    let (ann_app, ben_app) =
        tokio::join!(ann_phone.start(ann.as_str()), ben_phone.start(ben.as_str()));
    assert!(matches!(
        ann_app.add_friend(&ann).await,
        Err(Error::Yourself)
    ));
    let nobody = UserId::parse("@nobody-at-all:localhost").unwrap();
    assert!(matches!(
        ann_app.add_friend(&nobody).await,
        Err(Error::NoSuchPerson)
    ));
    let found = ann_app.search(ben.localpart()).await.unwrap();
    assert_eq!(found[0].id, ben);

    let (a, b) = tokio::join!(ann_app.add_friend(&ben), ben_app.add_friend(&ann));
    a.unwrap();
    b.unwrap();
    wait_for(&ann_app, "ben", |s| {
        s.friends.iter().any(|f| f.accepted) && s.invites.is_empty()
    })
    .await;
    wait_for(&ben_app, "ann", |s| {
        s.friends.iter().any(|f| f.accepted) && s.invites.is_empty()
    })
    .await;
    ben_app.send(PHOTO.into(), 5, vec![ann]).await.unwrap();
    wait_for(&ann_app, "the photo", |s| ready(s).is_some()).await;

    ann_app.remove_friend(&ben, true).await.unwrap();
    let state = ann_app.state().await;
    assert!(state.friends.is_empty(), "{state:#?}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn an_account_can_move_to_a_new_phone() {
    let ann = register("ann").await;
    let old_phone = Phone::new().await;
    let old_app = old_phone.start(ann.as_str()).await;
    wait_for(&old_app, "recovery missing", |s| {
        s.recovery == Recovery::Missing
    })
    .await;
    let key = old_app.create_recovery_key().await.unwrap();
    wait_for(&old_app, "recovery ready", |s| {
        s.recovery == Recovery::Ready
    })
    .await;

    let new_phone = Phone::new().await;
    let new_app = new_phone.start(ann.as_str()).await;
    wait_for(&new_app, "locked", |s| s.recovery == Recovery::Locked).await;
    let wrong = new_app.use_recovery_key("not the right words").await;
    assert!(matches!(wrong, Err(Error::WrongRecoveryKey)), "{wrong:?}");
    new_app
        .use_recovery_key(&format!(" {key}\n"))
        .await
        .unwrap();
    wait_for(&new_app, "unlocked", |s| s.recovery == Recovery::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn signing_out_leaves_nothing_behind() {
    let ann = register("ann").await;
    let phone = Phone::new().await;
    let sign_in = phone.sign_in();
    assert!(matches!(
        sign_in.find_server("nothing-here.invalid").await,
        Err(Error::NoServer | Error::Offline)
    ));
    sign_in.find_server(&phone.address).await.unwrap();
    let wrong = sign_in.with_password(ann.as_str(), "nope").await;
    assert!(matches!(wrong, Err(Error::WrongPassword)));
    assert_eq!(std::fs::read_dir(phone.folder.path()).unwrap().count(), 0);

    let app = phone.start(ann.as_str()).await;
    wait_for(&app, "first sync", |s| s.synced).await;
    app.sign_out().await.unwrap();
    assert!(phone.vault.0.lock().unwrap().is_empty());
    assert_eq!(std::fs::read_dir(phone.folder.path()).unwrap().count(), 0);
    assert!(phone.sign_in().restore().await.unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn being_signed_out_elsewhere_is_noticed() {
    let ann = register("ann").await;
    let phone = Phone::new().await;
    let app = phone.start(ann.as_str()).await;
    wait_for(&app, "first sync", |s| s.synced).await;
    let other_app = plain_client().await;
    other_app
        .matrix_auth()
        .login_username(&ann, PASSWORD)
        .send()
        .await
        .unwrap();
    let request = matrix_sdk::ruma::api::client::session::logout_all::v3::Request::new();
    other_app.send(request).await.unwrap();
    wait_for(&app, "the end", |s| s.expired).await;
}

/// Stands in for the relay between servers and push services. Returns its address, and what the
/// server sends it.
async fn relay() -> (String, mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!(
        "http://{}/_matrix/push/v1/notify",
        listener.local_addr().unwrap()
    );
    let (sender, receiver) = mpsc::unbounded_channel();
    let take = move |body: String| {
        let sender = sender.clone();
        async move {
            let _ = sender.send(body);
            axum::Json(serde_json::json!({ "rejected": [] }))
        }
    };
    let app = axum::Router::new().route("/_matrix/push/v1/notify", axum::routing::post(take));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, receiver)
}

/// The next push that is about something, and what it's about.
async fn next_push(pushes: &mut mpsc::UnboundedReceiver<String>) -> (String, OwnedEventId) {
    let next = async {
        loop {
            let push = pushes.recv().await.unwrap();
            if let Some(event) = read_push(push.as_bytes()) {
                return (push, event.expect("sent straight from the server"));
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(30), next)
        .await
        .expect("the server never sent a push")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn photos_are_announced_while_the_app_is_closed() {
    const WITHIN: Duration = Duration::from_secs(20);
    let (ann, ben) = (register("ann").await, register("ben").await);
    let (ann_phone, mut ben_phone) = (Phone::new().await, Phone::new().await);
    let (address, mut pushes) = relay().await;
    ben_phone.push_relay = address;
    let (ann_app, ben_app) =
        tokio::join!(ann_phone.start(ann.as_str()), ben_phone.start(ben.as_str()));
    // Servers let one person at a time have an address.
    let endpoint = format!("https://push.example.org/{}", ben.localpart());
    ben_app.set_endpoint(Some(endpoint.clone())).await.unwrap();
    wait_for(&ben_app, "the server knowing", |s| s.reachable).await;

    // A friend request, with the app closed.
    let ben_app = ben_phone.wake(ben_app).await;
    ann_app.add_friend(&ben).await.unwrap();
    let (_, event) = next_push(&mut pushes).await;
    let name = ann.localpart().to_owned();
    assert_eq!(
        ben_app.check(Some(&event), WITHIN).await.unwrap(),
        [Notice::Invite {
            from: ann.clone(),
            name: name.clone()
        }]
    );
    assert_eq!(ben_app.check(Some(&event), WITHIN).await.unwrap(), []);
    let room = ben_app.state().await.invites[0].room.clone();
    ben_app.accept(&room).await.unwrap();

    // Two photos, each waking the app from nothing. Neither push says more than that.
    let mut ben_app = ben_app;
    for count in 1..=2 {
        ben_app = ben_phone.wake(ben_app).await;
        ann_app
            .send(PHOTO.into(), 5, vec![ben.clone()])
            .await
            .unwrap();
        let (push, event) = next_push(&mut pushes).await;
        for secret in [ann.as_str(), &name, "photo", "encrypted"] {
            assert!(!push.contains(secret), "{secret} is in {push}");
        }
        assert!(push.contains(&endpoint));
        assert_eq!(
            ben_app.check(Some(&event), WITHIN).await.unwrap(),
            [Notice::Photos {
                from: ann.clone(),
                name: name.clone(),
                count
            }]
        );
        assert_eq!(ben_app.check(None, WITHIN).await.unwrap(), []);
    }

    // An ordinary message from another app looks the same until it's decrypted.
    let other_app = plain_client().await;
    other_app
        .matrix_auth()
        .login_username(&ann, PASSWORD)
        .send()
        .await
        .unwrap();
    other_app.sync_once(SyncSettings::new()).await.unwrap();
    let chat = other_app.get_room(&room).unwrap();
    assert!(chat.encryption_state().is_encrypted());
    chat.send(RoomMessageEventContent::text_plain("hi"))
        .await
        .unwrap();
    let (_, event) = next_push(&mut pushes).await;
    assert_eq!(ben_app.check(Some(&event), WITHIN).await.unwrap(), []);

    // Without a connection there's no way to tell.
    ben_phone.connected.send_replace(false);
    let quick = Duration::from_secs(1);
    assert!(ben_app.check(None, quick).await.is_err());
    ben_phone.connected.send_replace(true);

    // Photos that arrive on screen aren't mentioned afterwards.
    ben_app.set_awake(true);
    ann_app
        .send(PHOTO.into(), 5, vec![ben.clone()])
        .await
        .unwrap();
    wait_for(&ben_app, "a third photo", |s| {
        s.friends[0].waiting.len() == 3
    })
    .await;
    assert_eq!(ben_app.check(None, WITHIN).await.unwrap(), []);
    tokio::time::sleep(Duration::from_millis(200)).await;
    ben_app.set_awake(false);
    assert_eq!(ben_app.check(None, WITHIN).await.unwrap(), []);

    // Turned off.
    let pushers = || async {
        let client = plain_client().await;
        let login = client.matrix_auth().login_username(&ben, PASSWORD);
        login.send().await.unwrap();
        let request = get_pushers::v3::Request::new();
        client.send(request).await.unwrap().pushers.len()
    };
    assert_eq!(pushers().await, 1);
    ben_app.set_endpoint(None).await.unwrap();
    let gone = async {
        while pushers().await > 0 {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    tokio::time::timeout(WITHIN, gone).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn nothing_is_missed_when_the_app_dies_while_asking() {
    const WITHIN: Duration = Duration::from_secs(20);
    let Pair {
        ann: (_ann_phone, ann_app, ann),
        ben: (ben_phone, ben_app, ben),
    } = friends().await;
    let send = || async {
        let to = vec![ben.clone()];
        ann_app.send(PHOTO.into(), 5, to).await.unwrap();
        wait_for(&ann_app, "sent", |s| is(s, &ben, ActivityKind::Sent)).await;
    };
    let photos = |count| {
        [Notice::Photos {
            from: ann.clone(),
            name: ann.localpart().to_owned(),
            count,
        }]
    };

    // Before it has written down what it got. The server has the same to say next time, which the
    // Matrix library takes for old news.
    let ben_app = ben_phone.wake(ben_app).await;
    send().await;
    let before = std::fs::read(ben_phone.journal()).unwrap();
    assert_eq!(ben_app.check(None, WITHIN).await.unwrap(), photos(1));
    ben_app.stop().await;
    std::fs::write(ben_phone.journal(), before).unwrap();
    let ben_app = ben_phone.wake(ben_app).await;
    assert_eq!(ben_app.check(None, WITHIN).await.unwrap(), photos(1));

    // Before it has the answer. The server repeats that one too, without what came after it.
    send().await;
    ben_phone.deaf.store(true, Ordering::SeqCst);
    let quick = Duration::from_secs(1);
    assert!(ben_app.check(None, quick).await.is_err());
    ben_phone.deaf.store(false, Ordering::SeqCst);
    send().await;
    let ben_app = ben_phone.wake(ben_app).await;
    assert_eq!(ben_app.check(None, WITHIN).await.unwrap(), photos(3));
}
