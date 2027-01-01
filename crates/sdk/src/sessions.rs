//! Viewers that open as a session ([`crate::ViewerOpen::Session`]): a program the
//! plugin runs, its picture and sound sent to the app's own player, and the
//! keys, pointer and gamepads sent back.
//!
//! | Plugin endpoint | Takes | Returns |
//! |---|---|---|
//! | `POST /v1/sessions` | [`SessionRequest`] | [`SessionStart`] |
//! | `POST /v1/sessions/{id}/alive` | | [`SessionState`] |
//! | `DELETE /v1/sessions/{id}` | | 204 |
//! | `GET /v1/sessions/{id}/stream` | a WebSocket, [`SESSION_PROTOCOL`] | the stream |
//!
//! Starting answers at once: what takes a while is said on the stream
//! ([`ToPlayer::Progress`]). The server asks `alive` while the user has it
//! open; a session not kept alive for [`SessionRequest::ends_after_secs`]
//! is the plugin's to end. A stream may close and be opened again (a lost
//! connection): the newest is the one that counts.
//!
//! The stream's text messages are [`FromPlayer`] and [`ToPlayer`] as JSON.
//! Its binary messages are pictures and sound, from the plugin only: a
//! header of [`FRAME_HEADER_BYTES`] ([`SessionFrame`]), then the encoded
//! bytes. The server passes the stream on unread.
//!
//! Beyond a picture, all of it optional: where the user got to
//! ([`SessionPlace`]), a menu of choices ([`ChoiceGroup`]), and text and
//! the clipboard ([`ToPlayer::Takes`]). Each end ignores what it doesn't
//! know.

use serde::{Deserialize, Serialize};

use crate::{FromPlugin, ItemRef};

/// The stream's WebSocket subprotocol, which names its version.
pub const SESSION_PROTOCOL: &str = "palantarr.session.v1";

/// How often a session is kept alive while it's open.
pub const SESSION_ALIVE_EVERY_SECS: u64 = 20;

/// How long a session lasts without being kept alive: a browser runs a
/// hidden tab's timers once a minute, so more than that.
pub const SESSION_ENDS_AFTER_SECS: u64 = 90;

/// How long a stream may be silent: a plugin with nothing to send sends a
/// WebSocket ping, so that no proxy between takes it for dead.
pub const SESSION_PING_EVERY_SECS: u64 = 20;

/// The length of a binary message's header.
pub const FRAME_HEADER_BYTES: usize = 12;

/// The most text one message carries, either way, in bytes of UTF-8.
pub const SESSION_TEXT_MAX_BYTES: usize = 64 * 1024;

/// `POST /v1/sessions`: a user opens `item` in `viewer`. The call is for
/// that user, with the grant to act for them; each `alive` brings a new one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SessionRequest {
    /// The viewer, one of the plugin's.
    pub viewer: String,
    /// The item, and the plugin it's from, which may be another.
    pub item: FromPlugin<ItemRef>,
    /// The screen's size, in its own pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<SessionSize>,
    /// How long it lasts without being kept alive.
    pub ends_after_secs: u64,
    /// Where the user last got to in the item: none if nowhere, or if it
    /// couldn't be read (nothing is kept over it then).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<SessionPlace>,
}

/// Where a user got to in an item, kept as a component viewer's place is
/// ([`crate::ProgressUpdate`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SessionPlace {
    /// How far through, 0 to 1, when it's known: what the app shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
    /// The place in the viewer's own words, up to 1024 bytes. Another
    /// viewer of the item may have kept the last one: one that can't be
    /// read leaves `position`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// They got to the end.
    #[serde(default)]
    pub finished: bool,
}

impl SessionPlace {
    /// What's wrong with it, if anything.
    pub fn problems(&self) -> Option<&'static str> {
        crate::payloads::place_problems(self.position, self.cursor.as_deref())
    }
}

/// Choices that belong together, under `label` in the player's menu: which
/// one of `options` is in force, and what can be done at once (`actions`).
/// What they're for is in their labels alone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ChoiceGroup {
    pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Choice>,
    /// The option in force, by its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Choice>,
}

/// One thing to choose ([`FromPlayer::Choose`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Choice {
    /// The plugin's own, the only one of its id in all the groups.
    pub id: String,
    pub label: String,
}

impl Choice {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Choice { id: id.into(), label: label.into() }
    }
}

