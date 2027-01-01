//! palantarr-plugin-dolphin-integration: plays a GameCube or Wii game with
//! Dolphin, as a session. Each has a Dolphin of its own, on a screen of its
//! own, in a small program of this plugin's (`player/`), which keeps it off
//! the network and to its own files.

mod config;
mod game;
mod keeping;
mod package;
mod pads;
mod playing;
mod saves;

use std::{path::PathBuf, sync::Arc, time::Duration};

use async_trait::async_trait;
use palantarr_sdk::{
    BringDoc, BroughtDoc, CheckOutcome, DispatchMode, Doc, Manifest, NeededCapability, PluginCheck, SessionInputs,
    SessionRequest, SessionStart, SessionState, Setting, SettingKind, UserData, Viewer, ViewerInput, ViewerOpen,
    ViewerVerb,
    runtime::{self, Acting, KeptSessions, Plugin, PluginError, SessionStream},
    service, uses,
};
use palantarr_session_program::{
    kept::{self, Session as _},
    library,
};

use game::Console;
use package::Package;
use playing::{Open, Playing};

pub const ID: &str = "dolphin-integration";
const DEFAULT_MEDIA_ROOT: &str = "/media/library";
const DEFAULT_MAX_SESSIONS: usize = 2;
const MOST_SESSIONS: usize = 16;

/// Where the libraries are.
fn media_root() -> PathBuf {
    palantarr_sdk::local_path(runtime::settings().text("mediaRoot").unwrap_or(DEFAULT_MEDIA_ROOT))
}

/// How many games run at once.
fn max_sessions() -> usize {
    runtime::settings().number("maxSessions").map_or(DEFAULT_MAX_SESSIONS, |n| (n as usize).clamp(1, MOST_SESSIONS))
}

/// What a user is told when `most` games are running.
fn full(most: usize) -> String {
    match most {
        1 => "A game is being played already: close it first".into(),
        n => format!("{n} games are being played already: close one first"),
    }
}

/// The plugin: the games running, and which of whose.
pub struct Dolphin {
    sessions: KeptSessions<Playing>,
    open: Arc<Open>,
    package: Arc<Package>,
}

impl Default for Dolphin {
    fn default() -> Self {
        Dolphin {
            sessions: KeptSessions::new(MOST_SESSIONS),
            open: Arc::default(),
            package: Arc::new(Package::new(std::env::temp_dir().join("dolphin"))),
        }
    }
}

fn viewer(console: Console, label: &str) -> Viewer {
    Viewer {
        input: ViewerInput::Captured,
        check: Some("dolphin".into()),
        ..Viewer::new(
            console.viewer(),
            label,
            ViewerVerb::Launch,
            [format!("platform:{}", console.viewer())],
            ViewerOpen::Session,
        )
    }
}

