//! Session viewers: started, kept alive and ended for one user and item,
//! behind the login, the permission and the item's policies (fail closed);
//! and their stream, passed on unread to whoever has the grant.

#![allow(clippy::unwrap_used)]

mod common;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use futures::{SinkExt as _, StreamExt as _};
use palantarr_sdk::{
    FromPlayer, Manifest, MediaType, OfferedCapability, PolicyAnswer, PolicyQuery, SESSION_ENDS_AFTER_SECS,
    SESSION_PROTOCOL, SessionFrame, SessionInputs, SessionPlace, SessionRequest, SessionStart, SessionState, Viewer,
    ViewerInput, ViewerOpen, ViewerVerb,
    runtime::{KeptSessions, Plugin, PluginError, SessionStream, caller},
    service,
};
use palantarr_server::{api, auth, media_address, registry::Registry, sessions};
use serde_json::{Value, json};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{Error, client::IntoClientRequest as _},
};

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

const TAPE: &str = r#"{"item": {"plugin": "deck", "media_type": "tape", "item_id": "t1"}}"#;

/// Plays tapes, one at a time: each message heard is said back as a frame.
struct Deck {
    running: Arc<KeptSessions<()>>,
    /// The last it started.
    last: Arc<Mutex<String>>,
    /// Where the user of the last asked for had got to.
    place: Arc<Mutex<Option<SessionPlace>>>,
}

fn viewer(id: &str, open: ViewerOpen) -> Viewer {
    Viewer { open, input: ViewerInput::Captured, ..Viewer::link(id, "Deck", ViewerVerb::Play, ["audio/tape"]) }
}

#[async_trait]
impl Plugin for Deck {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "deck".into(),
            name: "Deck".into(),
            version: "0.1.0".into(),
            media_types: vec![MediaType::new("tape", "Tapes")],
            viewers: vec![viewer("play", ViewerOpen::Session), viewer("link", ViewerOpen::Link)],
            ..Default::default()
        }
    }

    async fn start_session(&self, asked: SessionRequest) -> Result<SessionStart, PluginError> {
        assert!(caller().is_some(), "it's told who it's for");
        assert_eq!((asked.viewer.as_str(), asked.item.item.item_id.as_str()), ("play", "t1"));
        self.place.lock().unwrap().clone_from(&asked.place);
        Ok(match self.running.start(Duration::from_secs(asked.ends_after_secs), ())? {
            Some(id) => {
                id.clone_into(&mut self.last.lock().unwrap());
                SessionStart::Started { id, inputs: SessionInputs { keys: true, ..Default::default() } }
            }
            None => SessionStart::Full { message: "The deck is in use".into() },
        })
    }

    async fn session_alive(&self, id: &str) -> Result<SessionState, PluginError> {
        Ok(match self.running.alive(id) {
            true => SessionState::Running,
            false => SessionState::Ended { message: Some("The tape ran out".into()) },
        })
    }

    async fn end_session(&self, id: &str) -> Result<(), PluginError> {
        self.running.end(id);
        Ok(())
    }

    async fn session_stream(&self, id: &str) -> Result<SessionStream, PluginError> {
        self.running.get(id).ok_or_else(|| PluginError::BadRequest("no such session".into()))?;
        let (stream, mut player) = SessionStream::new();
        tokio::spawn(async move {
            while let Some(heard) = player.from_player.recv().await {
                let said = serde_json::to_vec(&heard).unwrap();
                player.frame(SessionFrame::sound(1, said)).await;
            }
        });
        Ok(stream)
    }
}

/// Answers as `says`: 0 no, 1 yes, 2 it can't.
struct Rules {
    says: Arc<AtomicU8>,
}

#[async_trait]
impl Plugin for Rules {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "rules".into(),
            name: "Rules".into(),
            version: "0.1.0".into(),
            media_types: vec![MediaType::new("tape", "Tapes")],
            offers: vec![OfferedCapability::new(service::POLICY)],
            ..Default::default()
        }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        match self.says.load(Ordering::SeqCst) {
            2 => Err(PluginError::Upstream("down".into())),
            yes => Ok(PolicyAnswer { allowed: vec![yes == 1; q.items.len()] }),
        }
    }
}

