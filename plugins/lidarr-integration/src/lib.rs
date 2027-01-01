//! palantarr-plugin-lidarr-integration: connects palantarr to Lidarr (`/api/v1`)
//! for the `music` media type: artist library, album release calendar,
//! MusicBrainz lookup/search, requests, system health checks and datasets.

use palantarr_sdk::CheckOutcome;
use palantarr_sdk::integration::{Configured, Datasets, Integration, Requests, Views};
use palantarr_titles::{ids::is_uuid, media_type::MUSIC};
use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use palantarr_arr_client::{
    ArrClient, Image, Named,
    brokered::{Arr, Held, Library},
    cover_of, dataset_fields, dataset_row,
    files::{ArrFile, item_files},
    pick,
};
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, Dataset, DatasetRows, Doc, Field, FieldKind, ImageSize, Item, ItemRef, ItemStatus,
    LibraryQuery, Manifest, MediaType, PluginReport, RequestOutcome, RequestStatus, SearchQuery, SearchResult, Setting,
    SettingKind, http,
    runtime::{self, ImageResponse, PluginError, Upstream},
};
use serde::Deserialize;
use serde_json::{Value, json};

/// The `external_ids` scheme of an artist's id: only this plugin names it.
const MUSICBRAINZ: &str = "musicbrainz";
const PLUGIN_ID: &str = "lidarr-integration";
/// Lidarr's folder under `/MediaCover/` for albums' covers, beside its
/// artists' own.
const ALBUMS: &str = "Albums";

#[derive(Clone, Default)]
pub struct Lidarr {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Lidarr URL", SettingKind::Url)
            .example("http://lidarr:8686")
            .required()
            .describe("Lidarr as the plugin reaches it, e.g. http://lidarr:8686"),
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .required()
            .describe("Lidarr: Settings, General, API Key"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://lidarr.example")
            .describe("Lidarr as a browser reaches it, for links"),
        Setting::new("qualityProfile", "Quality profile", SettingKind::Text)
            .describe("For requested artists, by name or id; Lidarr's first if unset"),
        Setting::new("metadataProfile", "Metadata profile", SettingKind::Text)
            .describe("For requested artists, by name or id; Lidarr's first if unset"),
        Setting::new("rootFolder", "Root folder", SettingKind::Text)
            .describe("Where requested artists go, by path or id; Lidarr's first if unset"),
    ]
}

pub struct Config {
    up: Upstream,
    quality_profile: Option<String>,
    metadata_profile: Option<String>,
    root_folder: Option<String>,
}

