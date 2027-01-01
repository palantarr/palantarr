//! palantarr-plugin-navidrome-integration: connects palantarr to Navidrome
//! (and OpenSubsonic servers) for the `music` media type: albums library,
//! recently added Calendar & Home widget, search, direct Listen links and datasets.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use palantarr_media_server::prelude::*;
use palantarr_sdk::events::{MEDIA_AVAILABLE, MediaAvailable};
use palantarr_titles::{media_type::MUSIC, scheme::MUSICBRAINZ_RELEASE};
use serde::Deserialize;

#[derive(Clone, Default)]
pub struct Navidrome {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Navidrome URL", SettingKind::Url)
            .example("http://navidrome:4533")
            .required()
            .describe("Navidrome as the plugin reaches it, e.g. http://navidrome:4533"),
        Setting::new("username", "Username", SettingKind::Text)
            .example("admin")
            .required()
            .describe("Navidrome username"),
        Setting::new("password", "Password", SettingKind::Secret).required().describe("Navidrome password"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://music.example")
            .describe("Navidrome as your browser reaches it, for Listen links"),
    ]
}

/// What an image reference to a cover starts with, before its `coverArt`.
const COVER: &str = "cover/";

/// The Subsonic API's code for what was asked for not being there.
const NOT_FOUND: i64 = 70;

/// The settings, as one call uses them.
pub type Config = palantarr_media_server::Account;

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "subsonic-response")]
    response: SubsonicResponse,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicResponse {
    status: String,
    #[serde(default)]
    server_version: Option<String>,
    #[serde(default)]
    version: Option<String>,
    error: Option<SubsonicError>,
    album_list2: Option<AlbumList>,
    search_result3: Option<SearchResult3>,
}

#[derive(Deserialize)]
struct SubsonicError {
    #[serde(default)]
    code: i64,
    message: String,
}

#[derive(Deserialize)]
struct AlbumList {
    #[serde(default)]
    album: Vec<AlbumDto>,
}

