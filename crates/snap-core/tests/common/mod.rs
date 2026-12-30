//! What every test against a real server needs.

use std::{collections::HashMap, sync::Mutex, time::Duration};

use matrix_sdk::{
    Client,
    ruma::api::client::uiaa::{AuthData, Dummy},
};
use snap_core::*;
use tokio::time::timeout;

pub const PASSWORD: &str = "correct horse battery";

pub fn server() -> String {
    std::env::var("SNAP_TEST_SERVER").unwrap_or_else(|_| "127.0.0.1:8008".into())
}

#[derive(Default)]
pub struct TestVault(pub Mutex<HashMap<String, String>>);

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

/// Makes an account with a name nobody else has.
pub async fn register(name: &str) -> OwnedUserId {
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

pub async fn plain_client() -> Client {
    Client::builder()
        .homeserver_url(format!("http://{}", server()))
        .build()
        .await
        .unwrap()
}

pub async fn wait_for(account: &Account, what: &str, check: impl Fn(&State) -> bool) -> State {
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
