//! Sessions as a native plugin runs them: their endpoints, a stream as two
//! channels ([`SessionStream`]), and the ones running ([`KeptSessions`]).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json,
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
};
use futures::{
    SinkExt as _, StreamExt as _,
    stream::{SplitSink, SplitStream},
};
use tokio::{sync::mpsc, time::Instant};

use super::spawn;
use crate::{
    FromPlayer, SESSION_PING_EVERY_SECS, SESSION_PROTOCOL, SESSION_TEXT_MAX_BYTES, SessionFrame, SessionRequest,
    SessionStart, SessionState, ToPlayer,
    plugin::{Plugin, PluginError},
    sync::Locked as _,
};

/// The largest message a player sends: its text, however JSON writes it.
const FROM_PLAYER_MAX: usize = 6 * SESSION_TEXT_MAX_BYTES + 1024;

/// How many messages wait to be sent before the plugin does.
const TO_PLAYER_WAITING: usize = 4;

/// How many messages from the player wait for the plugin.
const FROM_PLAYER_WAITING: usize = 1024;

/// What a plugin sends down a stream.
#[derive(Clone, Debug)]
pub enum SessionOut {
    Say(ToPlayer),
    Frame(SessionFrame),
}

/// A session's stream, as [`Plugin::session_stream`] answers it: the
/// runtime carries it over the WebSocket, and pings when it's silent. The
/// stream closes when `to_player` does; closed by the player, `from_player`
/// ends and `to_player` refuses.
pub struct SessionStream {
    pub from_player: mpsc::Sender<FromPlayer>,
    pub to_player: mpsc::Receiver<SessionOut>,
}

/// The plugin's end of a [`SessionStream`].
pub struct SessionPlayer {
    pub from_player: mpsc::Receiver<FromPlayer>,
    pub to_player: mpsc::Sender<SessionOut>,
}

impl SessionStream {
    /// A stream and the plugin's end of it.
    pub fn new() -> (SessionStream, SessionPlayer) {
        let (heard, from_player) = mpsc::channel(FROM_PLAYER_WAITING);
        let (to_player, sent) = mpsc::channel(TO_PLAYER_WAITING);
        (SessionStream { from_player: heard, to_player: sent }, SessionPlayer { from_player, to_player })
    }
}

impl SessionPlayer {
    /// Sends `message`; `false` once the stream has closed.
    pub async fn say(&self, message: ToPlayer) -> bool {
        self.to_player.send(SessionOut::Say(message)).await.is_ok()
    }

    /// Sends `frame`; `false` once the stream has closed.
    pub async fn frame(&self, frame: SessionFrame) -> bool {
        self.to_player.send(SessionOut::Frame(frame)).await.is_ok()
    }
}

/// The sessions a plugin runs, at most so many at once. One not kept alive
/// for as long as its start said is dropped, `T` with it: what `T` holds
/// (a process, a folder) it lets go of in its `Drop`. A stream may hold it
/// too: the server closes a session's streams as it ends.
pub struct KeptSessions<T> {
    most: usize,
    running: Arc<Mutex<HashMap<String, Kept<T>>>>,
}

struct Kept<T> {
    session: Arc<T>,
    lasts: Duration,
    until: Instant,
}

impl<T: Send + Sync + 'static> KeptSessions<T> {
    pub fn new(most: usize) -> Self {
        KeptSessions { most, running: Arc::default() }
    }

    /// Runs `session` until it's ended or not kept alive for `lasts`: its
    /// id, or `None` when as many run as may.
    pub fn start(&self, lasts: Duration, session: T) -> Result<Option<String>, PluginError> {
        self.start_among(self.most, lasts, session)
    }

    /// [`Self::start`], with `most` at once now: a setting's, which may
    /// change while they run.
    pub fn start_among(&self, most: usize, lasts: Duration, session: T) -> Result<Option<String>, PluginError> {
        let id = id()?;
        let mut running = self.running.locked();
        if running.len() >= most.min(self.most) {
            return Ok(None);
        }
        let until = Instant::now() + lasts;
        running.insert(id.clone(), Kept { session: Arc::new(session), lasts, until });
        spawn(ending(Arc::downgrade(&self.running), id.clone(), until));
        Ok(Some(id))
    }

    pub fn get(&self, id: &str) -> Option<Arc<T>> {
        self.running.locked().get(id).map(|k| k.session.clone())
    }

    /// What runs as `id`, and a new stream to show it on: the server's end
    /// to answer with, and the plugin's.
    pub fn stream(&self, id: &str) -> Result<(Arc<T>, SessionStream, SessionPlayer), PluginError> {
        let session = self.get(id).ok_or_else(|| PluginError::BadRequest("no such session".into()))?;
        let (stream, player) = SessionStream::new();
        Ok((session, stream, player))
    }

    /// Keeps `id` for as long again; `false`: it isn't running.
    pub fn alive(&self, id: &str) -> bool {
        let mut running = self.running.locked();
        let Some(kept) = running.get_mut(id) else { return false };
        kept.until = Instant::now() + kept.lasts;
        true
    }

    /// Ends `id`: what it was, if it was running.
    pub fn end(&self, id: &str) -> Option<Arc<T>> {
        self.running.locked().remove(id).map(|k| k.session)
    }
}