#[derive(Deserialize)]
struct SearchResult3 {
    #[serde(default)]
    album: Vec<AlbumDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlbumDto {
    id: String,
    name: String,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    genre: Option<String>,
    #[serde(default)]
    year: Option<i64>,
    #[serde(default)]
    song_count: i64,
    #[serde(default)]
    play_count: i64,
    created: Option<DateTime<Utc>>,
    /// What `getCoverArt` knows its cover by.
    #[serde(default)]
    cover_art: Option<String>,
    /// OpenSubsonic's: its MusicBrainz release, if tagged.
    #[serde(default)]
    music_brainz_id: Option<String>,
    /// OpenSubsonic's: each of its artists and genres, where Subsonic's
    /// `artist` and `genre` are one text.
    #[serde(default)]
    artists: Vec<Named>,
    #[serde(default)]
    genres: Vec<Named>,
}

/// Something OpenSubsonic lists by name.
#[derive(Deserialize)]
struct Named {
    #[serde(default)]
    name: String,
}

impl AlbumDto {
    /// Its artists and genres: OpenSubsonic's lists, else Subsonic's one of
    /// each.
    fn tags(&self) -> [(&'static str, Vec<&str>); 2] {
        [
            ("artist", tag_names(&self.artists, self.artist.as_deref())),
            ("genre", tag_names(&self.genres, self.genre.as_deref())),
        ]
    }

    fn external_ids(&self) -> BTreeMap<String, String> {
        let id = self.music_brainz_id.as_deref().map(str::trim).filter(|id| !id.is_empty());
        id.map(|id| BTreeMap::from([(MUSICBRAINZ_RELEASE.to_owned(), id.to_owned())])).unwrap_or_default()
    }

    /// Its cover: Navidrome's own copy, streamed through the plugin.
    fn cover(&self) -> Option<String> {
        self.cover_art.as_deref().filter(|c| !c.is_empty()).map(|c| palantarr_sdk::image_ref(format!("{COVER}{c}")))
    }
}

/// The names `list` holds, each once, else `one`'s.
fn tag_names<'a>(list: &'a [Named], one: Option<&'a str>) -> Vec<&'a str> {
    let names = palantarr_sdk::distinct(list.iter().map(|n| n.name.as_str()));
    if names.is_empty() { palantarr_sdk::distinct(one) } else { names }
}

fn fields() -> Vec<Field> {
    vec![
        Field::artist(),
        Field::genre(),
        Field::year(),
        Field::new("tracks", "Tracks", FieldKind::Number),
        Field::new("plays", "Plays", FieldKind::Number).personal(),
    ]
}

fn album_link(a: &AlbumDto, public_url: Option<&str>) -> Option<String> {
    public_url.map(|base| format!("{base}/app/#/album/{}/show", a.id))
}

fn to_item(a: &AlbumDto, public_url: Option<&str>) -> Item {
    let mut f = BTreeMap::new();
    for (field, names) in a.tags().into_iter().filter(|(_, n)| !n.is_empty()) {
        f.insert(field.into(), json!(names));
    }
    if let Some(y) = a.year.filter(|y| *y > 0) {
        f.insert("year".into(), json!(y));
    }
    f.insert("tracks".into(), json!(a.song_count));
    f.insert("plays".into(), json!(a.play_count));
    Item {
        id: a.id.clone(),
        media_type: MUSIC.into(),
        title: a.name.clone(),
        subtitle: a.artist.clone(),
        overview: None,
        image: a.cover(),
        link: album_link(a, public_url),
        available: true,
        added_at: a.created,
        content_rating: None,
        fields: f,
        external_ids: a.external_ids(),
        ..Default::default()
    }
}

fn to_calendar(a: &AlbumDto, start: NaiveDate, end: NaiveDate, public_url: Option<&str>) -> Option<CalendarEntry> {
    let at = a.created?;
    if !(start..=end).contains(&at.date_naive()) {
        return None;
    }
    Some(CalendarEntry {
        id: format!("added:{}", a.id),
        media_type: MUSIC.into(),
        title: a.name.clone(),
        subtitle: a.artist.clone(),
        label: "Added to Navidrome".into(),
        at,
        all_day: true,
        available: true,
        image: a.cover(),
        link: album_link(a, public_url),
        content_rating: None,
        external_ids: a.external_ids(),
    })
}

impl Navidrome {
    async fn ask(&self, c: &Config, endpoint: &str, extra: &[(&str, String)]) -> Result<http::Response, PluginError> {
        let mut q: Vec<(&str, String)> = vec![
            ("u", c.username.clone()),
            ("p", c.password.clone()),
            ("v", "1.16.1".into()),
            ("c", "palantarr".into()),
            ("f", "json".into()),
        ];
        q.extend_from_slice(extra);
        let asked = self.http.get(format!("{}/rest/{endpoint}.view", c.url)).query_pairs(&q);
        asked.send().await.map_err(PluginError::upstream)
    }

    async fn call(
        &self,
        c: &Config,
        endpoint: &str,
        extra: &[(&str, String)],
    ) -> Result<SubsonicResponse, PluginError> {
        let resp = self.ask(c, endpoint, extra).await?;
        let env: Envelope = body(resp, "Subsonic response")?;
        if env.response.status != "ok" {
            let msg = env.response.error.map(|e| e.message).unwrap_or_else(|| "Subsonic API error".into());
            return Err(PluginError::Upstream(msg));
        }
        Ok(env.response)
    }

    async fn fetch_albums(&self, c: &Config, size: usize) -> Result<Vec<AlbumDto>, PluginError> {
        let r = self.call(c, "getAlbumList2", &[("type", "newest".into()), ("size", size.to_string())]).await?;
        Ok(r.album_list2.map(|l| l.album).unwrap_or_default())
    }
}

impl Configured for Navidrome {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Views for Navidrome {
    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(MUSIC) {
            return Ok(vec![]);
        }
        let albums = self.fetch_albums(c, 500).await?;
        let base = c.public_url.as_deref();
        Ok(albums.iter().map(|a| to_item(a, base)).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let Some(typed) = q.typed_for(MUSIC) else { return Ok(vec![]) };
        let r = self
            .call(
                c,
                "search3",
                &[
                    ("query", typed.to_owned()),
                    ("albumCount", "30".into()),
                    ("artistCount", "0".into()),
                    ("songCount", "0".into()),
                ],
            )
            .await?;
        let albums = r.search_result3.map(|s| s.album).unwrap_or_default();
        Ok(held(albums.iter().map(|a| to_item(a, c.public_url.as_deref()))))
    }

    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let albums = self.fetch_albums(c, 200).await?;
        Ok(albums.iter().filter_map(|a| to_calendar(a, q.start, q.end, c.public_url.as_deref())).collect())
    }