/// A server with a login, its deck, and what the deck runs.
struct Setup {
    server: common::Server,
    state: api::AppState,
    running: Arc<KeptSessions<()>>,
    last: Arc<Mutex<String>>,
    /// Where the deck is served.
    deck: String,
    place: Arc<Mutex<Option<SessionPlace>>>,
}

async fn setup() -> Setup {
    setup_at(None).await
}

/// The same, large media coming by `media`.
async fn setup_at(media: Option<&str>) -> Setup {
    let media = media_address::Deployed { address: media.map(str::to_owned), ..Default::default() };
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .with_media_address(media)
        .with_admins(["ada@example.com".into()]);
    let server = common::Server::serve(state.clone()).await;
    let (running, last) = (Arc::new(KeptSessions::new(1)), Arc::<Mutex<String>>::default());
    let place = Arc::<Mutex<Option<SessionPlace>>>::default();
    let deck = Deck { running: running.clone(), last: last.clone(), place: place.clone() };
    let deck = server.serve_plugin(deck, common::Answers::default()).await;
    server.register_url(&deck, None).await;
    Setup { server, state, running, last, deck, place }
}

impl Setup {
    async fn ask(&self, who: &str, method: reqwest::Method, path: &str, body: Option<&str>) -> reqwest::Response {
        let url = format!("{}/api/v1/viewers/deck/{path}", self.server.ui);
        let ask = palantarr_sdk::testing::client().request(method, url).header(auth::EMAIL_HEADER, who);
        let ask = match body {
            Some(body) => ask.header("content-type", "application/json").body(body.to_owned()),
            None => ask,
        };
        ask.send().await.unwrap()
    }

    /// A session Ada started: its id and stream.
    async fn started(&self) -> (String, String) {
        let r = self.ask("ada@example.com", reqwest::Method::POST, "play/sessions", Some(TAPE)).await;
        assert_eq!(r.status(), 200);
        let started: Value = r.json().await.unwrap();
        assert_eq!(started["state"], "started");
        assert_eq!(started["inputs"], json!({"keys": true, "pointer": false, "pads": 0}));
        assert!(started["alive_every_secs"].as_u64().unwrap() * 2 < SESSION_ENDS_AFTER_SECS);
        let text = |k: &str| started[k].as_str().unwrap().to_owned();
        assert!(text("url").starts_with("/api/v1/session-grants/"));
        assert!(!text("url").contains(&text("id")), "the frame's grant isn't what keeps it alive or ends it");
        (text("id"), text("url"))
    }

    async fn alive(&self, who: &str, id: &str) -> (u16, Value) {
        let r = self.ask(who, reqwest::Method::POST, &format!("play/sessions/{id}/alive"), None).await;
        (r.status().as_u16(), r.json().await.unwrap())
    }

    /// The stream at `url`, as a sandboxed frame opens it: no login, an
    /// origin of `null`.
    async fn stream(&self, url: &str) -> Result<Socket, Error> {
        let mut ask = format!("{}{url}", self.server.ui.replace("http://", "ws://")).into_client_request().unwrap();
        ask.headers_mut().insert("origin", "null".parse().unwrap());
        ask.headers_mut().insert("sec-websocket-protocol", SESSION_PROTOCOL.parse().unwrap());
        let (socket, answer) = tokio_tungstenite::connect_async(ask).await?;
        assert_eq!(answer.headers()["sec-websocket-protocol"], SESSION_PROTOCOL);
        Ok(socket)
    }

    async fn rules(&self, says: u8) -> Arc<AtomicU8> {
        let says = Arc::new(AtomicU8::new(says));
        self.server.register(Rules { says: says.clone() }, None).await;
        says
    }
}

#[tokio::test]
async fn a_stream_comes_by_the_media_address_as_a_websocket() {
    let s = setup_at(Some("https://media.example.com")).await;
    let r = s.ask("ada@example.com", reqwest::Method::POST, "play/sessions", Some(TAPE)).await;
    let started: Value = r.json().await.unwrap();
    let url = started["url"].as_str().unwrap();
    let path = url.strip_prefix("wss://media.example.com").unwrap();
    assert!(path.starts_with("/api/v1/session-grants/"), "{url}");
    let mut socket = s.stream(path).await.unwrap();
    let said = FromPlayer::Refresh;
    assert_eq!(echoed(&mut socket, &said).await, said);
}

