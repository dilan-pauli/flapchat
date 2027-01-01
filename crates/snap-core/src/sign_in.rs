//! From a server's address to an account, using whatever sign-in that server offers.

use std::{path::PathBuf, sync::Arc};

use matrix_sdk::{
    Client,
    authentication::oauth::{
        ClientId, OAuthError,
        registration::{ApplicationType, ClientMetadata, Localized, OAuthGrantType},
    },
    ruma::{
        api::client::{
            discovery::get_authorization_server_metadata::v1::Prompt,
            session::get_login_types::v3::LoginType,
        },
        serde::Raw,
    },
};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use url::Url;

use crate::{
    Account, Error, Result, Vault,
    store::{self, Home, Stored, StoredSession},
};

/// Who this build of the app says it is. Shown to people by their server.
#[derive(Debug, Clone)]
pub struct App {
    pub name: String,
    pub website: Url,
    /// Where a browser goes to come back to the app, such as `com.example.app:/oauth`.
    pub return_url: Url,
    /// Tells apart notifications for this app from those for any other.
    pub id: String,
    /// Passes notifications on from Matrix servers to phones' push services.
    pub push_relay: Url,
}

/// The ways in that a server offers.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    /// The server's own name for itself, for display.
    pub name: String,
    /// Username to start with, if a whole Matrix ID was typed.
    pub username: Option<String>,
    /// Sign in on the server's own page.
    pub oauth: bool,
    /// That page can also make new accounts.
    pub can_register: bool,
    pub password: bool,
    pub providers: Vec<Provider>,
}

/// A company or organisation the server lets people sign in through.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Provider {
    /// Empty when the server doesn't say which one it uses.
    pub id: String,
    pub name: String,
}

/// Sign-in that happens in the browser.
#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Browser {
    Oauth {
        #[serde(default)]
        register: bool,
        /// For servers that don't let unknown apps introduce themselves.
        #[serde(default)]
        client_id: Option<String>,
    },
    Provider {
        id: String,
    },
}

/// An account that is being set up. Its folder is thrown away unless sign-in succeeds.
struct Attempt {
    home: Home,
    client: Client,
    way: Way,
}

enum Way {
    Password,
    Oauth,
    /// Holds a random value that has to come back unchanged, so nobody else can finish a sign-in
    /// they didn't start.
    Provider {
        state: String,
    },
}

pub struct SignIn {
    root: PathBuf,
    vault: Arc<dyn Vault>,
    app: App,
    homeserver: Mutex<Option<Url>>,
    attempt: Mutex<Option<Attempt>>,
}

impl SignIn {
    /// `root` is a folder only this app can read.
    pub fn new(root: PathBuf, vault: Arc<dyn Vault>, app: App) -> Self {
        Self {
            root,
            vault,
            app,
            homeserver: Mutex::default(),
            attempt: Mutex::default(),
        }
    }

    /// Opens the account that was signed in last time, if there is one. Works offline.
    pub async fn restore(&self) -> Result<Option<Arc<Account>>> {
        let stored = store::load(&self.vault).await?;
        store::tidy(&self.root, stored.as_ref().map(|s| s.home.folder.as_str())).await;
        let Some(stored) = stored else {
            return Ok(None);
        };
        let client = stored.home.client(&self.root).await?;
        client.restore_session(stored.session.clone()).await?;
        self.open(client, stored).await.map(Some)
    }

    /// Removes an account that can't be opened, with everything it left on the phone.
    pub async fn wipe(&self) -> Result<()> {
        self.cancel().await;
        store::forget(&self.vault).await?;
        store::tidy(&self.root, None).await;
        Ok(())
    }