/// What's wrong with `groups`, if anything: something with no label or id,
/// an id used twice, or a `current` that's none of its group's options.
pub fn choice_problems(groups: &[ChoiceGroup]) -> Option<String> {
    let mut ids = std::collections::BTreeSet::new();
    for group in groups {
        if group.label.trim().is_empty() {
            return Some("a group of choices has no label".into());
        }
        for choice in group.options.iter().chain(&group.actions) {
            if choice.id.is_empty() || choice.label.trim().is_empty() {
                return Some(format!("a choice in {} has no id or no label", group.label));
            }
            if !ids.insert(&choice.id) {
                return Some(format!("two choices have the id {}", choice.id));
            }
        }
        if let Some(current) = group.current.as_ref().filter(|c| !group.options.iter().any(|o| o.id == **c)) {
            return Some(format!("{}'s current, {current}, is none of its options", group.label));
        }
    }
    None
}

/// A picture's or screen's size, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SessionSize {
    pub width: u32,
    pub height: u32,
}

/// The input a session takes: the rest the player doesn't send.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SessionInputs {
    #[serde(default)]
    pub keys: bool,
    #[serde(default)]
    pub pointer: bool,
    /// How many gamepads.
    #[serde(default)]
    pub pads: u8,
}

/// What `POST /v1/sessions` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SessionStart {
    /// It's starting, as `id`: the plugin's own, which no one could guess.
    Started {
        id: String,
        #[serde(default)]
        inputs: SessionInputs,
    },
    /// It runs as many as it can: `message` says so to the user.
    Full { message: String },
    /// From a newer SDK: not started.
    #[serde(other)]
    Unknown,
}

/// What `POST /v1/sessions/{id}/alive` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SessionState {
    Running,
    /// It's over: `message` says why, when it's worth saying.
    Ended {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    /// From a newer SDK: running.
    #[serde(other)]
    Unknown,
}

/// A text message from the player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromPlayer {
    /// The first: what it can show, best first. A picture is `h264`,
    /// `h265`, `vp8`, `vp9`, `av1`, `webp`, `jpeg` or `png`; sound is
    /// `opus` or `pcm`. A browser has the video codecs and `opus` only on
    /// a secure (https or localhost) page.
    Hello { pictures: Vec<String>, sounds: Vec<String>, size: SessionSize },
    /// The screen's size now.
    Size { size: SessionSize },
    /// The newest picture shown, by its frame's time: what isn't shown yet
    /// is on its way, so a plugin with several unshown holds the next back.
    Shown { time: u64 },
    /// Send a picture that stands alone: the player lost its place.
    Refresh,
    /// A key pressed or let go: `code` is the key by its place
    /// (`KeyboardEvent.code`, `KeyW`), `key` what it types in the user's
    /// layout (`KeyboardEvent.key`, `z`). Repeats aren't sent.
    Key { code: String, key: String, down: bool },
    /// The pointer, as a part of the picture (0 to 1 across and down), and
    /// the buttons held (`PointerEvent.buttons`: 1 left, 2 right, 4 middle).
    Pointer { x: f64, y: f64, buttons: u32 },
    /// The wheel turned, in pixels.
    Wheel { x: f64, y: f64 },
    /// A gamepad's state, sent as it changes, in the browser's standard
    /// layout: each button 0 to 1, each axis -1 to 1.
    Pad { index: u8, buttons: Vec<f64>, axes: Vec<f64> },
    /// The gamepad is unplugged.
    PadGone { index: u8 },
    /// Everything held is let go: the player lost the focus.
    Release,
    /// One of the choices offered ([`ToPlayer::Choices`]) was chosen, by
    /// its id. One no longer offered is ignored.
    Choose { id: String },
    /// Text the user typed that no key says (an input method's, a touch
    /// keyboard's), only while the session takes it ([`ToPlayer::Takes`]).
    /// At most [`SESSION_TEXT_MAX_BYTES`].
    Text { text: String },
    /// Text the user pasted, by their own action, only while the session
    /// takes it. At most [`SESSION_TEXT_MAX_BYTES`].
    Paste { text: String },
    /// The user asks for a copy of what's selected:
    /// [`ToPlayer::Copied`] answers it.
    Copy,
    /// From a newer player: ignored.
    #[serde(other)]
    Unknown,
}

