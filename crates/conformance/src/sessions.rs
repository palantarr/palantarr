//! Viewers that open as a session: one that isn't running has ended, and,
//! with [`Writes::Send`], one is started on an item of the plugin's own
//! library where another viewer left it, kept alive, streamed until its
//! first picture and past messages it doesn't know, and ended.

use std::time::Duration;

use futures::{SinkExt as _, StreamExt as _};
use palantarr_sdk::{
    FrameKind, FromPlayer, Item, KEY_HEADER, Manifest, SESSION_ENDS_AFTER_SECS, SESSION_PROTOCOL, SessionFrame,
    SessionPlace, SessionSize, SessionStart, SessionState, ToPlayer, Viewer, ViewerOpen, choice_problems, service,
};
use reqwest::{Method, StatusCode};
use serde_json::json;
use tokio_tungstenite::tungstenite::{self, Message, client::IntoClientRequest as _};

use super::{Findings, Plugin, UNKNOWN, Writes};

/// How long a stream has to say something, then to show a picture.
const WITHIN: Duration = Duration::from_secs(15);

const SIZE: SessionSize = SessionSize { width: 1280, height: 720 };

pub(super) async fn check(plugin: &Plugin<'_>, manifest: &Manifest, writes: Writes, findings: &mut Findings) {
    let opened: Vec<&Viewer> = manifest.viewers.iter().filter(|v| v.open == ViewerOpen::Session).collect();
    if opened.is_empty() {
        return;
    }
    findings.note("a session not running", ended(plugin, UNKNOWN).await);
    if writes == Writes::Skip {
        return;
    }
    for viewer in opened {
        findings.note(&format!("session {}", viewer.id), session(plugin, manifest, viewer).await);
    }
}

/// Whether session `id` has ended, as both ways to ask say.
async fn ended(plugin: &Plugin<'_>, id: &str) -> Result<(), String> {
    match state(plugin, id).await? {
        SessionState::Ended { .. } => {}
        other => return Err(format!("alive answered {other:?} of one that isn't")),
    }
    match plugin.call(Method::DELETE, &format!("/v1/sessions/{id}"), None).await? {
        (StatusCode::NO_CONTENT, _) => Ok(()),
        (status, _) => Err(format!("ending it answered {status}, not 204")),
    }
}

async fn state(plugin: &Plugin<'_>, id: &str) -> Result<SessionState, String> {
    let answer = plugin.answer::<SessionState>(Method::POST, &format!("/v1/sessions/{id}/alive"), None).await?;
    answer.ok_or_else(|| "alive answered an error".to_owned())
}

/// A place another viewer of the item kept: its cursor is none of the plugin's.
fn elsewhere() -> SessionPlace {
    SessionPlace { position: Some(0.5), cursor: Some("another viewer's".into()), finished: false }
}

/// Starts one, asks after it and streams it; ended whatever came of it.
async fn session(plugin: &Plugin<'_>, manifest: &Manifest, viewer: &Viewer) -> Result<(), String> {
    let item = item(plugin, manifest, viewer).await?;
    let (media_type, item_id) = item.as_ref().map_or((UNKNOWN, UNKNOWN), |i| (&i.media_type, &i.id));
    let mut asked = json!({ "viewer": viewer.id, "size": SIZE, "ends_after_secs": SESSION_ENDS_AFTER_SECS,
                        "item": { "plugin": manifest.id, "media_type": media_type, "item_id": item_id } });
    let without = asked.clone();
    asked["place"] = json!(elsewhere());
    let start = async |asked| plugin.answer::<SessionStart>(Method::POST, "/v1/sessions", Some(asked)).await;
    let mut starts = start(asked).await?;
    let mut misread = false;
    if starts.is_none() {
        starts = start(without).await?;
        misread = matches!(starts, Some(SessionStart::Started { .. }));
    }
    let id = match starts {
        // It has none to open, or says why it can't.
        None | Some(SessionStart::Full { .. }) => return Ok(()),
        Some(SessionStart::Unknown) => return Err("answered a start this doesn't know".into()),
        Some(SessionStart::Started { id, .. }) => id,
    };
    let ran = match state(plugin, &id).await {
        Ok(SessionState::Running) => stream(plugin, &id).await,
        Ok(other) => Err(format!("just started, alive answered {other:?}")),
        Err(e) => Err(e),
    };
    let deleted = plugin.call(Method::DELETE, &format!("/v1/sessions/{id}"), None).await;
    ran?;
    deleted?;
    if misread {
        return Err("it doesn't start from a place another viewer kept: one it can't read is left out".into());
    }
    ended(plugin, &id).await
}

