//! palantarr-plugin-demo-sessions: a viewer that opens as a session, with
//! nothing behind it but what this draws: a moving test picture with a tone,
//! and a page of small text that says back the input it gets, keeps the line
//! you're at, offers a few choices, and takes text. For trying the app's
//! player, and the example of a plugin that runs something.

mod file;
mod page;
mod picture;
mod shown;

use std::{
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use palantarr_demo_catalogue::{Demo, Title, catalogue_check};
use palantarr_sdk::{
    AssetsResponse, CheckOutcome, Doc, Field, FieldKind, FromPlugin, Item, ItemRef, LibraryQuery, Manifest, MediaType,
    NeededCapability, OfferedCapability, SearchQuery, SearchResult, SessionInputs, SessionRequest, SessionStart,
    SessionState, Viewer, ViewerInput, ViewerOpen, ViewerVerb,
    runtime::{self, Acting, AssetStream, KeptSessions, Plugin, PluginError, SessionStream},
    service, uses,
};
use serde::Deserialize;
use serde_json::json;

/// What it lists, and the content type its viewer opens.
const SCREEN: &str = "demo-screen";
const CONTENT_TYPE: &str = "application/x-demo-screen";

/// How many sessions it runs at once.
const MOST: usize = 4;

/// A screen as an icon, a `data:` SVG URL.
const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='2' y='4' width='20' height='13' rx='2'/%3E%3Cpath d='M8 21h8M12 17v4'/%3E%3C/svg%3E";

#[derive(Deserialize)]
struct Catalogue {
    screens: Vec<Screen>,
}

/// One of the things it shows.
#[derive(Deserialize)]
pub struct Screen {
    id: String,
    title: String,
    kind: String,
    overview: String,
}

static DATA: LazyLock<Catalogue> =
    LazyLock::new(|| serde_json::from_str(include_str!("../data/catalogue.json")).expect("a valid catalogue.json"));

impl Title for Screen {
    fn id(&self) -> &str {
        &self.id
    }
    fn media_type(&self) -> &'static str {
        SCREEN
    }
    fn owned(&self) -> bool {
        true
    }
    fn searched_by(&self) -> Vec<&str> {
        vec![&self.title, &self.kind]
    }
    fn item(&self) -> Item {
        Item {
            id: self.id.clone(),
            media_type: SCREEN.into(),
            title: self.title.clone(),
            subtitle: Some(self.kind.clone()),
            overview: Some(self.overview.clone()),
            available: true,
            asset_types: vec![CONTENT_TYPE.into()],
            fields: [("kind".to_owned(), json!(self.kind))].into(),
            ..Default::default()
        }
    }
}

/// A session: what it shows of which item, since when and for whom.
struct Session {
    shows: Shows,
    began: Instant,
    item: FromPlugin<ItemRef>,
    acting: Acting,
    /// How the page was left, whichever stream shows it.
    page: Mutex<page::Left>,
}

#[derive(Clone, Copy, PartialEq)]
enum Shows {
    Picture,
    Page,
}

impl Shows {
    fn of(id: &str) -> Option<Self> {
        match id {
            "test-picture" => Some(Shows::Picture),
            "small-text" => Some(Shows::Page),
            _ => None,
        }
    }

    fn inputs(self) -> SessionInputs {
        match self {
            Shows::Picture => SessionInputs::default(),
            Shows::Page => SessionInputs { keys: true, pointer: true, pads: page::PADS },
        }
    }
}

/// The plugin: its catalogue, and the sessions running.
pub struct DemoSessions {
    demo: Demo<Screen>,
    sessions: KeptSessions<Session>,
}

impl Default for DemoSessions {
    fn default() -> Self {
        DemoSessions { demo: Demo::new(&DATA.screens, &[]), sessions: KeptSessions::new(MOST) }
    }
}

#[async_trait]
impl Plugin for DemoSessions {
    fn manifest(&self) -> Manifest {
        let mut screens = MediaType::new(SCREEN, "Screens (demo)").icon(ICON).browsed_by("kind");
        screens.fields = vec![Field::new("kind", "Kind", FieldKind::Enum)];
        Manifest {
            media_types: vec![screens],
            offers: OfferedCapability::each(&[service::LIBRARY, service::SEARCH, service::LOOKUP, service::ASSETS]),
            // Read through the server, as another plugin's would be.
            needs: vec![NeededCapability {
                media_types: vec![SCREEN.into()],
                ..NeededCapability::new(service::ASSETS)
            }],
            uses: vec![uses::Use::Manager],
            viewers: vec![Viewer {
                input: ViewerInput::Captured,
                ..Viewer::new("screen", "Demo session", ViewerVerb::Launch, [CONTENT_TYPE], ViewerOpen::Session)
            }],
            checks: vec![catalogue_check()],
            docs: vec![
                Doc::operating("Demo sessions", "A test picture and a page of text, opened as sessions"),
                Doc::administering("Demo sessions", "A viewer that opens as a session, with nothing real behind it."),
            ],
            ..Manifest::new("demo-sessions", "Demo sessions", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check(&self, _id: &str) -> Result<CheckOutcome, PluginError> {
        Ok(self.demo.counted("screens to show"))
    }

    async fn library(&self, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(self.demo.library(&q))
    }

    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Ok(self.demo.search(&q))
    }

    async fn item(&self, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        Ok(self.demo.item(media_type, id))
    }

    async fn assets(&self, media_type: &str, id: &str) -> Result<AssetsResponse, PluginError> {
        let page = media_type == SCREEN && Shows::of(id) == Some(Shows::Page);
        Ok(AssetsResponse { assets: if page { vec![file::asset()] } else { vec![] } })
    }

    async fn asset_stream(&self, asset_id: &str, _range: Option<&str>) -> Result<AssetStream, PluginError> {
        file::stream(asset_id)
    }

    async fn start_session(&self, asked: SessionRequest) -> Result<SessionStart, PluginError> {
        let item = &asked.item.item;
        let shows = self.demo.find(item).and_then(|s| Shows::of(&s.id));
        let Some(shows) = shows else {
            return Err(PluginError::BadRequest(format!("no {} {} here", item.media_type, item.item_id)));
        };
        let session = Session {
            shows,
            began: Instant::now(),
            acting: Acting::now(),
            page: Mutex::new(page::Left::at(asked.place.as_ref())),
            item: asked.item,
        };
        Ok(match self.sessions.start(Duration::from_secs(asked.ends_after_secs), session)? {
            Some(id) => SessionStart::Started { id, inputs: shows.inputs() },
            None => SessionStart::Full { message: format!("{MOST} demo sessions are open: close one first") },
        })
    }

    async fn session_alive(&self, id: &str) -> Result<SessionState, PluginError> {
        if let Some(session) = self.sessions.get(id) {
            session.acting.renew();
        }
        Ok(if self.sessions.alive(id) { SessionState::Running } else { SessionState::Ended { message: None } })
    }

    async fn end_session(&self, id: &str) -> Result<(), PluginError> {
        self.sessions.end(id);
        Ok(())
    }

    async fn session_stream(&self, id: &str) -> Result<SessionStream, PluginError> {
        let (session, stream, player) = self.sessions.stream(id)?;
        runtime::spawn(async move {
            match session.shows {
                Shows::Picture => picture::show(player, session.began).await,
                Shows::Page => page::show(player, &session).await,
            }
        });
        Ok(stream)
    }
}

#[cfg(test)]
mod tests;
