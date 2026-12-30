//! Two people, two phones, one real server. Start it with `scripts/test_server.sh`, then run
//! `cargo test -p snap-core -- --ignored`.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use matrix_sdk::{
    Client,
    ruma::api::client::{
        room::create_room::v3 as create_room,
        uiaa::{AuthData, Dummy},
    },
};
use snap_core::*;
use tempfile::TempDir;
use tokio::{io::copy_bidirectional, net::TcpListener, sync::watch, time::timeout};

const PASSWORD: &str = "correct horse battery";
/// Starts like a JPEG, and is easy to recognise if it ever ends up on disk.
const PHOTO: &[u8] = b"\xFF\xD8\xFF\xE0 wish you were here, wish you were here";

fn server() -> String {
    std::env::var("SNAP_TEST_SERVER").unwrap_or_else(|_| "127.0.0.1:8008".into())
}

#[derive(Default)]
struct TestVault(Mutex<HashMap<String, String>>);

impl Vault for TestVault {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(key.into(), value.into());
        Ok(())
    }
    fn remove(&self, key: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

/// A phone with a connection that can be cut.
struct Phone {
    folder: TempDir,
    vault: Arc<TestVault>,
    connected: watch::Sender<bool>,
    address: String,
}

impl Phone {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let connected = watch::Sender::new(true);
        let state = connected.subscribe();
        tokio::spawn(async move {
            while let Ok((mut near, _)) = listener.accept().await {
                let mut state = state.clone();
                tokio::spawn(async move {
                    if !*state.borrow() {
                        return;
                    }
                    let mut far = tokio::net::TcpStream::connect(server()).await.unwrap();
                    tokio::select! {
                        _ = copy_bidirectional(&mut near, &mut far) => {}
                        _ = state.wait_for(|connected| !connected) => {}
                    }
                });
            }
        });
        Self {
            folder: TempDir::new().unwrap(),
            vault: Arc::default(),
            connected,
            address,
        }
    }

    fn sign_in(&self) -> SignIn {
        let app = App {
            name: "Test phone".into(),
            website: "https://viewonce.example".parse().unwrap(),
            return_url: "example.viewonce.client:/oauth".parse().unwrap(),
        };
        SignIn::new(self.folder.path().into(), self.vault.clone(), app)
    }

    async fn start(&self, name: &str) -> Arc<Account> {
        let sign_in = self.sign_in();
        let info = sign_in.find_server(&self.address).await.unwrap();
        assert!(info.password && !info.oauth);
        sign_in.with_password(name, PASSWORD).await.unwrap()
    }

    /// Kills the app and opens it again.
    async fn restart(&self, account: Arc<Account>) -> Arc<Account> {
        account.stop().await;
        drop(account);
        self.sign_in()
            .restore()
            .await
            .unwrap()
            .expect("still signed in")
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

/// Makes an account with a name nobody else has.
async fn register(name: &str) -> OwnedUserId {
    let unique = matrix_sdk::ruma::TransactionId::new().to_string()[..8].to_owned();
    let client = plain_client().await;
    let mut request = matrix_sdk::ruma::api::client::account::register::v3::Request::new();
    request.username = Some(format!("{name}-{unique}"));
    request.password = Some(PASSWORD.into());
    request.auth = Some(AuthData::Dummy(Dummy::new()));
    client
        .matrix_auth()
        .register(request)
        .await
        .unwrap()
        .user_id
}

async fn plain_client() -> Client {
    Client::builder()
        .homeserver_url(format!("http://{}", server()))
        .build()
        .await
        .unwrap()
}

async fn wait_for(account: &Account, what: &str, check: impl Fn(&State) -> bool) -> State {
    let mut changes = account.changes();
    let wait = async {
        loop {
            changes.mark_unchanged();
            let state = account.state().await;
            if check(&state) {
                return state;
            }
            changes.changed().await.unwrap();
        }
    };
    match timeout(Duration::from_secs(30), wait).await {
        Ok(state) => state,
        Err(_) => panic!("never happened: {what}\n{:#?}", account.state().await),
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