impl Config {
    fn now() -> Result<Config, PluginError> {
        let s = runtime::settings();
        Ok(Config {
            up: s.upstream("apiKey")?,
            quality_profile: s.str("qualityProfile").map(str::to_owned),
            metadata_profile: s.str("metadataProfile").map(str::to_owned),
            root_folder: s.str("rootFolder").map(str::to_owned),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Artist {
    #[serde(default)]
    id: i64,
    foreign_artist_id: String,
    artist_name: String,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    images: Vec<Image>,
    #[serde(default)]
    ratings: Option<Ratings>,
    #[serde(default)]
    statistics: Option<ArtistStats>,
    /// Its folder, once it's in the library.
    #[serde(default)]
    path: Option<String>,
}

impl Artist {
    /// Where a request for it stands, once it's in the library: by how many
    /// of its tracks are on hand.
    fn status(&self) -> RequestStatus {
        let s = self.statistics.as_ref();
        palantarr_arr_client::held_status(s.map_or(0, |s| s.track_file_count), s.map_or(0, |s| s.track_count))
    }
}

#[derive(Deserialize)]
struct Ratings {
    value: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ArtistStats {
    #[serde(default)]
    album_count: i64,
    #[serde(default)]
    track_file_count: i64,
    #[serde(default)]
    track_count: i64,
    #[serde(default)]
    size_on_disk: i64,
}

impl ArtistStats {
    /// As [`count_fields`] names them: those missing are those not on disk.
    fn counts(&self) -> [(String, Value); 3] {
        [
            ("albums".into(), json!(self.album_count)),
            ("tracks_have".into(), json!(self.track_file_count)),
            ("missing_tracks".into(), json!((self.track_count - self.track_file_count).max(0))),
        ]
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Album {
    id: i64,
    title: String,
    release_date: Option<DateTime<Utc>>,
    #[serde(default)]
    album_type: Option<String>,
    #[serde(default)]
    images: Vec<Image>,
    #[serde(default)]
    artist: Option<AlbumArtist>,
    #[serde(default)]
    statistics: Option<AlbumStats>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlbumArtist {
    artist_name: String,
    foreign_artist_id: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct AlbumStats {
    #[serde(default)]
    track_file_count: i64,
}

/// Lidarr's artists, as its brokered capabilities tell them.
const ARTISTS: Library = Library {
    plugin: PLUGIN_ID,
    media_types: &[MUSIC],
    path: "artist",
    include: &["includeArtist", "includeAlbum"],
    of: &[("album", "title"), ("artist", "artistName")],
    media_type_of: Library::none,
    exclusion: "addImportListExclusion",
};

fn fields() -> Vec<Field> {
    [Field::artist(), Field::genre(), Field::release_status(), Field::rating()]
        .into_iter()
        .chain(count_fields())
        .collect()
}

/// An artist's counts, as its item's fields and its dataset row's.
fn count_fields() -> [Field; 3] {
    [
        Field::new("albums", "Albums", FieldKind::Number),
        Field::new("tracks_have", "Tracks on disk", FieldKind::Number),
        Field::new("missing_tracks", "Missing tracks", FieldKind::Number),
    ]
}

fn artist_link(a: &Artist, public_url: Option<&str>) -> Option<String> {
    if a.id <= 0 {
        return None;
    }
    public_url.map(|base| format!("{base}/artist/{}", a.foreign_artist_id))
}

fn to_item(a: &Artist, public_url: Option<&str>) -> Item {
    let mut f = BTreeMap::new();
    if !a.artist_name.trim().is_empty() {
        f.insert("artist".into(), json!([a.artist_name.trim()]));
    }
    if !a.genres.is_empty() {
        f.insert("genre".into(), json!(a.genres));
    }
    if let Some(st) = a.status.as_deref().filter(|s| !s.is_empty()) {
        f.insert("release_status".into(), json!(st));
    }
    if let Some(r) = a.ratings.as_ref().and_then(|r| r.value).filter(|r| *r > 0.0) {
        f.insert("rating".into(), json!(palantarr_sdk::rounded(r, 1)));
    }
    let stats = a.statistics.as_ref();
    let track_files = stats.map_or(0, |s| s.track_file_count);
    if let Some(s) = stats {
        f.extend(s.counts());
    }
    Item {
        id: a.foreign_artist_id.clone(),
        media_type: MUSIC.into(),
        title: a.artist_name.clone(),
        subtitle: stats.map(|s| format!("{} albums · {} tracks", s.album_count, s.track_file_count)),
        overview: a.overview.clone().filter(|o| !o.trim().is_empty()),
        image: cover_of(&a.images, ALBUMS),
        link: artist_link(a, public_url),
        available: track_files > 0,
        content_rating: None,
        fields: f,
        external_ids: BTreeMap::from([(MUSICBRAINZ.into(), a.foreign_artist_id.clone())]),
        ..Default::default()
    }
}

fn to_calendar(al: &Album, start: NaiveDate, end: NaiveDate, public_url: Option<&str>) -> Option<CalendarEntry> {
    let at = al.release_date?;
    if !(start..=end).contains(&at.date_naive()) {
        return None;
    }
    let artist_name = al.artist.as_ref().map(|a| a.artist_name.clone());
    let link = al.artist.as_ref().and_then(|a| public_url.map(|base| format!("{base}/artist/{}", a.foreign_artist_id)));
    Some(CalendarEntry {
        id: format!("album:{}", al.id),
        media_type: MUSIC.into(),
        title: al.title.clone(),
        subtitle: artist_name,
        label: al.album_type.clone().unwrap_or_else(|| "Album release".into()),
        at,
        all_day: true,
        available: al.statistics.as_ref().is_some_and(|s| s.track_file_count > 0),
        image: cover_of(&al.images, ALBUMS),
        link,
        content_rating: None,
        ..Default::default()
    })
}

/// An artist's track files, named within its folder.
fn artist_files(folder: Option<&str>, files: &[ArrFile]) -> Vec<palantarr_sdk::ItemFile> {
    item_files(files, folder.as_slice(), |_| vec![])
}

impl Lidarr {
    async fn find_library_artist(
        &self,
        c: &Config,
        item_id: &str,
        external_ids: &BTreeMap<String, String>,
    ) -> Result<Option<Held>, PluginError> {
        let want_mb = external_ids.get(MUSICBRAINZ).map(|s| s.trim()).filter(|s| !s.is_empty());
        for mbid in std::iter::once(item_id).chain(want_mb) {
            if let Some(a) = self.library_artist(c, mbid).await? {
                return Ok(Some(Held { id: a.id, title: a.artist_name }));
            }
        }
        Ok(None)
    }

    /// `found` (from Lidarr's lookup) as the library has it, if it's there:
    /// a lookup answers an artist it has with none of its statistics.
    async fn as_held(&self, c: &Config, found: Artist) -> Result<Artist, PluginError> {
        if found.id <= 0 {
            return Ok(found);
        }
        Ok(self.library_artist(c, &found.foreign_artist_id).await?.unwrap_or(found))
    }

    /// The library's artist with this MusicBrainz id, asked of Lidarr by it.
    async fn library_artist(&self, c: &Config, mbid: &str) -> Result<Option<Artist>, PluginError> {
        // Lidarr refuses an id that isn't a UUID, and nothing in it has one.
        if !is_uuid(mbid) {
            return Ok(None);
        }
        let artists: Vec<Artist> = self.client(c).get_json("artist", &[("mbId", mbid.to_owned())]).await?;
        Ok(artists.into_iter().find(|a| a.id > 0 && a.foreign_artist_id.eq_ignore_ascii_case(mbid)))
    }
}

#[async_trait]
impl Datasets for Lidarr {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "artists" {
            return Err(PluginError::Unsupported);
        }
        let artists: Vec<Artist> = self.client(c).get_json("artist", &[]).await?;
        let rows = artists
            .iter()
            .map(|a| {
                let none = ArtistStats::default();
                let st = a.statistics.as_ref().unwrap_or(&none);
                let mut row = dataset_row(&a.artist_name, st.track_file_count > 0, st.size_on_disk);
                row.extend(st.counts());
                row.extend([
                    ("status".into(), json!(a.status.as_deref().unwrap_or("unknown"))),
                    ("genre".into(), json!(a.genres)),
                ]);
                row
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Requests for Lidarr {
    async fn request(&self, c: &Config, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        if item.media_type != MUSIC {
            return Ok(RequestOutcome {
                status: RequestStatus::Declined,
                message: Some("Lidarr only handles music".into()),
            });
        }
        if let Some(a) = self.library_artist(c, &item.item_id).await? {
            return Ok(RequestOutcome { status: a.status(), message: Some("Already in Lidarr".into()) });
        }
        let looked_up: Vec<Artist> =
            self.client(c).get_json("artist/lookup", &[("term", format!("lidarr:{}", item.item_id))]).await?;
        let Some(artist) = looked_up.into_iter().find(|a| a.foreign_artist_id == item.item_id) else {
            return Ok(RequestOutcome {
                status: RequestStatus::Declined,
                message: Some("Artist not found in Lidarr lookup".into()),
            });
        };
        let placement = self.client(c).placement(c.quality_profile.as_deref(), c.root_folder.as_deref()).await?;
        let m_profiles: Vec<Named> = self.client(c).get_json("metadataprofile", &[]).await?;
        let metadata_profile = pick("Lidarr", &m_profiles, c.metadata_profile.as_deref(), "metadata profile")?;
        self.client(c)
            .post_empty(
                "artist",
                &json!({
                    "foreignArtistId": artist.foreign_artist_id,
                    "artistName": artist.artist_name,
                    "qualityProfileId": placement.quality_profile,
                    "metadataProfileId": metadata_profile.id,
                    "rootFolderPath": placement.root_folder,
                    "monitored": true,
                    "addOptions": { "monitor": "all", "searchForMissingAlbums": true }
                }),
            )
            .await?;
        Ok(RequestOutcome { status: RequestStatus::Approved, message: Some("Added to Lidarr".into()) })
    }

    async fn request_status(&self, c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let artists: Vec<Artist> = self.client(c).get_json("artist", &[]).await?;
        Ok(items
            .into_iter()
            .filter_map(|item| {
                if item.media_type != MUSIC {
                    return None;
                }
                let a = artists.iter().find(|a| a.foreign_artist_id == item.item_id)?;
                Some(ItemStatus { status: a.status(), item, ..Default::default() })
            })
            .collect())
    }
}

#[async_trait]
impl Views for Lidarr {
    /// An artist's or album's artwork, by its path under `/MediaCover/`:
    /// `None` for another ref or one Lidarr hasn't.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        Ok(self.client(c).media_cover_file(reference, ALBUMS).await?)
    }

    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(MUSIC) {
            return Ok(vec![]);
        }
        let artists: Vec<Artist> = self.client(c).get_json("artist", &[]).await?;
        Ok(artists.iter().map(|a| to_item(a, c.up.public_url.as_deref())).collect())
    }

    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let albums: Vec<Album> = self
            .client(c)
            .get_json(
                "calendar",
                &[
                    ("start", format!("{}T00:00:00Z", q.start)),
                    ("end", format!("{}T23:59:59Z", q.end)),
                    ("includeArtist", "true".into()),
                ],
            )
            .await?;
        Ok(albums.iter().filter_map(|al| to_calendar(al, q.start, q.end, c.up.public_url.as_deref())).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let Some(typed) = q.typed_for(MUSIC) else { return Ok(vec![]) };
        let artists: Vec<Artist> = self.client(c).get_json("artist/lookup", &[("term", typed.to_owned())]).await?;
        let mut found = Vec::new();
        // One it has, as its library has it: the lookup's counts are zero.
        for a in artists.into_iter().take(30) {
            let a = self.as_held(c, a).await?;
            found.push(SearchResult { item: to_item(&a, c.up.public_url.as_deref()), in_library: a.id > 0 });
        }
        Ok(found)
    }

    /// An artist by its MusicBrainz id: one in the library as the library
    /// has it, with its track files.
    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        if media_type != MUSIC {
            return Ok(None);
        }
        let artists: Vec<Artist> =
            self.client(c).get_json("artist/lookup", &[("term", format!("lidarr:{id}"))]).await?;
        let Some(a) = artists.into_iter().find(|a| a.foreign_artist_id == id) else {
            return Ok(None);
        };
        let a = self.as_held(c, a).await?;
        let mut it = to_item(&a, c.up.public_url.as_deref());
        if a.id > 0 {
            let files: Vec<ArrFile> = self.client(c).get_json("trackfile", &[("artistId", a.id.to_string())]).await?;
            it.files = artist_files(a.path.as_deref(), &files);
        }
        Ok(Some(it))
    }
}

#[async_trait]
impl Arr for Lidarr {
    fn client<'a>(&'a self, c: &'a Config) -> ArrClient<'a> {
        ArrClient::v1(&self.http, &c.up.url, &c.up.key, "Lidarr")
    }

    fn holds(_: &Config) -> Library<'_> {
        ARTISTS
    }

    async fn held(
        &self,
        c: &Config,
        _media_type: &str,
        item_id: &str,
        external_ids: &BTreeMap<String, String>,
    ) -> Result<Option<Held>, PluginError> {
        self.find_library_artist(c, item_id, external_ids).await
    }

    fn search_again(held: &Held, _part: Option<&str>) -> (Value, String) {
        (json!({ "name": "ArtistSearch", "artistId": held.id }), "re-search".into())
    }
}

impl Configured for Lidarr {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Integration for Lidarr {
    fn manifest(&self) -> Manifest {
        let mut music = MediaType::new(MUSIC, "Music").icon(palantarr_sdk::icon::NOTES).browsed_by(Field::genre().id);
        music.fields = fields();
        Manifest {
            settings: settings(),
            datasets: vec![Dataset {
                id: "artists".into(),
                label: "Lidarr artists".into(),
                description: Some("All Lidarr artists with status, album count, missing tracks and disk usage.".into()),
                fields: [
                    dataset_fields("Artist").to_vec(),
                    vec![Field::status(), Field::genre()],
                    count_fields().to_vec(),
                ]
                .concat(),
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "lidarr-storage-by-artist".into(),
                    name: "Music storage by artist".into(),
                    description: Some("Disk usage per artist in Lidarr.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Size",
                            "source": "dataset:lidarr-integration:artists",
                            "metric": { "kind": "sum", "field": "size_bytes" },
                            "group_by": "title",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "lidarr-by-status".into(),
                    name: "Artists by status".into(),
                    description: Some("Continuing vs ended artists tracked in Lidarr.".into()),
                    spec: json!({
                        "render": "pie",
                        "series": [{
                            "label": "Artists",
                            "source": "dataset:lidarr-integration:artists",
                            "metric": { "kind": "count" },
                            "group_by": "status",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "lidarr-missing-tracks".into(),
                    name: "Missing tracks by artist".into(),
                    description: Some("Artists with missing tracks in Lidarr.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Missing tracks",
                            "source": "dataset:lidarr-integration:artists",
                            "metric": { "kind": "sum", "field": "missing_tracks" },
                            "group_by": "title",
                            "filters": [{ "field": "missing_tracks", "op": "gt", "value": "0" }]
                        }]
                    }),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating("Lidarr", "Lidarr adds your music artists to palantarr and lets you request new ones."),
                Doc::administering("Lidarr", "Your Lidarr artists and album releases, as music."),
            ],
            ..palantarr_arr_client::brokered::manifest("Lidarr", env!("CARGO_PKG_VERSION"), vec![music], &ARTISTS)
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Self::Config) -> CheckOutcome {
        palantarr_arr_client::brokered::checked(self, c, "upstream").await
    }
}

palantarr_sdk::lacks!(Lidarr: Artwork);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<palantarr_arr_client::integration::Managed<Lidarr>>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use palantarr_arr_client::integration::Managed;
    use palantarr_sdk::{integration::Brokered, testing::everyones_library};

    #[test]
    fn its_track_files_are_held_to_its_file_corpus() {
        palantarr_arr_client::testing::hold_cases(include_str!("../tests/files.json"), |c| {
            let files: Vec<ArrFile> = serde_json::from_value(c["track_files"].clone()).unwrap();
            artist_files(c["artist_path"].as_str(), &files)
        });
    }

    #[tokio::test]
    async fn an_artist_in_lidarr_lists_its_track_files_and_one_it_hasnt_none() {
        let url = palantarr_arr_client::testing::answering(vec![
            (
                "/api/v1/artist/lookup",
                json!([
                    { "id": 1, "foreignArtistId": "056e4f3e-d505-4dad-8ec1-d04f521cbb56", "artistName": "Daft Punk",
                      "path": "/music/Daft Punk" },
                    { "foreignArtistId": "a74b1b7f-71a5-4011-9441-d0b5e4122711", "artistName": "Radiohead" }
                ]),
            ),
            ("/api/v1/trackfile", json!([{ "id": 7, "path": "/music/Daft Punk/Discovery (2001)/01.flac", "size": 9 }])),
            (
                "/api/v1/artist",
                json!([{ "id": 1, "foreignArtistId": "056e4f3e-d505-4dad-8ec1-d04f521cbb56", "artistName": "Daft Punk",
                         "path": "/music/Daft Punk", "statistics": { "trackFileCount": 1, "trackCount": 108 } }]),
            ),
        ])
        .await;
        let cfg = Config {
            up: palantarr_sdk::runtime::Upstream { url, key: "k".into(), public_url: None },
            quality_profile: None,
            metadata_profile: None,
            root_folder: None,
        };
        let plugin = Managed(Lidarr::default());
        let held = plugin.item(&cfg, MUSIC, "056e4f3e-d505-4dad-8ec1-d04f521cbb56").await.unwrap().unwrap();
        assert_eq!((held.files[0].name.as_str(), held.files[0].size_bytes), ("Discovery (2001)/01.flac", Some(9)));
        assert!(held.available, "as the library has it, not as its lookup");
        let not_held = plugin.item(&cfg, MUSIC, "a74b1b7f-71a5-4011-9441-d0b5e4122711").await.unwrap().unwrap();
        assert!(not_held.files.is_empty());
    }

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = Managed(Lidarr::default());
        let m = p.manifest();
        assert!(m.problems().is_empty());
        assert!(p.doc_file("README.md").is_some());
    }

    /// A Lidarr with one artist, an album due, a download and a history;
    /// and the config that reaches it.
    async fn mock_lidarr() -> (palantarr_sdk::testing::Upstream, Config) {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.header("x-api-key") != Some("k1") {
                Answer::status(401)
            } else if asked.is("GET", "/api/v1/system/status") {
                Answer::json(json!({"version":"2.8.0"}))
            } else if asked.is("GET", "/api/v1/health") {
                Answer::json(json!([]))
            } else if asked.is("GET", "/api/v1/artist/lookup") {
                Answer::json(json!([{"id":0,"foreignArtistId":"a74b1b7f-71a5-4011-9441-d0b5e4122711","artistName":"Radiohead","status":"continuing","genres":["Rock"]}]))
            } else if asked.is("POST", "/api/v1/command") {
                Answer::json(json!({})).with_status(201)
            } else if asked.is("DELETE", "/api/v1/artist/1") {
                Answer::status(200)
            } else if asked.is("POST", "/api/v1/artist") {
                Answer::json(json!({"id":2,"foreignArtistId":"a74b1b7f-71a5-4011-9441-d0b5e4122711","artistName":"Radiohead"})).with_status(201)
            } else if asked.is("GET", "/api/v1/artist") {
                Answer::json(json!([{"id":1,"foreignArtistId":"056e4f3e-d505-4dad-8ec1-d04f521cbb56","artistName":"Daft Punk","status":"ended","genres":["Electronic"],"statistics":{"albumCount":4,"trackFileCount":50,"trackCount":55,"sizeOnDisk":1073741824}}]))
            } else if asked.is("GET", "/api/v1/calendar") {
                Answer::json(json!([{"id":10,"title":"Random Access Memories","releaseDate":"2026-11-15T00:00:00Z","albumType":"Album","artist":{"artistName":"Daft Punk","foreignArtistId":"056e4f3e-d505-4dad-8ec1-d04f521cbb56"},"statistics":{"trackFileCount":13}}]))
            } else if asked.is("GET", "/api/v1/qualityprofile")
                || asked.is("GET", "/api/v1/metadataprofile")
            {
                Answer::json(json!([{"id":1,"name":"Standard"}]))
            } else if asked.is("GET", "/api/v1/rootfolder") {
                Answer::json(json!([{"id":1,"path":"/music"}]))
            } else if asked.is("GET", "/api/v1/queue") {
                Answer::json(json!({"records":[{
                    "id": 31,
                    "title": "Daft Punk - Discovery (FLAC)",
                    "status": "downloading",
                    "trackedDownloadStatus": "ok",
                    "trackedDownloadState": "downloading",
                    "size": 400.0,
                    "sizeleft": 100.0,
                    "timeleft": "00:02:00",
                    "protocol": "torrent",
                    "downloadClient": "qBittorrent"
                }]}))
            } else if asked.is("GET", "/api/v1/history") {
                Answer::json(json!({"records":[
                    {
                        "id": 301,
                        "sourceTitle": "Daft Punk - Discovery (FLAC)",
                        "eventType": "trackFileImported",
                        "date": "2026-11-26T02:00:00Z",
                        "quality": {"quality": {"name": "FLAC"}}
                    },
                    {
                        "id": 302,
                        "sourceTitle": "Radiohead - OK Computer",
                        "eventType": "grabbed",
                        "date": "2026-11-26T01:00:00Z",
                        "data": {"indexer": "RED"}
                    },
                    {
                        "id": 303,
                        "sourceTitle": "Bad.Rip",
                        "eventType": "downloadFailed",
                        "date": "2026-11-25T22:00:00Z",
                        "data": {"reason": "Missing tracks"}
                    },
                    {
                        "id": 304,
                        "sourceTitle": "Old.Track",
                        "eventType": "trackFileDeleted",
                        "date": "2026-11-25T21:00:00Z"
                    }
                ]}))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        let cfg = Config {
            up: palantarr_sdk::runtime::Upstream {
                url,
                key: "k1".into(),
                public_url: Some("https://lidarr.example".into()),
            },
            quality_profile: None,
            metadata_profile: None,
            root_folder: None,
        };
        (up, cfg)
    }

    #[tokio::test]
    async fn lidarr_checks_library_calendar_requests_and_dataset() {
        let (_up, cfg) = mock_lidarr().await;
        let plugin = Managed(Lidarr::default());
        assert!(plugin.client(&cfg).check_system_status().await.ok);
        assert!(plugin.client(&cfg).check_health().await.ok);
        let (_, _) =
            palantarr_sdk::testing::one_of_each(&plugin, &cfg, "music", CalendarQuery::month(2026, 11).unwrap()).await;
        let req = plugin.request(&cfg, ItemRef::new("music", "a74b1b7f-71a5-4011-9441-d0b5e4122711")).await.unwrap();
        assert_eq!(req.status, RequestStatus::Approved);
        let ds = plugin.dataset(&cfg, "artists").await.unwrap();
        assert_eq!(ds.rows[0]["missing_tracks"], 5);
        assert_eq!((&ds.rows[0]["size_bytes"], &ds.rows[0]["available"]), (&json!(1073741824), &json!("yes")));
    }

    #[tokio::test]
    async fn the_queue_is_lidarrs_downloads() {
        let (_up, cfg) = mock_lidarr().await;
        let plugin = Managed(Lidarr::default());
        let q = plugin.capability(&cfg, "queue", json!({})).await.unwrap();
        let q_items = q["items"].as_array().unwrap();
        assert_eq!(q_items.len(), 1);
        assert_eq!(q_items[0]["media_type"], "music");
        assert_eq!(q_items[0]["status"], "downloading");
        assert_eq!(q_items[0]["progress"], 75.0);
        assert_eq!(q_items[0]["eta_secs"], 120);
        assert!(
            plugin.capability(&cfg, "queue", json!({"media_type": "movie"})).await.unwrap()["items"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn the_history_is_lidarrs_events_by_kind() {
        let (_up, cfg) = mock_lidarr().await;
        let plugin = Managed(Lidarr::default());
        let h = plugin.capability(&cfg, "history", json!({})).await.unwrap();
        let h_items = h["items"].as_array().unwrap();
        assert_eq!(h_items.len(), 4);
        assert_eq!(h_items[0]["event_type"], "imported");
        assert_eq!(h_items[0]["quality"], "FLAC");
        assert_eq!(h_items[1]["event_type"], "grabbed");
        assert_eq!(h_items[2]["event_type"], "failed");
        assert_eq!(h_items[2]["details"], "Missing tracks");
        assert_eq!(h_items[3]["event_type"], "deleted");

        let h_imp = plugin.capability(&cfg, "history", json!({"event_type": "imported"})).await.unwrap();
        assert_eq!(h_imp["items"].as_array().unwrap().len(), 1);
        assert!(matches!(
            plugin.capability(&cfg, "history", json!({"event_type": "unknown"})).await,
            Err(PluginError::BadRequest(_))
        ));
    }

    #[tokio::test]
    async fn problem_reports_search_and_removal_deletes_files() {
        let (_up, cfg) = mock_lidarr().await;
        let plugin = Managed(Lidarr::default());
        let pr = plugin
            .capability(&cfg, "problem.report", json!({"media_type": "music", "item_id": "056e4f3e-d505-4dad-8ec1-d04f521cbb56", "message": "Skip in track 3"}))
            .await
            .unwrap();
        assert_eq!(pr["handled"], true);
        assert_eq!(pr["action"], "search_triggered");

        let pr_other = plugin
            .capability(&cfg, "problem.report",
                json!({"plugin": "radarr-integration", "media_type": "music", "item_id": "056e4f3e-d505-4dad-8ec1-d04f521cbb56", "message": "x"}),
            )
            .await
            .unwrap();
        assert_eq!(pr_other["handled"], false);

        assert!(matches!(
            plugin
                .capability(
                    &cfg,
                    "media.remove",
                    json!({"plugin": "other", "media_type": "music", "item_id": "056e4f3e-d505-4dad-8ec1-d04f521cbb56"})
                )
                .await,
            Err(PluginError::Unsupported)
        ));
        let rem = plugin
            .capability(
                &cfg,
                "media.remove",
                json!({"media_type": "music", "item_id": "056e4f3e-d505-4dad-8ec1-d04f521cbb56", "delete_files": true}),
            )
            .await
            .unwrap();
        assert_eq!(rem["deleted_files"], true);
        assert!(rem["message"].as_str().unwrap().contains("Daft Punk"));
    }

    #[tokio::test]
    async fn lidarrs_own_artwork_is_streamed_through_the_plugin_with_its_key() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.header("x-api-key") != Some("k") {
                Answer::status(401)
            } else if asked.path == "/MediaCover/1/poster.jpg" {
                Answer::text("image/jpeg", "POSTER").with_header("etag", "\"p1\"")
            } else if asked.path == "/MediaCover/Albums/4/cover.jpg" {
                Answer::text("image/jpeg", "COVER")
            } else if asked.path == "/api/v1/artist" {
                Answer::json(json!([
                    {"id":1,"foreignArtistId":"a","artistName":"Held","images":[
                        {"coverType":"poster","url":"/MediaCover/1/poster.jpg?lastWrite=1","remoteUrl":"/config/MediaCover/1/poster.jpg"}
                    ]},
                    {"id":2,"foreignArtistId":"b","artistName":"Found","images":[
                        {"coverType":"poster","url":"/MediaCoverProxy/x/y.jpg","remoteUrl":"https://img.example/b.jpg"}
                    ]}
                ]))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let plugin = Managed(Lidarr::default());
        let cfg = Config {
            up: palantarr_sdk::runtime::Upstream { url: up.url().into(), key: "k".into(), public_url: None },
            quality_profile: None,
            metadata_profile: None,
            root_folder: None,
        };
        let lib = everyones_library(&plugin.manifest(), || plugin.library(&cfg, LibraryQuery::default())).await;
        assert_eq!(lib[0].image.as_deref(), Some("plugin-image:1/poster.jpg"));
        assert_eq!(lib[1].image, None, "where Lidarr found it is another's to give");

        let img = plugin.image(&cfg, "1/poster.jpg", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/jpeg", b"POSTER".as_slice()));
        assert_eq!(img.etag.as_deref(), Some("\"p1\""));
        assert_eq!(plugin.image(&cfg, "Albums/4/cover.jpg", ImageSize::Card).await.unwrap().unwrap().body, b"COVER");
        assert!(plugin.image(&cfg, "1/fanart.jpg", ImageSize::Card).await.unwrap().is_none(), "none upstream");
        for bad in ["../1/poster.jpg", "1/../poster.jpg", "x/poster.jpg", "1/poster.exe", "Albums/4/a/cover.jpg"] {
            assert!(plugin.image(&cfg, bad, ImageSize::Card).await.unwrap().is_none(), "{bad}");
        }
    }
}

/// Held to what a real Lidarr answers: the cases and recorded answers in
/// `tests/upstream` (see `palantarr_corpus`;
/// `tools/record-upstream.sh lidarr` records them again).
#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;
    use palantarr_arr_client::integration::Managed;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_lidarr_answers() {
        let up = Upstream::start(DIR).await;
        let c = Config {
            up: palantarr_sdk::runtime::Upstream {
                url: up.url().into(),
                key: up.secret().into(),
                public_url: Some("https://lidarr.example".into()),
            },
            quality_profile: None,
            metadata_profile: None,
            root_folder: None,
        };
        let l = Managed(Lidarr::default());
        up.hold(async |case| palantarr_corpus::answered(&l, &c, case).await).await;
    }
}
