//! palantarr-plugin-vlc-integration: plays a decrypted Blu-ray or DVD (an
//! image or its folder) with its menus, as a session. VLC does the playing,
//! in a small program of this plugin's (`player/`), one a session, which
//! gives up the network and every file but its disc before it opens it.
//! The same program makes a cover for a title nobody made one for
//! ([`still`]).

mod choices;
mod disc;
mod input;
mod place;
mod player;
mod playing;
mod still;
mod wire;

use std::{path::PathBuf, time::Duration};

use async_trait::async_trait;
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CheckOutcome, DispatchMode, Doc, ImageSize, Manifest,
    NeededCapability, OfferedCapability, PluginCheck, SessionInputs, SessionRequest, SessionStart, SessionState,
    Setting, SettingKind, Viewer, ViewerInput, ViewerOpen, ViewerVerb, content_types,
    runtime::{self, ImageResponse, KeptSessions, Plugin, PluginError, SessionStream},
    service, uses,
};
use palantarr_session_program::{kept, library};

use playing::Playing;

pub const ID: &str = "vlc-integration";
const DEFAULT_MEDIA_ROOT: &str = "/media/library";
const DEFAULT_MAX_SESSIONS: usize = 2;
const MOST_SESSIONS: usize = 16;

/// Where the libraries are.
fn media_root() -> PathBuf {
    palantarr_sdk::local_path(runtime::settings().text("mediaRoot").unwrap_or(DEFAULT_MEDIA_ROOT))
}

/// How many discs play at once.
fn max_sessions() -> usize {
    runtime::settings().number("maxSessions").map_or(DEFAULT_MAX_SESSIONS, |n| (n as usize).clamp(1, MOST_SESSIONS))
}

/// What a user is told when `most` discs are playing.
fn full(most: usize) -> String {
    match most {
        1 => "A disc is playing already: close it first".into(),
        n => format!("{n} discs are playing already: close one first"),
    }
}

/// The plugin: the discs playing.
pub struct Vlc {
    sessions: KeptSessions<Playing>,
    /// Whose turn it is to have a cover made.
    covers: still::Turn,
}

impl Default for Vlc {
    fn default() -> Self {
        Vlc { sessions: KeptSessions::new(MOST_SESSIONS), covers: still::Turn::default() }
    }
}

#[async_trait]
impl Plugin for Vlc {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_volume: true,
            uses: vec![uses::Use::Views],
            offers: vec![OfferedCapability::new(service::ARTWORK)],
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_from_files: true,
            needs: vec![
                NeededCapability::new(service::LOOKUP)
                    .mode(DispatchMode::One)
                    .required()
                    .reason("Find the file of the title you open, or that a cover is wanted for"),
                NeededCapability::new(service::ASSETS)
                    .reason("Read a disc's image through the server, where its library isn't mounted here"),
            ],
            viewers: vec![Viewer {
                open: ViewerOpen::Session,
                input: ViewerInput::Captured,
                check: Some("player".into()),
                ..Viewer::link("disc", "Disc player", ViewerVerb::Play, [content_types::VIDEO_DISC])
            }],
            settings: vec![
                Setting::new("mediaRoot", "Media folder", SettingKind::Directory)
                    .default_value(DEFAULT_MEDIA_ROOT)
                    .describe("The folder the libraries are in. Discs are only read."),
                Setting::new("maxSessions", "Discs at once", SettingKind::Number)
                    .default_value(DEFAULT_MAX_SESSIONS as i64)
                    .describe(
                        "How many discs play at once (1 to 16): each takes about 350 MB and most of a processor.",
                    ),
            ],
            checks: vec![
                PluginCheck { id: "player".into(), label: "Player".into() },
                PluginCheck { id: "storage".into(), label: "Media folder readable".into() },
            ],
            docs: vec![
                Doc::operating("Playing discs", "A Blu-ray or DVD in your library, with its menus"),
                Doc::administering("VLC integration", "Plays decrypted discs, menus and all, in a confined player."),
            ],
            ..Manifest::new(ID, "VLC integration", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "player" => Ok(player::check().await),
            "storage" => Ok(library::check(media_root()).await),
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn artwork_resolve(&self, asked: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(asked.items.iter().map(still::of).collect())
    }

    async fn image(&self, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        self.covers.image(reference, &media_root()).await
    }

    async fn start_session(&self, asked: SessionRequest) -> Result<SessionStart, PluginError> {
        let most = max_sessions();
        let playing = Playing::default();
        let disc = disc::of(&asked.item, &media_root(), &playing.acting).await?;
        let lasts = Duration::from_secs(asked.ends_after_secs);
        let Some(id) = self.sessions.start_among(most, lasts, playing)? else {
            return Ok(SessionStart::Full { message: full(most) });
        };
        if let Some(session) = self.sessions.get(&id) {
            session.play(disc, asked.place.as_ref().and_then(place::from));
        }
        Ok(SessionStart::Started { id, inputs: SessionInputs { keys: true, pointer: true, pads: input::PADS } })
    }

    async fn session_stream(&self, id: &str) -> Result<SessionStream, PluginError> {
        kept::stream(&self.sessions, id)
    }

    async fn session_alive(&self, id: &str) -> Result<SessionState, PluginError> {
        Ok(kept::alive(&self.sessions, id))
    }

    async fn end_session(&self, id: &str) -> Result<(), PluginError> {
        self.sessions.end(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