/// A text message to the player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToPlayer {
    /// What it's doing before there's a picture, `done` of `total` if it
    /// can be counted (bytes).
    Progress {
        step: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        done: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<u64>,
    },
    /// What the pictures after this are: `codec` is `png`, `jpeg`, `webp`,
    /// or a video codec in full (`vp09.00.31.08`, `avc1.42E01F` as Annex B).
    /// The first after it stands alone.
    Picture { codec: String, size: SessionSize },
    /// What the sound after this is: `opus`, or `pcm` (16-bit little-endian
    /// samples, the channels interleaved).
    Sound { codec: String, rate: u32, channels: u8 },
    /// Where the user got to, as it changes: a few times a second at most.
    /// The player keeps it for them, the newest every so often and the last
    /// as the session ends.
    Place { place: SessionPlace },
    /// What the user may choose, drawn as a menu: all of it, sent again
    /// whenever it changes; none takes the menu away. A chosen option isn't
    /// marked until it's sent as `current`.
    Choices { groups: Vec<ChoiceGroup> },
    /// What the session takes of text and the clipboard from now on: none
    /// of it until this says so. It may be sent again as it changes (a
    /// field to type in has the focus).
    Takes {
        /// Typed text ([`FromPlayer::Text`]).
        #[serde(default)]
        text: bool,
        /// Pasted text ([`FromPlayer::Paste`]).
        #[serde(default)]
        paste: bool,
        /// It answers [`FromPlayer::Copy`].
        #[serde(default)]
        copy: bool,
    },
    /// The answer to [`FromPlayer::Copy`], empty for nothing selected.
    /// Unasked, the player ignores it.
    /// At most [`SESSION_TEXT_MAX_BYTES`].
    Copied { text: String },
    /// It's over; `failed`, not as it should be. The stream closes after.
    Ended {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
        #[serde(default)]
        failed: bool,
        /// Whether opening it again could go better.
        #[serde(default = "crate::yes", skip_serializing_if = "is_true")]
        retry: bool,
    },
    /// From a newer SDK: ignored.
    #[serde(other)]
    Unknown,
}

/// Whether a boolean is true: serde's `skip_serializing_if` for one that
/// defaults to it.
fn is_true(v: &bool) -> bool {
    *v
}

/// What a binary message holds: its header's first byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameKind {
    Picture = 1,
    Sound = 2,
}

/// A binary message: one encoded picture or piece of sound.
///
/// | Bytes | |
/// |---|---|
/// | 0 | 1 a picture, 2 sound |
/// | 1 | bit 0: it stands alone (needs no picture before it) |
/// | 2–3 | zero |
/// | 4–11 | when it's shown, in microseconds since the session's start, big-endian |
/// | 12– | the encoded bytes |
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionFrame {
    pub kind: FrameKind,
    pub alone: bool,
    pub time: u64,
    pub data: Vec<u8>,
}

impl SessionFrame {
    pub fn picture(time: u64, alone: bool, data: impl Into<Vec<u8>>) -> Self {
        SessionFrame { kind: FrameKind::Picture, alone, time, data: data.into() }
    }

    pub fn sound(time: u64, data: impl Into<Vec<u8>>) -> Self {
        SessionFrame { kind: FrameKind::Sound, alone: true, time, data: data.into() }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(FRAME_HEADER_BYTES + self.data.len());
        out.extend([self.kind as u8, u8::from(self.alone), 0, 0]);
        out.extend(self.time.to_be_bytes());
        out.extend(&self.data);
        out
    }

    /// The frame in `bytes`; none for one too short or of a kind this
    /// doesn't know, which is ignored.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let (header, data) = bytes.split_at_checked(FRAME_HEADER_BYTES)?;
        let kind = match header[0] {
            1 => FrameKind::Picture,
            2 => FrameKind::Sound,
            _ => return None,
        };
        let time = u64::from_be_bytes(header[4..].try_into().ok()?);
        Some(SessionFrame { kind, alone: header[1] & 1 == 1, time, data: data.to_vec() })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_frame_is_its_header_and_its_bytes() {
        let picture = SessionFrame::picture(0x0102, true, b"png".as_slice());
        let bytes = picture.to_bytes();
        assert_eq!(bytes, [1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, b'p', b'n', b'g']);
        assert_eq!(SessionFrame::parse(&bytes), Some(picture));
        let sound = SessionFrame::sound(u64::MAX, vec![]);
        assert_eq!(SessionFrame::parse(&sound.to_bytes()), Some(sound));
        assert_eq!(SessionFrame::parse(&bytes[..11]), None);
        assert_eq!(SessionFrame::parse(&[9; 20]), None);
    }

    #[test]
    fn messages_are_tagged_and_newer_ones_are_ignored() {
        let key: FromPlayer =
            serde_json::from_value(json!({"type": "key", "code": "KeyW", "key": "z", "down": true})).unwrap();
        assert_eq!(key, FromPlayer::Key { code: "KeyW".into(), key: "z".into(), down: true });
        assert_eq!(serde_json::to_value(FromPlayer::Refresh).unwrap(), json!({"type": "refresh"}));
        let newer = json!({"type": "smell", "of": "rain"});
        assert_eq!(serde_json::from_value::<FromPlayer>(newer.clone()).unwrap(), FromPlayer::Unknown);
        assert_eq!(serde_json::from_value::<ToPlayer>(newer).unwrap(), ToPlayer::Unknown);
        let step = ToPlayer::Progress { step: "Starting".into(), done: None, total: None };
        assert_eq!(serde_json::to_value(step).unwrap(), json!({"type": "progress", "step": "Starting"}));
    }