/// `said`, through the server to the plugin and back.
async fn echoed(socket: &mut Socket, said: &FromPlayer) -> FromPlayer {
    socket.send(serde_json::to_string(said).unwrap().into()).await.unwrap();
    let back = socket.next().await.unwrap().unwrap().into_data();
    serde_json::from_slice(&SessionFrame::parse(&back).unwrap().data).unwrap()
}

/// Whether the other end closed it, or cut it.
async fn closed(socket: &mut Socket) -> bool {
    let next = palantarr_sdk::testing::comes("its close", socket.next()).await;
    !matches!(next, Some(Ok(m)) if !m.is_close())
}

fn refused(opened: Result<Socket, Error>) -> u16 {
    match opened {
        Err(Error::Http(answer)) => answer.status().as_u16(),
        other => panic!("expected a refusal: {other:?}"),
    }
}

const ADA: &str = "ada@example.com";
const BO: &str = "bo@example.com";

#[tokio::test]
async fn a_session_is_streamed_kept_alive_and_ended() {
    let s = setup().await;
    let (id, url) = s.started().await;
    let mut socket = s.stream(&url).await.unwrap();
    for key in ["a", "ü"] {
        let key = FromPlayer::Key { code: "KeyA".into(), key: key.into(), down: true };
        assert_eq!(echoed(&mut socket, &key).await, key);
    }
    assert_eq!(s.alive(ADA, &id).await, (200, json!({"state": "running"})));

    let r = s.ask(ADA, reqwest::Method::POST, "play/sessions", Some(TAPE)).await;
    let full: Value = r.json().await.unwrap();
    assert_eq!(full, json!({"state": "full", "message": "The deck is in use"}));

    let end = format!("play/sessions/{id}");
    assert_eq!(s.ask(ADA, reqwest::Method::DELETE, &end, None).await.status(), 204);
    assert!(closed(&mut socket).await);
    assert_eq!(refused(s.stream(&url).await), 404, "its grant ends with it");
    assert_eq!(s.alive(ADA, &id).await, (200, json!({"state": "ended"})));
    assert_eq!(s.ask(ADA, reqwest::Method::DELETE, &end, None).await.status(), 204, "ended twice is ended");
    s.started().await;
}

#[tokio::test]
async fn a_new_stream_closes_the_one_before() {
    let s = setup().await;
    let (_, url) = s.started().await;
    let mut first = s.stream(&url).await.unwrap();
    assert_eq!(echoed(&mut first, &FromPlayer::Refresh).await, FromPlayer::Refresh);
    let mut second = s.stream(&url).await.unwrap();
    assert!(closed(&mut first).await);
    assert_eq!(echoed(&mut second, &FromPlayer::Release).await, FromPlayer::Release);
}

#[tokio::test]
async fn a_session_is_its_users_alone_and_needs_the_login() {
    let s = setup().await;
    let bare = palantarr_sdk::testing::client().post(format!("{}/api/v1/viewers/deck/play/sessions", s.server.ui));
    let bare = bare.header("content-type", "application/json").body(TAPE).send().await.unwrap();
    assert_eq!(bare.status(), 401);
    let (id, _) = s.started().await;
    assert_eq!(s.alive(BO, &id).await, (200, json!({"state": "ended"})), "said as of one that isn't there");
    s.ask(BO, reqwest::Method::DELETE, &format!("play/sessions/{id}"), None).await;
    assert_eq!(s.alive(ADA, &id).await, (200, json!({"state": "running"})), "Bo ended nothing");
}