/// One of its own items `viewer` opens, if it lists any.
async fn item(plugin: &Plugin<'_>, manifest: &Manifest, viewer: &Viewer) -> Result<Option<Item>, String> {
    if !manifest.offers(service::LIBRARY) {
        return Ok(None);
    }
    let items = plugin.answer::<Vec<Item>>(Method::POST, "/v1/capabilities/library", Some(json!({}))).await?;
    let opens = |i: &Item| i.asset_types.iter().any(|t| viewer.accepts.contains(t));
    Ok(items.unwrap_or_default().into_iter().find(opens))
}

/// Whether its stream says something in time, all of it the contract's, and
/// its first picture stands alone after what it is was said.
async fn stream(plugin: &Plugin<'_>, id: &str) -> Result<(), String> {
    let address = format!("{}/v1/sessions/{id}/stream", plugin.url.replacen("http", "ws", 1));
    let mut ask = address.into_client_request().map_err(|e| e.to_string())?;
    let headers = ask.headers_mut();
    headers.insert("sec-websocket-protocol", SESSION_PROTOCOL.parse().map_err(|_| "not a protocol")?);
    if let Some(key) = plugin.key {
        headers.insert(KEY_HEADER, key.parse().map_err(|_| "not a key")?);
    }
    let (mut socket, answer) =
        tokio_tungstenite::connect_async(ask).await.map_err(|e| format!("its stream doesn't open: {e}"))?;
    if answer.headers().get("sec-websocket-protocol").is_none_or(|p| p != SESSION_PROTOCOL) {
        return Err(format!("its stream doesn't answer the subprotocol {SESSION_PROTOCOL}"));
    }
    let hello = FromPlayer::Hello {
        pictures: ["h264", "vp9", "av1", "h265", "vp8", "webp", "jpeg", "png"].map(str::to_owned).into(),
        sounds: ["opus", "pcm"].map(str::to_owned).into(),
        size: SIZE,
    };
    let hello = serde_json::to_string(&hello).map_err(|e| e.to_string())?;
    socket.send(Message::text(hello)).await.map_err(|e| format!("its stream closed: {e}"))?;
    let mut said = Said::default();
    match tokio::time::timeout(WITHIN, until_enough(&mut socket, &mut said)).await {
        Ok(watched) => watched?,
        // Starting still, and it says so.
        Err(_) if said.any => return Ok(()),
        Err(_) => return Err(format!("its stream said nothing in {WITHIN:?}")),
    }
    if said.ended {
        return Ok(());
    }
    // What a newer player says, and a choice it never offered, change nothing.
    let choose = FromPlayer::Choose { id: UNKNOWN.into() };
    for message in [json!({ "type": UNKNOWN, "of": 1 }), json!(choose), json!(FromPlayer::Refresh)] {
        socket.send(Message::text(message.to_string())).await.map_err(|e| format!("its stream closed: {e}"))?;
    }
    match tokio::time::timeout(WITHIN, until_enough(&mut socket, &mut said)).await {
        Ok(watched) => watched.map_err(|e| format!("after a message it doesn't know, {e}")),
        Err(_) => Err("asked for a picture that stands alone after a message it doesn't know, it sent none".into()),
    }
}

/// Reads `socket` until there's a picture that stands alone, or the end.
async fn until_enough(
    socket: &mut (impl futures::Stream<Item = Result<Message, tungstenite::Error>> + Unpin),
    said: &mut Said,
) -> Result<(), String> {
    while let Some(message) = socket.next().await {
        if said.take(&message.map_err(|e| format!("its stream broke: {e}"))?)? {
            return Ok(());
        }
    }
    Err("its stream closed without saying the session ended".to_owned())
}

