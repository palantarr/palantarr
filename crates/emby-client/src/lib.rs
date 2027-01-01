//! The Emby and Jellyfin plugins, but for what the two servers differ in
//! ([`Server`]): a [`Client`] of either is its whole plugin.

mod assets;
mod dataset;
mod plugin;
mod refresh;
mod upstream;
mod views;
mod watching;

use palantarr_media_server::prelude::*;
use palantarr_sdk::{http::RequestBuilder, plugin::UiFile};
use palantarr_titles::media_type::{MOVIE, SERIES};

pub(crate) const ITEM_FIELDS: &str =
    "Overview,Genres,DateCreated,ProductionYear,CommunityRating,OfficialRating,Studios,RunTimeTicks,ProviderIds";

/// What a media server of the Emby/Jellyfin family differs in.
pub trait Server: Default + Send + Sync + 'static {
    /// Its name, as a user reads it, and in lower case, as its plugin's id
    /// (`<slug>-integration`) and the examples of its addresses have it.
    const NAME: &'static str;
    const SLUG: &'static str;
    /// Its plugin's version.
    const VERSION: &'static str;
    /// What's said when it refuses the API key, and where one is made.
    const REFUSED: &'static str;
    const KEYS_AT: &'static str;
    /// More `Fields` what's been watched is asked with, for its count and date.
    const WATCHED_FIELDS: &'static [&'static str] = &[];
    /// The `SubtitleMethod` that leaves subtitles out of a conversion, where
    /// one must be said.
    const DROP_SUBTITLES: Option<&'static str> = Some("Drop");
    /// Whether a link to a title ([`Server::web_path`]) needs the server's id.
    const LINKS_BY_SERVER: bool = false;

    /// Its plugin's guides ([`palantarr_sdk::guides!`]).
    fn doc_file(&self, path: &str) -> Option<UiFile>;

    /// Whether `id` is an id of this server's: no other is asked for.
    fn is_own_id(id: &str) -> bool;

    /// The path (starting with `/`) to title `id` in the web app of the
    /// server whose own id is `server`.
    fn web_path(id: &str, _server: &str) -> String {
        format!("/web/index.html#!/details?id={id}")
    }
}

/// Connection settings for an Emby/Jellyfin server.
pub struct Config {
    pub url: String,
    pub api_key: String,
    pub public_url: Option<String>,
    pub user_id: Option<String>,
    pub media_root: Option<String>,
}

impl Config {
    /// Reads the server's settings from the plugin runtime.
    pub fn now() -> Result<Config, PluginError> {
        let s = runtime::settings();
        Ok(Config {
            url: s.need_url("url")?.to_owned(),
            api_key: s.need("apiKey")?.to_owned(),
            public_url: s.url("publicUrl").map(str::to_owned),
            user_id: s.str("userId").map(str::to_owned),
            media_root: media_root(&s).map(str::to_owned),
        })
    }

    /// The `Authorization` header carrying the server's API key.
    pub fn auth_header(&self) -> String {
        format!(
            r#"MediaBrowser Client="palantarr", Device="server", DeviceId="palantarr", Version="0.1.0", Token="{}""#,
            self.api_key
        )
    }
}

/// The plugin of server `S`.
#[derive(Default)]
pub struct Client<S> {
    http: http::Client,
    server: S,
}

impl<S: Server> Configured for Client<S> {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl<S: Server> Api for Client<S> {
    fn api<'a>(&'a self, c: &'a Config) -> Endpoint<'a> {
        Endpoint { refused: S::REFUSED, http: &self.http, url: &c.url, path: "" }
    }

    fn sign(c: &Config, req: RequestBuilder) -> RequestBuilder {
        req.header("Authorization", c.auth_header())
    }
}

impl<S: Server> Client<S> {
    /// The `Items` endpoint path, scoped to `user_id` when configured.
    pub(crate) fn items_path(c: &Config) -> String {
        match &c.user_id {
            Some(uid) if !uid.is_empty() => format!("Users/{uid}/Items"),
            _ => "Items".into(),
        }
    }

    /// Maps palantarr's media type filter to the server's `IncludeItemTypes` value.
    pub(crate) fn include_types(media_type: Option<&str>) -> Option<&'static str> {
        match media_type {
            None => Some("Movie,Series"),
            Some(MOVIE) => Some("Movie"),
            Some(SERIES) => Some("Series"),
            Some(_) => None,
        }
    }

    /// `fields`, with what [`Server::WATCHED_FIELDS`] adds.
    pub(crate) fn watched(fields: &str) -> String {
        [&[fields], S::WATCHED_FIELDS].concat().join(",")
    }

    /// The server's own id, for its links that need it.
    pub(crate) async fn server_id(&self, c: &Config) -> Result<String, PluginError> {
        if !S::LINKS_BY_SERVER {
            return Ok(String::new());
        }
        Ok(self.get::<upstream::SystemInfo>(c, "System/Info", &[]).await?.id)
    }
}

/// `id`, when it's one of `S`'s.
pub(crate) fn own_id<S: Server>(id: &str) -> Result<&str, PluginError> {
    let id = palantarr_media_server::assets::checked_id(id, "item id")?;
    if S::is_own_id(id) { Ok(id) } else { Err(PluginError::BadRequest(format!("{id:?} is no id of {}'s", S::NAME))) }
}

/// Whether `id` is a GUID: 32 hex digits, hyphenated or not.
pub fn is_guid(id: &str) -> bool {
    let hex =
        id.chars().filter(|ch| *ch != '-').count() == 32 && id.chars().all(|ch| ch == '-' || ch.is_ascii_hexdigit());
    let hyphens: Vec<usize> = id.match_indices('-').map(|(at, _)| at).collect();
    hex && (hyphens.is_empty() || hyphens == [8, 13, 18, 23])
}

/// Whether `id` is a whole number.
pub fn is_number(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) mod tests {
    use palantarr_sdk::testing::Asked;

    use super::*;

    #[derive(Default)]
    pub(crate) struct TestServer;

    impl Server for TestServer {
        const NAME: &'static str = "Jellyfin";
        const SLUG: &'static str = "jellyfin";
        const VERSION: &'static str = "0.1.0";
        const REFUSED: &'static str = "Jellyfin refused the API key";
        const KEYS_AT: &'static str = "Jellyfin: Dashboard, API Keys";

        fn doc_file(&self, _path: &str) -> Option<UiFile> {
            None
        }

        fn is_own_id(id: &str) -> bool {
            !is_number(id)
        }
    }

    pub(crate) type TestClient = Client<TestServer>;

    pub(crate) fn token_is_good(asked: &Asked) -> bool {
        asked.header("authorization").is_some_and(|a| a.contains(r#"Token="good""#))
    }

    #[test]
    fn an_id_is_a_guid_or_a_number_by_its_form() {
        assert!(is_guid("4b6a1d2e3f40a1b2c3d4e5f60718293a") && is_guid("0f0e0d0c-0b0a-0908-0706-050403020100"));
        assert!(!is_guid("12") && !is_guid(""));
        assert!(is_number("12") && !is_number("") && !is_number("12a") && !is_number("1,2") && !is_number("-1"));
    }

    #[test]
    fn include_types_maps_movies_and_series() {
        assert_eq!(TestClient::include_types(None), Some("Movie,Series"));
        assert_eq!(TestClient::include_types(Some("movie")), Some("Movie"));
        assert_eq!(TestClient::include_types(Some("series")), Some("Series"));
        assert_eq!(TestClient::include_types(Some("book")), None);
    }
}
