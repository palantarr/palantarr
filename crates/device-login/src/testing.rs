//! An identity provider for tests: one client, one user, a device code
//! pending once and then approved, and refresh tokens used once each.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

use axum::{
    Form, Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use base64::Engine as _;
use serde_json::{Value, json};

/// Who approves every code.
pub const EMAIL: &str = "ada@example.com";

/// An ID token for `email` that expires at `exp`, signed by no one.
pub fn jwt(email: &str, exp: u64) -> String {
    let b = |v: Value| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v.to_string());
    format!("{}.{}.sig", b(json!({"alg": "RS256"})), b(json!({"exp": exp, "email": email})))
}

/// The provider, serving at `issuer`.
#[derive(Clone)]
pub struct Provider {
    pub issuer: String,
    client: String,
    state: Arc<Told>,
}

/// What it has given, and how it's to answer.
struct Told {
    polls: AtomicUsize,
    /// The refresh tokens given: the last, `r<n>`, is the one it takes.
    given: AtomicUsize,
    /// How long an ID token lasts, in seconds.
    lasts: AtomicU64,
    refuses: AtomicBool,
    broken: AtomicBool,
    /// The scope last asked for.
    scope: Mutex<String>,
}

type Answer = (StatusCode, Json<Value>);
type Asked = Form<BTreeMap<String, String>>;

impl Provider {
    /// One whose public client is `client`; its ID tokens last an hour.
    pub async fn start(client: &str) -> Provider {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider = Provider {
            issuer: format!("http://{}", listener.local_addr().unwrap()),
            client: client.to_owned(),
            state: Arc::new(Told {
                polls: AtomicUsize::new(0),
                given: AtomicUsize::new(0),
                lasts: AtomicU64::new(3600),
                refuses: AtomicBool::new(false),
                broken: AtomicBool::new(false),
                scope: Mutex::default(),
            }),
        };
        let app = Router::new()
            .route("/.well-known/openid-configuration", get(discovery))
            .route("/device/code", post(device_code))
            .route("/token", post(token))
            .with_state(provider.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        provider
    }

    /// How often it was asked whether the code is approved.
    pub fn polls(&self) -> usize {
        self.state.polls.load(Ordering::SeqCst)
    }

    /// The scope last asked for.
    pub fn scope(&self) -> String {
        self.state.scope.lock().unwrap().clone()
    }

    /// How many refresh tokens it has given: one signing in, one a refresh.
    pub fn given(&self) -> usize {
        self.state.given.load(Ordering::SeqCst)
    }

    /// ID tokens from now on last `seconds`.
    pub fn tokens_last(&self, seconds: u64) {
        self.state.lasts.store(seconds, Ordering::SeqCst);
    }

    /// Whether it refuses every refresh (the app's access revoked).
    pub fn refuses(&self, refuses: bool) {
        self.state.refuses.store(refuses, Ordering::SeqCst);
    }

    /// Whether its token endpoint is out of order (HTTP 503).
    pub fn breaks(&self, broken: bool) {
        self.state.broken.store(broken, Ordering::SeqCst);
    }

    /// The next tokens: an ID token and the refresh token it takes next.
    fn tokens(&self) -> Answer {
        let n = self.state.given.fetch_add(1, Ordering::SeqCst) + 1;
        let id_token = jwt(EMAIL, crate::now() + self.state.lasts.load(Ordering::SeqCst));
        (StatusCode::OK, Json(json!({ "id_token": id_token, "refresh_token": format!("r{n}") })))
    }
}

fn refused(error: &str) -> Answer {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": error })))
}

async fn discovery(State(p): State<Provider>) -> Json<Value> {
    let i = &p.issuer;
    Json(json!({
        "issuer": i,
        "device_authorization_endpoint": format!("{i}/device/code"),
        "token_endpoint": format!("{i}/token"),
    }))
}

async fn device_code(State(p): State<Provider>, Form(f): Asked) -> Answer {
    if f.get("client_id") != Some(&p.client) {
        return refused("invalid_client");
    }
    if !(f["scope"].contains("openid") && f["scope"].contains("offline_access")) {
        return refused("invalid_scope");
    }
    p.state.scope.lock().unwrap().clone_from(&f["scope"]);
    p.state.polls.store(0, Ordering::SeqCst);
    let code = json!({
        "device_code": "dc", "user_code": "WDJB-MJHT", "verification_uri": format!("{}/device", p.issuer),
        "interval": 1, "expires_in": 60,
    });
    (StatusCode::OK, Json(code))
}

async fn token(State(p): State<Provider>, Form(f): Asked) -> Answer {
    if p.state.broken.load(Ordering::SeqCst) {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": "temporarily_unavailable" })));
    }
    match f["grant_type"].as_str() {
        "urn:ietf:params:oauth:grant-type:device_code" if f["device_code"] == "dc" => {
            if p.state.polls.fetch_add(1, Ordering::SeqCst) == 0 {
                refused("authorization_pending")
            } else {
                p.tokens()
            }
        }
        "refresh_token"
            if !p.state.refuses.load(Ordering::SeqCst) && f["refresh_token"] == format!("r{}", p.given()) =>
        {
            p.tokens()
        }
        _ => refused("invalid_grant"),
    }
}