/// What a stream has said so far.
#[derive(Default)]
struct Said {
    any: bool,
    picture: bool,
    sound: bool,
    /// A picture came: one after it may need it.
    shown: bool,
    ended: bool,
}

impl Said {
    /// Takes `message`: whether that's enough, a picture that stands alone
    /// or the end.
    fn take(&mut self, message: &Message) -> Result<bool, String> {
        match message {
            Message::Text(text) => {
                self.any = true;
                match serde_json::from_str(text).map_err(|e| format!("{text} isn't the contract's: {e}"))? {
                    ToPlayer::Picture { .. } => self.picture = true,
                    ToPlayer::Sound { .. } => self.sound = true,
                    ToPlayer::Ended { .. } => {
                        self.ended = true;
                        return Ok(true);
                    }
                    ToPlayer::Place { place } => {
                        if let Some(why) = place.problems() {
                            return Err(format!("a place that can't be kept: {why}"));
                        }
                    }
                    ToPlayer::Choices { groups } => {
                        if let Some(why) = choice_problems(&groups) {
                            return Err(why);
                        }
                    }
                    ToPlayer::Copied { .. } => return Err("copied text no one asked for".into()),
                    ToPlayer::Unknown => return Err(format!("{text} is of a type this doesn't know")),
                    ToPlayer::Progress { .. } | ToPlayer::Takes { .. } => {}
                }
                Ok(false)
            }
            Message::Binary(bytes) => {
                let frame = SessionFrame::parse(bytes).ok_or("a binary message without the contract's header")?;
                match frame.kind {
                    FrameKind::Picture if !self.picture => Err("a picture before what it is was said".into()),
                    FrameKind::Picture if !frame.alone && !self.shown => {
                        Err("its first picture doesn't stand alone".into())
                    }
                    FrameKind::Picture => {
                        self.shown = true;
                        Ok(frame.alone)
                    }
                    FrameKind::Sound if !self.sound => Err("sound before what it is was said".into()),
                    FrameKind::Sound => Ok(false),
                }
            }
            _ => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(message: &ToPlayer) -> Message {
        Message::text(serde_json::to_string(message).unwrap())
    }

    #[test]
    fn a_stream_says_what_its_pictures_are_first() {
        let picture = |alone| Message::binary(SessionFrame::picture(0, alone, vec![1]).to_bytes());
        let is_png = text(&ToPlayer::Picture { codec: "png".into(), size: SIZE });
        assert!(Said::default().take(&picture(true)).is_err());
        let mut said = Said::default();
        assert_eq!(said.take(&is_png), Ok(false));
        assert!(said.take(&picture(false)).is_err());
        assert_eq!(said.take(&picture(true)), Ok(true));
        assert!(said.take(&Message::binary(vec![1, 2])).is_err());
        assert!(said.take(&Message::text(r#"{"type":"smell"}"#)).is_err());
        assert!(said.take(&Message::binary(SessionFrame::sound(0, vec![]).to_bytes())).is_err());
        assert_eq!(said.take(&text(&ToPlayer::Ended { message: None, failed: true, retry: true })), Ok(true));
    }

    #[test]
    fn what_it_says_beside_its_pictures_is_held_to_the_contract() {
        let take = |m: &ToPlayer| Said::default().take(&text(m));
        let place =
            |position| ToPlayer::Place { place: SessionPlace { position: Some(position), ..Default::default() } };
        assert_eq!(take(&place(0.5)), Ok(false));
        assert!(take(&place(2.0)).is_err());
        assert_eq!(take(&ToPlayer::Choices { groups: vec![] }), Ok(false));
        assert!(take(&ToPlayer::Choices { groups: vec![Default::default()] }).is_err());
        assert_eq!(take(&ToPlayer::Takes { text: true, paste: true, copy: true }), Ok(false));
        assert!(take(&ToPlayer::Copied { text: "a".into() }).is_err());
    }
}