#[async_trait]
impl Plugin for Dolphin {
    fn manifest(&self) -> Manifest {
        let needs = |capability: &str, why: &str| NeededCapability::new(capability).mode(DispatchMode::One).reason(why);
        Manifest {
            media_volume: true,
            uses: vec![uses::Use::Views],
            needs: vec![
                needs(service::LOOKUP, "Find the file of the game you open").required(),
                needs(service::ASSETS, "Read a small game that isn't on a volume here"),
            ],
            viewers: vec![viewer(Console::GameCube, "Dolphin"), viewer(Console::Wii, "Dolphin, for Wii")],
            file_sets: vec![package::set()],
            user_collections: saves::collections(),
            user_data: true,
            settings: vec![
                Setting::new("mediaRoot", "Media folder", SettingKind::Directory)
                    .default_value(DEFAULT_MEDIA_ROOT)
                    .describe("The folder the libraries are in. Games are only read."),
                Setting::new("maxSessions", "Games at once", SettingKind::Number)
                    .default_value(DEFAULT_MAX_SESSIONS as i64)
                    .describe("How many games run at once (1 to 16): see the guide for what each takes."),
            ],
            checks: vec![
                PluginCheck { id: "dolphin".into(), label: "Dolphin".into() },
                PluginCheck { id: "storage".into(), label: "Media folder readable".into() },
            ],
            docs: vec![
                Doc::operating("Playing GameCube and Wii games", "The controls, saves and states"),
                Doc::administering("Dolphin integration", "Runs GameCube and Wii games here and streams them."),
            ],
            ..Manifest::new(ID, "Dolphin integration", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "dolphin" => Ok(playing::check().await),
            "storage" => Ok(library::check(media_root()).await),
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn take_user_data(&self) -> Result<UserData, PluginError> {
        let host = runtime::host().ok_or(PluginError::Unsupported)?;
        saves::take(&host.user_store()).await
    }

    async fn bring_user_doc(&self, doc: BringDoc) -> Result<BroughtDoc, PluginError> {
        saves::fit(doc)
    }

    async fn start_session(&self, asked: SessionRequest) -> Result<SessionStart, PluginError> {
        let unknown = || PluginError::BadRequest(format!("no viewer {} here", asked.viewer));
        let console = Console::of(&asked.viewer).ok_or_else(unknown)?;
        let (most, acting) = (max_sessions(), Acting::now());
        let game = playing::game(&asked.item, console, &media_root(), &acting).await?;
        let claim = self.open.claim(&game.key).await?;
        let lasts = Duration::from_secs(asked.ends_after_secs);
        let (session, start) = Playing::new(game, claim, self.package.clone(), acting);
        let Some(id) = self.sessions.start_among(most, lasts, session)? else {
            return Ok(SessionStart::Full { message: full(most) });
        };
        start.run();
        Ok(SessionStart::Started { id, inputs: SessionInputs { keys: true, pointer: true, pads: pads::PADS } })
    }

    async fn session_alive(&self, id: &str) -> Result<SessionState, PluginError> {
        Ok(kept::alive(&self.sessions, id))
    }

    async fn end_session(&self, id: &str) -> Result<(), PluginError> {
        if let Some(session) = self.sessions.end(id) {
            session.acting().renew();
        }
        Ok(())
    }

    async fn session_stream(&self, id: &str) -> Result<SessionStream, PluginError> {
        kept::stream(&self.sessions, id)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use palantarr_sdk::{
        AssetRole, MediaAsset,
        testing::{FakeServer, sound_manifest},
    };
    use palantarr_session_program::testing::{end, title_of};

    use super::*;

    #[tokio::test]
    async fn a_session_starts_and_says_why_it_ended_and_no_other_viewer_does() {
        let (server, dolphin) = (FakeServer::start().await, Dolphin::default());
        let item = title_of(&server, &["Alpha.dol"]);
        let asset = MediaAsset::new("a1", AssetRole::Primary, "Alpha.dol", "application/octet-stream");
        server.hold_files(item.clone(), vec![asset], &[b"a game"]);
        server.refuse_file_sets(true);
        let start = async |viewer: &str| {
            let asked = serde_json::json!({ "viewer": viewer, "item": item, "ends_after_secs": 60 });
            let asked = serde_json::from_value(asked).unwrap();
            server.within(server.acting_for("ada").run(dolphin.start_session(asked))).await
        };
        assert!(matches!(start("another").await, Err(PluginError::BadRequest(_))));
        let Ok(SessionStart::Started { id, inputs }) = start("gamecube").await else { panic!("it starts") };
        assert!(inputs.keys && inputs.pads == pads::PADS);
        let session = dolphin.sessions.get(&id).unwrap();
        let why = end(|| session.ended()).await.message;
        assert!(why.contains("approve"), "{why}");
        assert_eq!(dolphin.session_alive(&id).await.unwrap(), SessionState::Ended { message: Some(why) });
        dolphin.end_session(&id).await.unwrap();
    }

    #[tokio::test]
    async fn without_its_player_its_check_fails() {
        let dolphin = Dolphin::default();
        assert!(!dolphin.check("dolphin").await.unwrap().ok);
        dolphin.check("storage").await.unwrap();
        assert!(matches!(dolphin.check("another").await, Err(PluginError::Unsupported)));
    }

    #[test]
    fn it_opens_each_console_as_a_session_with_what_an_admin_approves_pinned() {
        let m = sound_manifest(&Dolphin::default(), ID);
        let opened: BTreeSet<_> = m.viewers.iter().flat_map(|v| v.accepts.clone()).collect();
        assert_eq!(opened, ["platform:gamecube", "platform:wii"].map(str::to_owned).into());
        assert!(m.viewers.iter().all(|v| v.open == ViewerOpen::Session && v.input == ViewerInput::Captured));
        assert!(m.media_volume && m.media_types.is_empty() && m.needs[0].required && !m.needs[1].required);
        assert_eq!(m.file_sets[0].files.len(), 2);
        assert!(m.file_sets[0].files.iter().all(|f| f.url.contains("/20261219T223927Z/")), "a day's archive");
        assert!(m.user_collections.iter().all(|c| c.files));
    }

    #[test]
    fn a_full_plugin_says_so() {
        assert_eq!(full(1), "A game is being played already: close it first");
        assert_eq!(full(3), "3 games are being played already: close one first");
    }
}