#[tokio::test]
async fn only_a_session_viewer_opens_as_one_and_only_with_a_websocket() {
    let s = setup().await;
    let post = async |path: &str| s.ask(ADA, reqwest::Method::POST, path, Some(TAPE)).await.status().as_u16();
    assert_eq!(post("link/sessions").await, 400);
    assert_eq!(post("none/sessions").await, 404);
    let elsewhere = TAPE.replace("deck", "gone");
    assert_eq!(s.ask(ADA, reqwest::Method::POST, "play/sessions", Some(&elsewhere)).await.status(), 404);
    let (_, url) = s.started().await;
    assert_eq!(
        palantarr_sdk::testing::client().get(format!("{}{url}", s.server.ui)).send().await.unwrap().status(),
        426
    );
    assert_eq!(refused(s.stream("/api/v1/session-grants/made-up").await), 404);
}

#[tokio::test]
async fn one_not_kept_alive_ends_and_its_plugin_is_told() {
    let s = setup().await;
    let (id, url) = s.started().await;
    let mut socket = s.stream(&url).await.unwrap();
    s.state.clock().advance(Duration::from_secs(SESSION_ENDS_AFTER_SECS - 5));
    assert_eq!(s.alive(ADA, &id).await.1["state"], "running");
    s.state.clock().advance(Duration::from_secs(SESSION_ENDS_AFTER_SECS - 5));
    sessions::expire(&s.state).await;
    assert_eq!(echoed(&mut socket, &FromPlayer::Refresh).await, FromPlayer::Refresh, "kept alive, it runs on");
    s.state.clock().advance(Duration::from_secs(10));
    assert_eq!(refused(s.stream(&url).await), 404, "its time is up, tidied or not");
    s.server.register_url(&s.deck, None).await;
    sessions::expire(&s.state).await;
    assert!(closed(&mut socket).await);
    assert!(s.running.start(Duration::from_secs(1), ()).unwrap().is_some(), "the plugin ended it: its place is free");
}

#[tokio::test]
async fn a_policy_is_asked_as_it_starts_and_each_time_its_kept_alive() {
    let s = setup().await;
    let says = s.rules(0).await;
    let start = async || s.ask(ADA, reqwest::Method::POST, "play/sessions", Some(TAPE)).await.status().as_u16();
    assert_eq!(start().await, 403, "refused");
    says.store(2, Ordering::SeqCst);
    assert_eq!(start().await, 403, "a policy that can't answer refuses");

    says.store(1, Ordering::SeqCst);
    let (id, url) = s.started().await;
    let mut socket = s.stream(&url).await.unwrap();
    says.store(2, Ordering::SeqCst);
    assert_eq!(s.alive(ADA, &id).await.0, 502, "not kept alive, nor ended yet");
    assert_eq!(echoed(&mut socket, &FromPlayer::Refresh).await, FromPlayer::Refresh);
    says.store(0, Ordering::SeqCst);
    let (status, over) = s.alive(ADA, &id).await;
    assert_eq!((status, &over["state"]), (200, &json!("ended")));
    assert!(over["message"].is_string());
    assert!(closed(&mut socket).await);
    says.store(1, Ordering::SeqCst);
    s.started().await;
}

#[tokio::test]
async fn one_its_plugin_ended_is_over() {
    let s = setup().await;
    let (id, url) = s.started().await;
    let mut socket = s.stream(&url).await.unwrap();
    let theirs = s.last.lock().unwrap().clone();
    s.running.end(&theirs);
    assert_eq!(s.alive(ADA, &id).await, (200, json!({"state": "ended", "message": "The tape ran out"})));
    assert!(closed(&mut socket).await);
}

#[tokio::test]
async fn a_session_starts_where_its_user_got_to() {
    let s = setup().await;
    let open = async |place: Value| {
        let mut asked: Value = serde_json::from_str(TAPE).unwrap();
        asked["place"] = place;
        let asked = asked.to_string();
        s.ask("ada@example.com", reqwest::Method::POST, "play/sessions", Some(&asked)).await.status().as_u16()
    };
    assert_eq!(open(json!({"position": 1.5})).await, 422);
    assert_eq!(open(json!({"cursor": "side\nb"})).await, 422);
    assert_eq!(*s.place.lock().unwrap(), None, "nothing was started");
    assert_eq!(open(json!({"position": 0.5, "cursor": "side b"})).await, 200);
    let place = SessionPlace { position: Some(0.5), cursor: Some("side b".into()), finished: false };
    assert_eq!(*s.place.lock().unwrap(), Some(place));
}