    /// Finds a server from its name, its address, or someone's whole Matrix ID.
    pub async fn find_server(&self, typed: &str) -> Result<ServerInfo> {
        let (username, address) = split_address(typed);
        if address.is_empty() {
            return Err(Error::NoServer);
        }
        if address.starts_with("http://") && !is_this_device(&address) {
            return Err(Error::Insecure);
        }
        let client = store::builder()?
            .server_name_or_homeserver_url(&address)
            .build()
            .await?;
        let homeserver = client.homeserver();
        if homeserver.scheme() != "https" && !is_this_device(homeserver.as_str()) {
            return Err(Error::Insecure);
        }

        let mut info = ServerInfo {
            name: client
                .server()
                .as_ref()
                .unwrap_or(&homeserver)
                .host_str()
                .unwrap_or(&address)
                .to_owned(),
            username,
            oauth: false,
            can_register: false,
            password: false,
            providers: Vec::new(),
        };
        match client.oauth().server_metadata().await {
            Ok(metadata) => {
                info.oauth = true;
                info.can_register = metadata.prompt_values_supported.contains(&Prompt::Create);
            }
            Err(error) if error.is_not_supported() => {
                for flow in client.matrix_auth().get_login_types().await?.flows {
                    match flow {
                        LoginType::Password(_) => info.password = true,
                        LoginType::Sso(sso) if sso.identity_providers.is_empty() => {
                            info.providers.push(Provider {
                                id: String::new(),
                                name: info.name.clone(),
                            });
                        }
                        LoginType::Sso(sso) => {
                            info.providers
                                .extend(sso.identity_providers.into_iter().map(|p| Provider {
                                    id: p.id,
                                    name: p.name,
                                }))
                        }
                        _ => {}
                    }
                }
            }
            Err(error) => return Err(OAuthError::from(error).into()),
        }
        *self.homeserver.lock().await = Some(homeserver);
        Ok(info)
    }

    pub async fn with_password(&self, username: &str, password: &str) -> Result<Arc<Account>> {
        let attempt = self.begin(Way::Password).await?;
        let login = attempt
            .client
            .matrix_auth()
            .login_username(username.trim(), password)
            .initial_device_display_name(&self.app.name)
            .request_refresh_token()
            .send()
            .await;
        if let Err(error) = login {
            self.abandon(attempt).await;
            use matrix_sdk::ruma::api::error::ErrorKind;
            return Err(match error.client_api_error_kind() {
                Some(ErrorKind::Forbidden) => Error::WrongPassword,
                _ => error.into(),
            });
        }
        self.complete(attempt).await
    }

    /// Returns the page to open. [`SignIn::returned`] finishes the job once it leads back.
    pub async fn with_browser(&self, how: Browser) -> Result<Url> {
        self.cancel().await;
        let state = matrix_sdk::ruma::TransactionId::new().to_string();
        let way = match &how {
            Browser::Oauth { .. } => Way::Oauth,
            Browser::Provider { .. } => Way::Provider {
                state: state.clone(),
            },
        };
        let attempt = self.begin(way).await?;
        match self.page(&attempt.client, how, &state).await {
            Ok(page) => {
                *self.attempt.lock().await = Some(attempt);
                Ok(page)
            }
            Err(error) => {
                self.abandon(attempt).await;
                Err(error)
            }
        }
    }

    async fn page(&self, client: &Client, how: Browser, state: &str) -> Result<Url> {
        match how {
            Browser::Oauth {
                register,
                client_id,
            } => {
                let oauth = client.oauth();
                let registration = match client_id.filter(|id| !id.trim().is_empty()) {
                    Some(id) => {
                        oauth.restore_registered_client(ClientId::new(id.trim().to_owned()));
                        None
                    }
                    None => Some(self.introduction()?.into()),
                };
                let mut login = oauth.login(self.app.return_url.clone(), None, registration, None);
                if register {
                    login = login.prompt(vec![Prompt::Create]);
                }
                Ok(login.build().await?.url)
            }
            Browser::Provider { id } => {
                let mut back = self.app.return_url.clone();
                back.query_pairs_mut().append_pair("state", state);
                let page = client
                    .matrix_auth()
                    .get_sso_login_url(back.as_str(), Some(id.as_str()).filter(|id| !id.is_empty()))
                    .await?;
                page.parse().map_err(|_| Error::NoServer)
            }
        }
    }

    fn introduction(&self) -> Result<Raw<ClientMetadata>> {
        let metadata = ClientMetadata {
            client_name: Some(Localized::new(self.app.name.clone(), [])),
            ..ClientMetadata::new(
                ApplicationType::Native,
                vec![OAuthGrantType::AuthorizationCode {
                    redirect_uris: vec![self.app.return_url.clone()],
                }],
                Localized::new(self.app.website.clone(), []),
            )
        };
        Raw::new(&metadata).map_err(|e| Error::Other(e.to_string()))
    }