/// Drops `id` once `until`, or later as it's kept alive, has passed.
async fn ending<T>(running: std::sync::Weak<Mutex<HashMap<String, Kept<T>>>>, id: String, mut until: Instant) {
    loop {
        tokio::time::sleep_until(until).await;
        let Some(running) = running.upgrade() else { return };
        let mut running = running.locked();
        match running.get(&id) {
            Some(kept) if kept.until > Instant::now() => until = kept.until,
            Some(_) => {
                tracing::info!(session = %&id[..8], "session not kept alive: ended");
                running.remove(&id);
                return;
            }
            None => return,
        }
    }
}

/// 32 random bytes, as hex.
pub(super) fn id() -> Result<String, PluginError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| PluginError::Upstream(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub(super) async fn start<P: Plugin>(
    State(p): State<Arc<P>>,
    Json(asked): Json<SessionRequest>,
) -> Result<Json<SessionStart>, PluginError> {
    p.start_session(asked).await.map(Json)
}

pub(super) async fn alive<P: Plugin>(
    State(p): State<Arc<P>>,
    Path(id): Path<String>,
) -> Result<Json<SessionState>, PluginError> {
    p.session_alive(&id).await.map(Json)
}

pub(super) async fn end<P: Plugin>(State(p): State<Arc<P>>, Path(id): Path<String>) -> Result<StatusCode, PluginError> {
    p.end_session(&id).await.map(|()| StatusCode::NO_CONTENT)
}

pub(super) async fn stream<P: Plugin>(
    State(p): State<Arc<P>>,
    Path(id): Path<String>,
    ws: WebSocketUpgrade,
) -> Response {
    match p.session_stream(&id).await {
        Ok(stream) => ws
            .protocols([SESSION_PROTOCOL])
            .max_message_size(FROM_PLAYER_MAX)
            .on_upgrade(move |socket| carry(socket, stream)),
        Err(e) => e.into_response(),
    }
}

/// Carries `stream` over `socket` until either closes. The two ways don't
/// wait on each other: a slow connection holds pictures up, not input.
async fn carry(socket: WebSocket, stream: SessionStream) {
    let (to_socket, from_socket) = socket.split();
    tokio::select! {
        () = send(to_socket, stream.to_player) => {}
        () = hear(from_socket, stream.from_player) => {}
    }
}

/// Sends what the plugin says, and a ping when it says nothing for a while.
async fn send(mut socket: SplitSink<WebSocket, Message>, mut said: mpsc::Receiver<SessionOut>) {
    let silence = Duration::from_secs(SESSION_PING_EVERY_SECS);
    loop {
        let next = match tokio::time::timeout(silence, said.recv()).await {
            Ok(Some(out)) => message(out),
            Ok(None) => Message::Close(None),
            Err(_) => Message::Ping(Default::default()),
        };
        let last = matches!(next, Message::Close(_));
        if socket.send(next).await.is_err() || last {
            return;
        }
    }
}

/// Hands on what the player says. A plugin too far behind to take it loses
/// the stream: a key let go and never heard would be held for good.
async fn hear(mut socket: SplitStream<WebSocket>, heard: mpsc::Sender<FromPlayer>) {
    while let Some(Ok(message)) = socket.next().await {
        match message {
            Message::Text(text) => match serde_json::from_str(&text) {
                Ok(FromPlayer::Text { text } | FromPlayer::Paste { text }) if text.len() > SESSION_TEXT_MAX_BYTES => {
                    tracing::warn!(bytes = text.len(), "text a player sent is longer than a session takes: left out");
                }
                Ok(message) => {
                    if let Err(e) = heard.try_send(message) {
                        tracing::warn!(error = %e, "the session doesn't take its input: stream closed");
                        return;
                    }
                }
                Err(e) => tracing::warn!(error = %e, "a player's message can't be read"),
            },
            Message::Close(_) => return,
            _ => {}
        }
    }
}

fn message(out: SessionOut) -> Message {
    match out {
        SessionOut::Frame(frame) => Message::Binary(frame.to_bytes().into()),
        SessionOut::Say(said) => Message::Text(serde_json::to_string(&said).expect("a message is plain values").into()),
    }
}

#[cfg(test)]
mod tests {
    use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest as _};

    use super::*;
    use crate::{Manifest, SessionInputs, SessionSize, runtime::InstancePlugin};

    /// Runs one session, saying back each key it hears.
    struct Echo(KeptSessions<()>);

    #[async_trait::async_trait]
    impl Plugin for Echo {
        fn manifest(&self) -> Manifest {
            Manifest { id: "echo".into(), name: "Echo".into(), version: "0".into(), ..Default::default() }
        }

        async fn start_session(&self, asked: SessionRequest) -> Result<SessionStart, PluginError> {
            let lasts = Duration::from_secs(asked.ends_after_secs);
            Ok(match self.0.start(lasts, ())? {
                Some(id) => SessionStart::Started { id, inputs: SessionInputs { keys: true, ..Default::default() } },
                None => SessionStart::Full { message: "One at a time".into() },
            })
        }

        async fn session_alive(&self, id: &str) -> Result<SessionState, PluginError> {
            Ok(if self.0.alive(id) { SessionState::Running } else { SessionState::Ended { message: None } })
        }

        async fn end_session(&self, id: &str) -> Result<(), PluginError> {
            self.0.end(id);
            Ok(())
        }

        async fn session_stream(&self, id: &str) -> Result<SessionStream, PluginError> {
            self.0.get(id).ok_or_else(|| PluginError::BadRequest(format!("no session {id}")))?;
            let (stream, mut player) = SessionStream::new();
            spawn(async move {
                while let Some(heard) = player.from_player.recv().await {
                    let FromPlayer::Key { key, .. } = heard else { continue };
                    if key == "Escape" {
                        player.say(ToPlayer::Ended { message: None, failed: false, retry: true }).await;
                        return;
                    }
                    player.frame(SessionFrame::picture(7, true, key)).await;
                }
            });
            Ok(stream)
        }
    }

    /// The plugin served, wrapped as `serve` wraps one: its host and port.
    async fn served() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap().to_string();
        let plugin = InstancePlugin::new(Echo(KeptSessions::new(1)), None, None);
        let router = super::super::router(Arc::new(plugin));
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        at
    }

    fn asked() -> serde_json::Value {
        serde_json::json!({
            "viewer": "v", "ends_after_secs": 60, "size": SessionSize { width: 1, height: 1 },
            "item": {"plugin": "shelf", "media_type": "tape", "item_id": "t"},
        })
    }

    #[tokio::test]
    async fn a_session_starts_streams_and_ends() {
        let at = served().await;
        let http = reqwest::Client::new();
        let sessions = format!("http://{at}/v1/sessions");
        let start = async || {
            let r = http.post(&sessions).json(&asked()).send().await.unwrap();
            r.json::<SessionStart>().await.unwrap()
        };
        let SessionStart::Started { id, inputs } = start().await else { panic!("not started") };
        assert!(inputs.keys && !inputs.pointer && id.len() == 64);
        assert_eq!(start().await, SessionStart::Full { message: "One at a time".into() });

        let mut ask = format!("ws://{at}/v1/sessions/{id}/stream").into_client_request().unwrap();
        ask.headers_mut().insert("sec-websocket-protocol", SESSION_PROTOCOL.parse().unwrap());
        let (mut ws, answer) = tokio_tungstenite::connect_async(ask).await.unwrap();
        assert_eq!(answer.headers()["sec-websocket-protocol"], SESSION_PROTOCOL);
        let long = FromPlayer::Paste { text: "x".repeat(SESSION_TEXT_MAX_BYTES + 1) };
        ws.send(serde_json::to_string(&long).unwrap().into()).await.unwrap();
        for key in ["a", "Escape"] {
            let key = FromPlayer::Key { code: String::new(), key: key.into(), down: true };
            ws.send(serde_json::to_string(&key).unwrap().into()).await.unwrap();
        }
        let bytes = ws.next().await.unwrap().unwrap().into_data();
        assert_eq!(SessionFrame::parse(&bytes), Some(SessionFrame::picture(7, true, b"a".as_slice())));
        let said = ws.next().await.unwrap().unwrap().into_text().unwrap();
        assert_eq!(
            serde_json::from_str::<ToPlayer>(&said).unwrap(),
            ToPlayer::Ended { message: None, failed: false, retry: true }
        );
        assert!(matches!(ws.next().await, Some(Ok(tungstenite::Message::Close(_)))), "closed as the plugin lets go");

        let alive = async || {
            let r = http.post(format!("{sessions}/{id}/alive")).send().await.unwrap();
            r.json::<SessionState>().await.unwrap()
        };
        assert_eq!(alive().await, SessionState::Running);
        assert_eq!(http.delete(format!("{sessions}/{id}")).send().await.unwrap().status(), 204);
        assert_eq!(alive().await, SessionState::Ended { message: None });
        assert!(matches!(start().await, SessionStart::Started { .. }), "its place is free");
    }

    #[tokio::test]
    async fn fewer_may_run_at_once_from_now_on() {
        let kept = KeptSessions::new(3);
        let start = |most| kept.start_among(most, Duration::from_secs(90), ()).unwrap();
        assert!(start(2).is_some() && start(2).is_some());
        assert!(start(1).is_none() && start(2).is_none());
        assert!(start(9).is_some() && start(9).is_none(), "never more than it holds");
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_not_kept_alive_is_dropped_and_what_it_holds_with_it() {
        let kept = KeptSessions::new(1);
        let held = Arc::new(());
        let id = kept.start(Duration::from_secs(90), held.clone()).unwrap().unwrap();
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_secs(60)).await;
            assert!(kept.alive(&id));
        }
        tokio::time::sleep(Duration::from_secs(89)).await;
        assert_eq!(Arc::strong_count(&held), 2);
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(Arc::strong_count(&held), 1);
        assert!(!kept.alive(&id));
    }
}