    async fn recent(&self, c: &Config, n: usize) -> Result<Vec<ListItem>, PluginError> {
        let albums = self.fetch_albums(c, n).await?;
        Ok(albums
            .iter()
            .map(|a| ListItem {
                title: a.name.clone(),
                subtitle: a.artist.clone(),
                image: a.cover(),
                link: album_link(a, c.public_url.as_deref()),
                at: a.created,
                item: Some(to_item(a, c.public_url.as_deref()).into()),
            })
            .collect())
    }

    async fn image(&self, c: &Config, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = reference.strip_prefix(COVER).filter(|id| !id.is_empty()) else { return Ok(None) };
        let width = match size {
            ImageSize::Thumb => Some("250"),
            ImageSize::Card => Some("500"),
            ImageSize::Full => None,
        };
        let mut asked = vec![("id", id.to_owned())];
        asked.extend(width.map(|w| ("size", w.to_owned())));
        let resp = self.ask(c, "getCoverArt", &asked).await?;
        // Its errors come as a 200, in the envelope.
        if resp.header("content-type").is_some_and(|t| t.contains("json")) {
            let env: Envelope = body(resp, "Subsonic response")?;
            return match env.response.error {
                Some(e) if e.code == NOT_FOUND => Ok(None),
                e => Err(PluginError::Upstream(e.map_or_else(|| "no cover in the answer".into(), |e| e.message))),
            };
        }
        ImageResponse::passed_on(resp, "image/jpeg")
    }