    #[test]
    fn an_ended_message_defaults_retry_to_true_and_omits_it_when_true() {
        let over: ToPlayer = serde_json::from_value(json!({"type": "ended", "failed": true})).unwrap();
        assert_eq!(over, ToPlayer::Ended { message: None, failed: true, retry: true });
        assert_eq!(serde_json::to_value(&over).unwrap(), json!({"type": "ended", "failed": true}));
        let refused = ToPlayer::Ended { message: Some("no".into()), failed: true, retry: false };
        assert_eq!(
            serde_json::to_value(&refused).unwrap(),
            json!({"type": "ended", "message": "no", "failed": true, "retry": false})
        );
    }

    #[test]
    fn a_place_choices_and_text_are_plain_messages() {
        let place = SessionPlace { position: Some(0.5), cursor: Some("p2".into()), finished: false };
        let said = json!({"type": "place", "place": {"position": 0.5, "cursor": "p2", "finished": false}});
        assert_eq!(serde_json::to_value(ToPlayer::Place { place: place.clone() }).unwrap(), said);
        assert_eq!(serde_json::from_value::<ToPlayer>(said).unwrap(), ToPlayer::Place { place });
        let takes: ToPlayer = serde_json::from_value(json!({"type": "takes", "paste": true})).unwrap();
        assert_eq!(takes, ToPlayer::Takes { text: false, paste: true, copy: false }, "off unless said");
        let chosen: FromPlayer = serde_json::from_value(json!({"type": "choose", "id": "a"})).unwrap();
        assert_eq!(chosen, FromPlayer::Choose { id: "a".into() });
        assert_eq!(serde_json::to_value(FromPlayer::Copy).unwrap(), json!({"type": "copy"}));
    }

    #[test]
    fn a_place_is_held_to_what_progress_is() {
        let place =
            |position, cursor: Option<&str>| SessionPlace { position, cursor: cursor.map(Into::into), finished: false };
        assert_eq!(place(Some(1.0), Some("a")).problems(), None);
        assert!(place(Some(1.1), None).problems().is_some());
        assert!(place(Some(f64::NAN), None).problems().is_some());
        assert!(place(None, Some("a\nb")).problems().is_some());
        assert!(place(None, Some(&"x".repeat(1025))).problems().is_some());
    }

    #[test]
    fn choices_have_labels_ids_of_their_own_and_a_current_among_them() {
        let group = |ids: &[&str], current: Option<&str>| ChoiceGroup {
            label: "Voice".into(),
            options: ids.iter().map(|i| Choice::new(*i, format!("Voice {i}"))).collect(),
            current: current.map(Into::into),
            actions: vec![],
        };
        assert_eq!(choice_problems(&[group(&["a", "b"], Some("a")), group(&["c"], None)]), None);
        assert!(choice_problems(&[group(&["a"], None), group(&["a"], None)]).is_some(), "an id twice");
        assert!(choice_problems(&[group(&["a"], Some("b"))]).is_some(), "a current it hasn't");
        let nameless = ChoiceGroup { actions: vec![Choice::new("x", " ")], ..group(&[], None) };
        assert!(choice_problems(&[nameless]).is_some());
        assert!(choice_problems(&[ChoiceGroup::default()]).is_some());
    }

    #[test]
    fn a_start_says_its_inputs_or_why_not() {
        let started: SessionStart = serde_json::from_value(json!({"state": "started", "id": "a"})).unwrap();
        assert_eq!(started, SessionStart::Started { id: "a".into(), inputs: SessionInputs::default() });
        let newer: SessionStart = serde_json::from_value(json!({"state": "queued", "place": 3})).unwrap();
        assert_eq!(newer, SessionStart::Unknown);
        let over: SessionState = serde_json::from_value(json!({"state": "ended"})).unwrap();
        assert_eq!(over, SessionState::Ended { message: None });
    }

    #[test]
    fn a_request_names_the_item_and_its_plugin() {
        let asked: SessionRequest = serde_json::from_value(json!({
            "viewer": "play", "ends_after_secs": 90,
            "item": {"plugin": "shelf", "media_type": "tape", "item_id": "t1"},
        }))
        .unwrap();
        assert_eq!((asked.item.plugin.as_str(), asked.item.item.item_id.as_str()), ("shelf", "t1"));
        assert_eq!((asked.size, asked.place), (None, None));
    }
}
