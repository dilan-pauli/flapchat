//! Signing in on a server's own page. A thin layer in front of the test server adds the two ways
//! that servers do this, and checks what the app asks it for. The tests play the browser.

mod common;

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State as Shared},
    http::StatusCode,
    response::Response,
};
use common::{PASSWORD, TestVault, register, server, wait_for};
use serde_json::{Value, json};
use snap_core::*;
use tempfile::TempDir;
use tokio::net::TcpListener;
use url::Url;

const RETURN: &str = "example.viewonce.client:/oauth";

#[derive(Clone)]
struct Front {
    address: String,
    username: String,
    /// OAuth, or else an older server with its own single sign-on.
    oauth: bool,
    accepts_unknown_apps: bool,
    http: reqwest::Client,
    registration: Arc<Mutex<Option<Value>>>,
    /// The scopes asked for, which say what this phone is called.
    scope: Arc<Mutex<String>>,
}

impl Front {
    async fn start(username: &UserId, oauth: bool, accepts_unknown_apps: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let front = Self {
            address: format!("http://{}", listener.local_addr().unwrap()),
            username: username.to_string(),
            oauth,
            accepts_unknown_apps,
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            registration: Arc::default(),
            scope: Arc::default(),
        };
        let app = Router::new().fallback(answer).with_state(front.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        front
    }

    /// What a server does once someone has proved who they are.
    async fn log_in(&self, device: Option<&str>) -> Value {
        let body = json!({
            "type": "m.login.password",
            "identifier": { "type": "m.id.user", "user": self.username },
            "password": PASSWORD,
            "device_id": device,
            "refresh_token": true,
        });
        self.post("/_matrix/client/v3/login", body).await
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        let url = format!("http://{}{path}", server());
        self.http
            .post(url)
            .json(&body)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }
}

fn reply(status: StatusCode, body: Value) -> Response {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn form(body: &[u8], key: &str) -> Option<String> {
    url::form_urlencoded::parse(body)
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

async fn answer(Shared(front): Shared<Front>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body = to_bytes(body, usize::MAX).await.unwrap();
    let path = parts.uri.path();
    let address = &front.address;
    match (parts.method.as_str(), path) {
        ("GET", p) if p.ends_with("/auth_metadata") && front.oauth => {
            let mut metadata = json!({
                "issuer": format!("{address}/"),
                "authorization_endpoint": format!("{address}/authorize"),
                "token_endpoint": format!("{address}/token"),
                "revocation_endpoint": format!("{address}/revoke"),
                "response_types_supported": ["code"],
                "response_modes_supported": ["query", "fragment"],
                "grant_types_supported": ["authorization_code", "refresh_token"],
                "code_challenge_methods_supported": ["S256"],
                "prompt_values_supported": ["create"],
            });
            if front.accepts_unknown_apps {
                metadata["registration_endpoint"] = json!(format!("{address}/register"));
            }
            reply(StatusCode::OK, metadata)
        }
        ("POST", "/register") => {
            let registration: Value = serde_json::from_slice(&body).unwrap();
            *front.registration.lock().unwrap() = Some(registration);
            reply(
                StatusCode::CREATED,
                json!({ "client_id": "given-by-server" }),
            )
        }
        ("POST", "/token") => {
            let session = match form(&body, "grant_type").as_deref() {
                Some("authorization_code") => {
                    assert_eq!(form(&body, "code").as_deref(), Some("proof"));
                    assert_eq!(form(&body, "redirect_uri").as_deref(), Some(RETURN));
                    assert!(form(&body, "code_verifier").is_some());
                    let scope = front.scope.lock().unwrap().clone();
                    let device = scope
                        .split(' ')
                        .find_map(|s| s.strip_prefix("urn:matrix:client:device:"));
                    front.log_in(device).await
                }
                Some("refresh_token") => {
                    let token = form(&body, "refresh_token");
                    front
                        .post(
                            "/_matrix/client/v3/refresh",
                            json!({ "refresh_token": token }),
                        )
                        .await
                }
                other => panic!("unexpected grant: {other:?}"),
            };
            let tokens = json!({
                "access_token": session["access_token"],
                "refresh_token": session["refresh_token"],
                "token_type": "Bearer",
                "expires_in": 2,
            });
            reply(StatusCode::OK, tokens)
        }
        ("POST", "/revoke") => reply(StatusCode::OK, json!({})),
        ("GET", "/_matrix/client/v3/login") if !front.oauth => {
            let provider = json!({ "id": "work", "name": "Example Inc" });
            let flow = json!({ "type": "m.login.sso", "identity_providers": [provider] });
            reply(
                StatusCode::OK,
                json!({ "flows": [flow, { "type": "m.login.token" }] }),
            )
        }
        ("POST", "/_matrix/client/v3/login") if !front.oauth => {
            let login: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(login["type"], "m.login.token");
            assert_eq!(login["token"], "proof");
            reply(StatusCode::OK, front.log_in(None).await)
        }
        _ => {
            let url = format!("http://{}{}", server(), parts.uri);
            let mut onward = front.http.request(parts.method, url).body(body);
            for name in ["authorization", "content-type"] {
                if let Some(value) = parts.headers.get(name) {
                    onward = onward.header(name, value);
                }
            }
            let answer = onward.send().await.unwrap();
            let mut back = Response::builder().status(answer.status());
            if let Some(kind) = answer.headers().get("content-type") {
                back = back.header("content-type", kind);
            }
            back.body(Body::from(answer.bytes().await.unwrap()))
                .unwrap()
        }
    }
}

fn sign_in(folder: &TempDir, vault: &Arc<TestVault>) -> SignIn {
    let app = App {
        name: "Test phone".into(),
        website: "https://viewonce.example".parse().unwrap(),
        return_url: RETURN.parse().unwrap(),
        id: "example.viewonce.client".into(),
        push_relay: "https://push.example.org/_matrix/push/v1/notify"
            .parse()
            .unwrap(),
    };
    SignIn::new(folder.path().into(), vault.clone(), app)
}

fn query(page: &Url, key: &str) -> Option<String> {
    form(page.query().unwrap_or_default().as_bytes(), key)
}

/// Outlives several access tokens, then starts the app again with whatever was saved.
async fn stays_signed_in(folder: &TempDir, vault: &Arc<TestVault>, account: Arc<Account>) {
    account.set_awake(true);
    wait_for(&account, "first sync", |s| s.synced).await;
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    account.stop().await;
    drop(account);
    let account = sign_in(folder, vault)
        .restore()
        .await
        .unwrap()
        .expect("still signed in");
    account.set_awake(true);
    let online = |s: &State| s.connection == Connection::Online && !s.expired;
    wait_for(&account, "online after a restart", online).await;
    account.sign_out().await.unwrap();
    assert!(vault.0.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn oauth() {
    let ann = register("ann").await;
    let front = Front::start(&ann, true, true).await;
    let (folder, vault) = (TempDir::new().unwrap(), Arc::default());
    let app = sign_in(&folder, &vault);
    let info = app.find_server(&front.address).await.unwrap();
    assert!(info.oauth && info.can_register && !info.password);

    let how = Browser::Oauth {
        register: true,
        client_id: None,
    };
    let page = app.with_browser(how).await.unwrap();
    assert!(
        page.as_str()
            .starts_with(&format!("{}/authorize?", front.address)),
        "{page}"
    );
    assert_eq!(
        query(&page, "client_id").as_deref(),
        Some("given-by-server")
    );
    assert_eq!(query(&page, "redirect_uri").as_deref(), Some(RETURN));
    assert_eq!(
        query(&page, "code_challenge_method").as_deref(),
        Some("S256")
    );
    assert_eq!(query(&page, "prompt").as_deref(), Some("create"));
    *front.scope.lock().unwrap() = query(&page, "scope").unwrap();
    // What Matrix Authentication Service insists on from a phone app.
    let registration = front.registration.lock().unwrap().clone().unwrap();
    assert_eq!(registration["application_type"], "native");
    assert_eq!(registration["client_uri"], "https://viewonce.example/");
    assert_eq!(registration["client_name"], "Test phone");
    assert_eq!(registration["redirect_uris"], json!([RETURN]));
    assert_eq!(registration["token_endpoint_auth_method"], "none");

    let state = query(&page, "state").unwrap();
    let link = format!("{RETURN}?code=proof&state={state}")
        .parse()
        .unwrap();
    let account = app.returned(link).await.unwrap();
    assert_eq!(account.id(), ann);
    stays_signed_in(&folder, &vault, account).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn oauth_can_be_abandoned() {
    let ann = register("ann").await;
    let front = Front::start(&ann, true, true).await;
    let (folder, vault) = (TempDir::new().unwrap(), Arc::default());
    let app = sign_in(&folder, &vault);
    app.find_server(&front.address).await.unwrap();
    let how = || Browser::Oauth {
        register: false,
        client_id: None,
    };

    let page = app.with_browser(how()).await.unwrap();
    assert_eq!(query(&page, "prompt"), None);
    let state = query(&page, "state").unwrap();
    let link: Url = format!("{RETURN}?error=access_denied&state={state}")
        .parse()
        .unwrap();
    let outcome = app.returned(link.clone()).await;
    assert!(
        matches!(outcome, Err(Error::Cancelled)),
        "{:?}",
        outcome.err()
    );
    // A link can't be used twice, or by a sign-in it wasn't meant for.
    assert!(matches!(app.returned(link).await, Err(Error::Interrupted)));
    app.with_browser(how()).await.unwrap();
    let forged = format!("{RETURN}?code=proof&state=forged").parse().unwrap();
    assert!(matches!(
        app.returned(forged).await,
        Err(Error::Interrupted)
    ));

    app.with_browser(how()).await.unwrap();
    app.cancel().await;
    assert!(!app.waiting().await);
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn oauth_with_a_client_id_from_the_owner() {
    let ann = register("ann").await;
    let front = Front::start(&ann, true, false).await;
    let (folder, vault) = (TempDir::new().unwrap(), Arc::default());
    let app = sign_in(&folder, &vault);
    app.find_server(&front.address).await.unwrap();
    let with_id = |client_id: Option<&str>| Browser::Oauth {
        register: false,
        client_id: client_id.map(Into::into),
    };
    let refused = app.with_browser(with_id(None)).await;
    assert!(matches!(refused, Err(Error::NeedsClientId)), "{refused:?}");

    let page = app
        .with_browser(with_id(Some(" from-the-owner ")))
        .await
        .unwrap();
    assert_eq!(query(&page, "client_id").as_deref(), Some("from-the-owner"));
    *front.scope.lock().unwrap() = query(&page, "scope").unwrap();
    let state = query(&page, "state").unwrap();
    let link = format!("{RETURN}?code=proof&state={state}")
        .parse()
        .unwrap();
    let account = app.returned(link).await.unwrap();
    stays_signed_in(&folder, &vault, account).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a server"]
async fn single_sign_on() {
    let ann = register("ann").await;
    let front = Front::start(&ann, false, false).await;
    let (folder, vault) = (TempDir::new().unwrap(), Arc::default());
    let app = sign_in(&folder, &vault);
    let info = app.find_server(&front.address).await.unwrap();
    assert!(!info.oauth && !info.password);
    assert_eq!(info.providers[0].name, "Example Inc");

    let work = || Browser::Provider { id: "work".into() };
    let page = app.with_browser(work()).await.unwrap();
    assert!(page.path().ends_with("/login/sso/redirect/work"), "{page}");
    let back = query(&page, "redirectUrl").unwrap();
    assert!(back.starts_with(RETURN));

    // Someone else's token, slipped in through a link of their own.
    let forged = format!("{RETURN}?loginToken=proof").parse().unwrap();
    assert!(matches!(
        app.returned(forged).await,
        Err(Error::Interrupted)
    ));

    let page = app.with_browser(work()).await.unwrap();
    let mut link: Url = query(&page, "redirectUrl").unwrap().parse().unwrap();
    link.query_pairs_mut().append_pair("loginToken", "proof");
    let account = app.returned(link).await.unwrap();
    assert_eq!(account.id(), ann);
    stays_signed_in(&folder, &vault, account).await;
}
