//! A friend who accepts everyone, opens every photo and sends it straight back. For trying the
//! app out with only one phone. Give it an account of its own:
//!
//!     cargo run -p snap-core --example friend -- example.org robin
//!
//! The password is read from FRIEND_PASSWORD. Nothing is kept once it stops.

use std::{collections::HashMap, sync::Mutex};

use snap_core::{ActivityKind, App, SignIn, Vault};

#[derive(Default)]
struct Memory(Mutex<HashMap<String, String>>);

impl Vault for Memory {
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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(server), Some(username)) = (args.next(), args.next()) else {
        return Err("usage: friend <server> <username>".into());
    };
    let password = std::env::var("FRIEND_PASSWORD").map_err(|_| "FRIEND_PASSWORD is not set")?;
    let folder = tempfile::tempdir()?;
    let app = App {
        name: "Test friend".into(),
        website: "https://viewonce.example".parse()?,
        return_url: "example.viewonce.friend:/oauth".parse()?,
        id: "example.viewonce.friend".into(),
        push_relay: "https://push.example.org/_matrix/push/v1/notify".parse()?,
    };
    let sign_in = SignIn::new(
        folder.path().into(),
        std::sync::Arc::<Memory>::default(),
        app,
    );
    sign_in.find_server(&server).await?;
    let me = sign_in.with_password(&username, &password).await?;
    me.set_awake(true);
    println!("signed in as {}", me.id());

    let mut changes = me.changes();
    let mut seen_opened = 0;
    loop {
        changes.mark_unchanged();
        let state = me.state().await;
        for invite in &state.invites {
            me.accept(&invite.room).await?;
            println!("accepted {}", invite.from);
        }
        for friend in &state.friends {
            if let Some(sent) = &friend.activity
                && sent.kind == ActivityKind::Opened
                && sent.at > seen_opened
            {
                seen_opened = sent.at;
                println!("{} opened the photo", friend.id);
            }
            for photo in friend.waiting.iter().filter(|w| w.ready) {
                let Some(jpeg) = me.photo(&photo.id) else {
                    continue;
                };
                if me.reveal(&photo.id).await? {
                    me.close(&photo.id);
                    println!("sending back {} KB to {}", jpeg.len() / 1024, friend.id);
                    me.send(jpeg.to_vec(), photo.seconds, vec![friend.id.clone()])
                        .await?;
                }
            }
        }
        changes.changed().await?;
    }
}