    async fn open_viewer(&self, c: &Config, viewer: &str, item: &str) -> Result<ViewerOpenResponse, PluginError> {
        link_viewer(viewer, &["play"], c.public_url.as_deref(), item, |id| format!("/app/#/album/{id}/show"))
    }
}

#[async_trait]
impl Datasets for Navidrome {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "albums" {
            return Err(PluginError::Unsupported);
        }
        let albums = self.fetch_albums(c, 500).await?;
        let rows = albums
            .iter()
            .map(|a| {
                let mut row = BTreeMap::from([
                    ("album".into(), json!(a.name)),
                    ("artist".into(), json!([a.artist.as_deref().unwrap_or("Unknown")])),
                    ("genre".into(), json!([a.genre.as_deref().unwrap_or("Unknown")])),
                    ("tracks".into(), json!(a.song_count)),
                    ("plays".into(), json!(a.play_count)),
                ]);
                if let Some(y) = a.year.filter(|y| *y > 0) {
                    row.insert("year".into(), json!(y));
                }
                row
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

palantarr_sdk::lacks!(Navidrome: Artwork, Watching, Assets, Requests, Brokered, Jobs);
#[async_trait]
impl Arrivals for Navidrome {
    /// Has Navidrome pick up music that arrived: a scan, of every library
    /// (the Subsonic API scans no one folder or library).
    async fn arrived(&self, c: &Config, _: &MediaAvailable, _: &str) -> Result<(), PluginError> {
        self.call(c, "startScan", &[]).await.map(drop)
    }
}

#[async_trait]
impl Integration for Navidrome {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: media_types(&[(MUSIC, "Music", palantarr_sdk::icon::NOTES, Field::genre())], &fields()),
            offers: offers(&[service::LIBRARY, service::CALENDAR, service::SEARCH], &[]),
            fills: vec![recent_fill("Recently added (Navidrome)", 26)],
            viewers: vec![Viewer::link("play", "Play in Navidrome", ViewerVerb::Play, ["*/*"])],
            settings: settings(),
            subscriptions: vec![MEDIA_AVAILABLE.into()],
            checks: vec![upstream_check("Navidrome")],
            datasets: vec![Dataset {
                id: "albums".into(),
                label: "Navidrome albums".into(),
                description: Some("Music albums in Navidrome with artist, genre, year, tracks and play counts.".into()),
                fields: [vec![Field::new("album", "Album", FieldKind::Text)], fields()].concat(),
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "navidrome-by-genre".into(),
                    name: "Albums by genre".into(),
                    description: Some("Distribution of Navidrome albums by genre.".into()),
                    spec: json!({
                        "render": "pie",
                        "series": [{
                            "label": "Albums",
                            "source": "dataset:navidrome-integration:albums",
                            "metric": { "kind": "count" },
                            "group_by": "genre",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "navidrome-by-artist".into(),
                    name: "Top artists by album count".into(),
                    description: Some("Number of albums per artist in Navidrome.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Albums",
                            "source": "dataset:navidrome-integration:albums",
                            "metric": { "kind": "count" },
                            "group_by": "artist",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating("Navidrome", "Navidrome adds the music albums on your Navidrome server to palantarr."),
                Doc::administering("Navidrome", "Music albums, search and Listen links from Navidrome."),
            ],
            ..manifest("navidrome-integration", "Navidrome", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        CheckOutcome::of(self.call(c, "ping", &[]).await, |r| {
            format!("Navidrome reachable ({})", r.server_version.or(r.version).unwrap_or_else(|| "ok".into()))
        })
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Navidrome>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = Navidrome::default();
        assert!(p.manifest().problems().is_empty());
        assert!(p.doc_file("README.md").is_some());
    }

    #[test]
    fn an_albums_artists_and_genres_are_its_tags() {
        let album = |v: Value| AlbumDto::deserialize(v).unwrap();
        let open = album(json!({"id":"a1","name":"Lanterns","artist":"Ann One & Bo Two","genre":"Folk",
            "artists":[{"id":"r1","name":"Ann One"},{"id":"r2","name":"Bo Two"}],"genres":[{"name":"Folk"},{"name":"Ambient"}]}));
        let f = to_item(&open, None).fields;
        assert_eq!((&f["artist"], &f["genre"]), (&json!(["Ann One", "Bo Two"]), &json!(["Folk", "Ambient"])));
        let plain = album(json!({"id":"a2","name":"Roads","artist":"Cy Three","genre":"Jazz"}));
        let f = to_item(&plain, None).fields;
        assert_eq!((&f["artist"], &f["genre"]), (&json!(["Cy Three"]), &json!(["Jazz"])), "Subsonic's one of each");
        assert!(fields().contains(&Field::artist()) && fields().contains(&Field::genre()));
        assert!(f.keys().all(|k| fields().iter().any(|d| d.id == *k)), "{f:?}");
    }

    #[tokio::test]
    async fn subsonic_ping_library_search_and_dataset_work() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            Answer::json(if !asked.query.contains("u=admin&p=pw") {
                json!({"subsonic-response":{"status":"failed","error":{"message":"Wrong username or password"}}})
            } else if asked.is("GET", "/rest/ping.view") {
                json!({"subsonic-response":{"status":"ok","serverVersion":"0.55.0"}})
            } else if asked.is("GET", "/rest/getAlbumList2.view") {
                json!({"subsonic-response":{"status":"ok","albumList2":{"album":[
                    {"id":"a1","name":"Discovery","artist":"Daft Punk","genre":"Electronic","year":2001,"songCount":14,"duration":3660,"playCount":42,"created":"2026-11-12T00:00:00Z"}
                ]}}})
            } else if asked.is("GET", "/rest/search3.view") {
                json!({"subsonic-response":{"status":"ok","searchResult3":{"album":[
                    {"id":"a1","name":"Discovery","artist":"Daft Punk","genre":"Electronic","year":2001,"songCount":14,"duration":3660,"playCount":42,
                     "musicBrainzId":"48117b82-8f0e-4d3a-9a0f-4c4c2d6f0d5e"},
                    {"id":"a2","name":"Untagged","musicBrainzId":""}
                ]}}})
            } else {
                json!({"subsonic-response":{"status":"failed","error":{"message":"not found"}}})
            })
        })
        .await;
        let url = up.url().to_owned();
        let plugin = Navidrome::default();
        let cfg = Config {
            url,
            username: "admin".into(),
            password: "pw".into(),
            public_url: Some("https://music.example".into()),
        };
        assert!(plugin.check_upstream(&cfg).await.ok);
        let (_, _) =
            palantarr_sdk::testing::one_of_each(&plugin, &cfg, "music", CalendarQuery::month(2026, 11).unwrap()).await;
        let hits = plugin.search(&cfg, SearchQuery::new("discovery")).await.unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].item.external_ids["musicbrainz_release"], "48117b82-8f0e-4d3a-9a0f-4c4c2d6f0d5e");
        assert!(hits[1].item.external_ids.is_empty(), "untagged");
        let ds = plugin.dataset(&cfg, "albums").await.unwrap();
        assert_eq!(ds.rows[0]["plays"], 42);
        assert_eq!(ds.rows[0]["artist"], json!(["Daft Punk"]), "as the field is: a tag");
    }

    #[tokio::test]
    async fn an_albums_cover_is_navidromes_own_streamed_by_its_ref() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            let album = json!({"id":"a1","name":"Lanterns","coverArt":"al-a1_0","created":"2026-11-12T00:00:00Z"});
            if !asked.is("GET", "/rest/getCoverArt.view") {
                return Answer::json(json!({"subsonic-response":{"status":"ok","albumList2":{"album":[album]},
                    "searchResult3":{"album":[album, {"id":"a2","name":"Bare"}]}}}));
            }
            match asked.query_value("id").as_deref() {
                Some("al-a1_0") => Answer::text("image/webp", format!("at {:?}", asked.query_value("size"))),
                // An error is said in a 200, as every answer is.
                Some("al-gone") => Answer::json(json!({"subsonic-response":{"status":"failed","error":{"code":70,"message":"Artwork not found"}}})),
                _ => Answer::json(json!({"subsonic-response":{"status":"failed","error":{"code":40,"message":"Wrong username or password"}}})),
            }
        })
        .await;
        let cfg =
            Config { url: up.url().to_owned(), username: "admin".into(), password: "pw".into(), public_url: None };
        let plugin = Navidrome::default();
        let (item, entry) =
            palantarr_sdk::testing::one_of_each(&plugin, &cfg, MUSIC, CalendarQuery::month(2026, 11).unwrap()).await;
        let cover = Some("plugin-image:cover/al-a1_0".to_owned());
        assert_eq!((&item.image, &entry.image), (&cover, &cover));
        assert_eq!(plugin.recent(&cfg, 5).await.unwrap()[0].image, cover);
        let hits = plugin.search(&cfg, SearchQuery::new("lanterns")).await.unwrap();
        assert_eq!((&hits[0].item.image, &hits[1].item.image), (&cover, &None), "none said, none given");

        let image = async |reference, size| plugin.image(&cfg, reference, size).await;
        let card = image("cover/al-a1_0", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((card.content_type.as_str(), card.body.as_slice()), ("image/webp", &b"at Some(\"500\")"[..]));
        let full = image("cover/al-a1_0", ImageSize::Full).await.unwrap().unwrap();
        assert_eq!(full.body, b"at None", "as it is");
        assert_eq!(image("cover/al-gone", ImageSize::Card).await.unwrap(), None);
        assert_eq!(image("album/a1", ImageSize::Card).await.unwrap(), None, "no ref of its own");
        assert!(image("cover/al-refused", ImageSize::Card).await.is_err(), "refused, not missing");
    }

    #[tokio::test]
    async fn music_that_arrived_starts_a_scan_and_anything_else_doesnt() {
        use palantarr_sdk::{
            EmitEvent,
            testing::{Answer, Upstream},
        };
        let up = Upstream::start(|_| {
            Answer::json(json!({"subsonic-response":{"status":"ok","scanStatus":{"scanning":true,"count":0}}}))
        })
        .await;
        let cfg =
            Config { url: up.url().to_owned(), username: "admin".into(), password: "pw".into(), public_url: None };
        let arrived =
            MediaAvailable { title: "Ragtime".into(), dir: Some("music/Ragtime".into()), ..Default::default() };
        let event = |media_type| EmitEvent::of(MEDIA_AVAILABLE, media_type, "1", &arrived).stamped("1".into(), "a");
        let plugin = Navidrome::default();
        assert!(event("book").arrived(&plugin.manifest()).is_none(), "not music");
        let (music, _) = event(MUSIC).arrived(&plugin.manifest()).unwrap();
        plugin.arrived(&cfg, &music, MUSIC).await.unwrap();
        let asked = up.asked();
        assert_eq!(asked.len(), 1);
        assert!(asked[0].is("GET", "/rest/startScan.view"), "{:?}", asked[0].path);
    }
}