    /// Finishes a sign-in with the link that brought the person back.
    pub async fn returned(&self, link: Url) -> Result<Arc<Account>> {
        let attempt = self.attempt.lock().await.take().ok_or(Error::Interrupted)?;
        let outcome = match &attempt.way {
            Way::Oauth => attempt
                .client
                .oauth()
                .finish_login(link.into())
                .await
                .map_err(Error::from),
            Way::Provider { state } => self.redeem(&attempt.client, state, &link).await,
            Way::Password => Err(Error::Interrupted),
        };
        match outcome {
            Ok(()) => self.complete(attempt).await,
            Err(error) => {
                self.abandon(attempt).await;
                Err(error)
            }
        }
    }

    async fn redeem(&self, client: &Client, expected: &str, link: &Url) -> Result<()> {
        let find = |key: &str| {
            link.query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
        };
        if find("state").as_deref() != Some(expected) {
            return Err(Error::Interrupted);
        }
        let token = find("loginToken").ok_or(Error::Cancelled)?;
        client
            .matrix_auth()
            .login_token(&token)
            .initial_device_display_name(&self.app.name)
            .request_refresh_token()
            .send()
            .await?;
        Ok(())
    }

    /// Whether we're waiting for someone to come back from the browser.
    pub async fn waiting(&self) -> bool {
        self.attempt.lock().await.is_some()
    }

    pub async fn cancel(&self) {
        if let Some(attempt) = self.attempt.lock().await.take() {
            self.abandon(attempt).await;
        }
    }

    async fn begin(&self, way: Way) -> Result<Attempt> {
        let homeserver = self.homeserver.lock().await.clone();
        let home = Home::new(homeserver.ok_or(Error::Interrupted)?)?;
        match home.client(&self.root).await {
            Ok(client) => Ok(Attempt { home, client, way }),
            Err(error) => {
                home.delete(&self.root).await;
                Err(error)
            }
        }
    }

    async fn abandon(&self, attempt: Attempt) {
        drop(attempt.client);
        attempt.home.delete(&self.root).await;
    }

    async fn complete(&self, attempt: Attempt) -> Result<Arc<Account>> {
        let Some(session) = StoredSession::of(&attempt.client) else {
            self.abandon(attempt).await;
            return Err(Error::Interrupted);
        };
        let stored = Stored {
            home: attempt.home,
            session,
        };
        store::save(&self.vault, &stored).await?;
        self.open(attempt.client, stored).await
    }

    async fn open(&self, client: Client, stored: Stored) -> Result<Arc<Account>> {
        let app = self.app.clone();
        Account::open(client, stored, self.root.clone(), self.vault.clone(), app).await
    }
}

/// Splits `@me:example.org` into a username and a server. Anything else is all server.
fn split_address(typed: &str) -> (Option<String>, String) {
    let typed = typed.trim().trim_end_matches('/');
    if let Some((name, server)) = typed.strip_prefix('@').and_then(|id| id.split_once(':')) {
        return (Some(name.to_owned()), server.to_lowercase());
    }
    // Written like an email address.
    if let Some((name, server)) = typed.split_once('@')
        && !typed.contains("://")
    {
        return (Some(name.to_owned()), server.to_lowercase());
    }
    (None, typed.to_lowercase())
}

/// Plain HTTP never leaves the device in this case. Only useful for testing.
fn is_this_device(address: &str) -> bool {
    Url::parse(address)
        .ok()
        .and_then(|url| {
            url.host_str()
                .map(|h| matches!(h, "localhost" | "127.0.0.1"))
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_can_be_typed_in_many_ways() {
        let me = Some("me".to_owned());
        for (typed, expected) in [
            ("example.org", (None, "example.org")),
            (" Example.org/ ", (None, "example.org")),
            (
                "https://matrix.example.org",
                (None, "https://matrix.example.org"),
            ),
            ("@me:example.org", (me.clone(), "example.org")),
            ("@me:example.org:8448", (me.clone(), "example.org:8448")),
            ("me@example.org", (me.clone(), "example.org")),
        ] {
            assert_eq!(
                split_address(typed),
                (expected.0, expected.1.to_owned()),
                "{typed}"
            );
        }
    }

    #[test]
    fn plain_http_is_only_for_this_device() {
        assert!(is_this_device("http://localhost:8008"));
        assert!(!is_this_device("http://localhost.example.org"));
        assert!(!is_this_device("http://192.168.0.2"));
    }
}
