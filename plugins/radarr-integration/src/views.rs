//! The calendar, library, search and item views, and artwork: Radarr's
//! films as palantarr's items and entries.

use chrono::NaiveDate;
use palantarr_arr_client::prelude::*;
use palantarr_ratings::min_age;

use crate::{Config, MOVIE, Radarr, upstream::Movie};

impl Radarr {
    /// The library's film with this TMDB id. Radarr's lookup by TMDB id
    /// doesn't say whether it has the film (no `id`, no `hasFile`).
    pub(crate) async fn library_movie(&self, c: &Config, tmdb_id: i64) -> Result<Option<Movie>, PluginError> {
        let movies: Vec<Movie> = self.client(c).get_json("movie", &[("tmdbId", tmdb_id.to_string())]).await?;
        Ok(movies.into_iter().find(|m| m.id > 0 && m.tmdb_id == tmdb_id))
    }
}

#[async_trait]
impl Artwork for Radarr {
    async fn artwork_resolve(&self, c: &Config, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(artwork_in::<Movie>(&self.client(c), "movie", MOVIE, &req).await?)
    }
}

#[async_trait]
impl Views for Radarr {
    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let movies: Vec<Movie> = self
            .client(c)
            .get_json(
                "calendar",
                &[("start", q.start.to_string()), ("end", q.end.to_string()), ("unmonitored", "false".into())],
            )
            .await?;
        Ok(c.variant.dated_all(movies.iter().flat_map(|m| entries(m, q.start, q.end, c.up.public_url.as_deref()))))
    }

    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(MOVIE) {
            return Ok(vec![]);
        }
        let movies: Vec<Movie> = self.client(c).get_json("movie", &[]).await?;
        Ok(movies.iter().map(|m| c.variant.tagged(item(m, c.up.public_url.as_deref()))).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        if !q.wants_media(MOVIE) {
            return Ok(vec![]);
        }
        let movies: Vec<Movie> = self.client(c).get_json("movie/lookup", &[("term", q.q.clone())]).await?;
        Ok(movies
            .iter()
            .filter(|m| m.tmdb_id > 0)
            .map(|m| SearchResult {
                item: c.variant.tagged(item(m, c.up.public_url.as_deref())),
                in_library: m.in_library(),
            })
            .collect())
    }

    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let Ok(tmdb_id) = Self::tmdb_id(&ItemRef::new(media_type, id)) else {
            return Ok(None);
        };
        if let Some(m) = self.library_movie(c, tmdb_id).await? {
            return Ok(Some(c.variant.tagged(item(&m, c.up.public_url.as_deref()))));
        }
        let found: Value = self.client(c).get_json("movie/lookup/tmdb", &[("tmdbId", tmdb_id.to_string())]).await?;
        Ok(serde_json::from_value::<Movie>(found).ok().map(|m| c.variant.tagged(item(&m, c.up.public_url.as_deref()))))
    }
}

pub(crate) fn fields() -> Vec<Field> {
    palantarr_arr_client::declared_fields([
        Field::runtime(),
        Field::release_status(),
        Field::studio(),
        Field::collection(),
        Field::new("certification", "Certification", FieldKind::Enum),
    ])
}

fn item(m: &Movie, public_url: Option<&str>) -> Item {
    let rating = m.ratings.tmdb.as_ref().or(m.ratings.imdb.as_ref()).map(|r| r.value);
    let texts = [("release_status", &m.status), ("certification", &m.certification)];
    let mut fields = item_fields(m.year, &m.genres, rating, &texts);
    let collection = m.collection.as_ref().and_then(|c| c.title.as_deref());
    put_tags(&mut fields, &[("studio", m.studio.as_deref()), ("collection", collection)]);
    if m.runtime > 0 {
        fields.insert("runtime".into(), json!(m.runtime));
    }
    let certification = m.certification.as_deref().filter(|c| !c.trim().is_empty());
    // A film's one file is this Radarr's variant, on hand.
    let files = m.movie_file.iter().filter(|_| m.has_file).filter_map(|f| f.file.item_file(&[])).collect();
    Item {
        content_rating: palantarr_sdk::ContentRating::of(
            certification.map(str::to_owned),
            certification.and_then(min_age),
        ),
        id: m.tmdb_id.to_string(),
        media_type: MOVIE.into(),
        title: m.title.clone(),
        subtitle: m.year.filter(|y| *y > 0).map(|y| y.to_string()),
        overview: m.overview.clone().filter(|o| !o.is_empty()),
        image: m.poster(),
        link: m.link(public_url),
        available: m.has_file,
        fields,
        external_ids: m.external_ids(),
        aliases: m.aliases(),
        files,
        ..Default::default()
    }
}

/// A film's dated events within `[start, end]`. Radarr's calendar returns a
/// film if any of its dates falls in the range, so each is checked.
fn entries(movie: &Movie, start: NaiveDate, end: NaiveDate, public_url: Option<&str>) -> Vec<CalendarEntry> {
    let image = movie.poster();
    let link = movie.link(public_url);
    let external_ids = movie.external_ids();
    [
        ("cinema", "In cinemas", movie.in_cinemas),
        ("digital", "Digital release", movie.digital_release),
        ("physical", "Physical release", movie.physical_release),
    ]
    .into_iter()
    .filter_map(|(kind, label, at)| {
        let at = at?;
        (start..=end).contains(&at.date_naive()).then(|| CalendarEntry {
            content_rating: palantarr_sdk::ContentRating::of(
                movie.certification.clone().filter(|c| !c.trim().is_empty()),
                movie.certification.as_deref().and_then(min_age),
            ),
            id: format!("{}:{kind}", movie.id),
            media_type: MOVIE.into(),
            title: movie.title.clone(),
            subtitle: movie.year.map(|y| y.to_string()),
            label: label.into(),
            at,
            all_day: true,
            available: movie.has_file,
            image: image.clone(),
            link: link.clone(),
            external_ids: external_ids.clone(),
        })
    })
    .collect()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::collections::BTreeMap;

    use palantarr_sdk::{ArtworkRole, RequestStatus, integration::Integration as _, testing::everyones_library};

    use super::*;
    use crate::tests::{config, movie};
    use palantarr_arr_client::integration::Managed;

    #[test]
    fn certifications_become_ages() {
        for (code, age) in [
            ("G", Some(0)),
            ("PG", Some(8)),
            ("PG-13", Some(13)),
            ("R", Some(17)),
            ("NC-17", Some(18)),
            ("12A", Some(12)),
            ("15", Some(15)),
            ("FSK 16", Some(16)),
            ("MA15+", Some(15)),
            ("R18+", Some(18)),
            ("NR", None),
            ("Banned", None),
            ("", None),
        ] {
            assert_eq!(min_age(code), age, "{code}");
        }
    }

    #[test]
    fn only_dates_in_range_become_entries() {
        let m = movie(json!({
            "id": 7, "title": "A Film", "year": 2026, "titleSlug": "a-film-2026", "hasFile": false,
            "inCinemas": "2026-10-01T00:00:00Z",
            "digitalRelease": "2026-12-10T00:00:00Z",
            "images": [{"coverType": "poster", "remoteUrl": "https://img/p.jpg"}]
        }));
        let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        let e = entries(&m, d(12, 1), d(12, 31), Some("https://radarr.example"));
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].id, "7:digital");
        assert_eq!(e[0].subtitle.as_deref(), Some("2026"));
        assert_eq!(e[0].image.as_deref(), Some("plugin-image:7/poster"));
        assert_eq!(e[0].link.as_deref(), Some("https://radarr.example/movie/a-film-2026"));
    }

    #[test]
    fn a_library_film_maps_to_an_item_with_its_fields() {
        let m = movie(json!({
            "id": 7, "tmdbId": 603, "title": "The Matrix", "year": 1999, "titleSlug": "the-matrix-603",
            "overview": "A hacker learns the truth.", "hasFile": true,
            "genres": ["Action", "Science Fiction"], "runtime": 136, "status": "released",
            "studio": "Warner Bros.", "certification": "R",
            "ratings": {"imdb": {"value": 8.7}, "tmdb": {"value": 8.216}},
            "images": [{"coverType": "poster", "remoteUrl": "https://img/p.jpg"}]
        }));
        let i = item(&m, Some("https://radarr.example"));
        assert_eq!(i.id, "603");
        assert!(i.available);
        assert_eq!(i.link.as_deref(), Some("https://radarr.example/movie/the-matrix-603"));
        assert_eq!(i.fields["rating"], 8.2);
        assert_eq!(i.fields["genre"], json!(["Action", "Science Fiction"]));
        assert_eq!(i.fields["runtime"], 136);
        assert_eq!(i.fields["release_status"], "released", "not the native films' owned or wanted");
        let declared: Vec<String> = fields().into_iter().map(|f| f.id).collect();
        assert!(i.fields.keys().all(|k| declared.contains(k)));
    }

    #[test]
    fn a_lookup_film_is_not_in_the_library_and_has_no_link() {
        let m = movie(json!({"tmdbId": 11, "title": "New", "year": 0, "titleSlug": "new-11"}));
        assert!(!m.in_library());
        assert_eq!(m.status(), RequestStatus::Requested);
        let i = item(&m, Some("https://radarr.example"));
        assert!(i.link.is_none() && i.subtitle.is_none() && !i.fields.contains_key("year"));
        let found = movie(json!({"tmdbId": 11, "title": "New", "titleSlug": "new-11",
            "images": [{"coverType": "poster", "remoteUrl": "https://img/p.jpg"}]}));
        assert_eq!(item(&found, None).image, None, "where Radarr found it is another's to give");
    }

    #[tokio::test]
    async fn artwork_resolve_and_mediacover_image_proxy_work() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.is("GET", "/api/v3/movie") {
                Answer::text(
                    "application/json",
                    r#"[{"id":7,"tmdbId":603,"imdbId":"tt0133093","title":"The Matrix","originalTitle":"The Matrix","alternateTitles":[{"title":"Matrix"}],"hasFile":true,"images":[{"coverType":"poster"},{"coverType":"fanart"}]}]"#,
                )
            } else if asked.is("GET", "/MediaCover/7/poster-250.jpg") {
                Answer::text("image/jpeg", "thumb-bytes")
                    .with_header("ETag", "\"radarr-7\"")
                    .with_header("Cache-Control", "max-age=300")
            } else if asked.is("GET", "/MediaCover/7/fanart.jpg") {
                Answer::text("image/jpeg", "fanart-full")
            } else {
                Answer::status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = Managed(Radarr::default());
        let cfg = config(&url);
        let resolved = plugin
            .artwork_resolve(
                &cfg,
                ArtworkResolveRequest {
                    items: vec![
                        palantarr_sdk::ArtworkLookup {
                            media_type: "movie".into(),
                            external_ids: BTreeMap::from([("imdb".into(), "tt0133093".into())]),
                            roles: vec![ArtworkRole::Cover, ArtworkRole::Backdrop],
                            ..Default::default()
                        },
                        palantarr_sdk::ArtworkLookup {
                            media_type: "movie".into(),
                            external_ids: BTreeMap::from([("tmdb".into(), "1".into())]),
                            roles: vec![ArtworkRole::Cover],
                            ..Default::default()
                        },
                    ],
                },
            )
            .await
            .unwrap();
        assert_eq!(resolved[0].roles.get(&ArtworkRole::Cover).map(String::as_str), Some("7/poster"));
        assert_eq!(resolved[0].roles.get(&ArtworkRole::Backdrop).map(String::as_str), Some("7/fanart"));
        assert!(resolved[1].roles.is_empty());

        let thumb = plugin.image(&cfg, "7/poster", ImageSize::Thumb).await.unwrap().unwrap();
        assert_eq!(thumb.content_type, "image/jpeg");
        assert_eq!(thumb.body, b"thumb-bytes");
        assert_eq!(thumb.etag.as_deref(), Some("\"radarr-7\""));
        assert_eq!(thumb.cache_control.as_deref(), Some("max-age=300"));

        let full = plugin.image(&cfg, "7/fanart", ImageSize::Full).await.unwrap().unwrap();
        assert_eq!(full.body, b"fanart-full");

        // Invalid refs & 404s return None cleanly.
        assert!(plugin.image(&cfg, "../etc/passwd", ImageSize::Card).await.unwrap().is_none());
        assert!(plugin.image(&cfg, "999/poster", ImageSize::Thumb).await.unwrap().is_none());

        // A ref naming a variant is served only by the Radarr holding it.
        assert!(matches!(plugin.image(&cfg, "v/4k/7/poster", ImageSize::Thumb).await, Err(PluginError::BadRequest(_))));
        let four_k = Config { variant: Variant::new("Radarr", Some("4k")), ..cfg };
        let thumb = plugin.image(&four_k, "v/4k/7/poster", ImageSize::Thumb).await.unwrap().unwrap();
        assert_eq!(thumb.body, b"thumb-bytes");
    }

    #[tokio::test]
    async fn a_films_file_says_the_release_it_came_from_where_radarr_knows_it() {
        let url = palantarr_arr_client::testing::answering(vec![(
            "/api/v3/movie",
            json!([
                { "id": 7, "tmdbId": 603, "title": "The Matrix", "year": 1999, "hasFile": true,
                  "movieFile": { "relativePath": "The Matrix (1999)/The.Matrix.1999.1080p.mkv", "size": 900,
                                 "sceneName": "The.Matrix.1999.1080p.BluRay.x264-GRP", "releaseGroup": "GRP",
                                 "dateAdded": "2026-12-01T11:00:00Z",
                                 "quality": { "quality": { "name": "Bluray-1080p", "resolution": 1080 } } } },
                { "id": 8, "tmdbId": 10331, "title": "Night of the Living Dead", "year": 1968, "hasFile": true,
                  "movieFile": { "relativePath": "Night of the Living Dead (1968)/Night.mkv", "size": 700 } },
                { "id": 9, "tmdbId": 550, "title": "Fight Club", "year": 1999, "hasFile": false }
            ]),
        )])
        .await;
        let (plugin, c) = (Managed(Radarr::default()), config(&url));
        let items = everyones_library(&plugin.manifest(), || plugin.library(&c, LibraryQuery::default())).await;
        let file = &items[0].files[0];
        assert_eq!((file.name.as_str(), file.size_bytes), ("The Matrix (1999)/The.Matrix.1999.1080p.mkv", Some(900)));
        let from = file.release.as_ref().unwrap();
        assert_eq!(from.name, "The.Matrix.1999.1080p.BluRay.x264-GRP");
        assert_eq!(
            (from.quality.as_deref(), from.imported_at.as_deref()),
            (Some("Bluray-1080p"), Some("2026-12-01T11:00:00Z"))
        );
        assert_eq!((from.indexer.as_ref(), from.grabbed_at.as_ref()), (None, None), "not on the file: its history's");
        // A file Radarr doesn't know the release of; a film with none.
        assert_eq!(items[1].files[0].release, None);
        assert!(items[2].files.is_empty());
    }

    #[tokio::test]
    async fn a_configured_variant_tags_its_library_films() {
        let url = palantarr_arr_client::testing::answering(vec![(
            "/api/v3/movie",
            json!([{ "id": 7, "tmdbId": 603, "title": "The Matrix", "year": 1999, "hasFile": true,
                     "images": [{ "coverType": "poster" }],
                     "movieFile": { "relativePath": "The Matrix (1999)/The.Matrix.1999.2160p.mkv" } },
                   { "id": 8, "tmdbId": 550, "title": "Fight Club", "year": 1999, "hasFile": false }]),
        )])
        .await;
        let plugin = Managed(Radarr::default());
        let four_k = Config { variant: Variant::new("Radarr", Some("4k")), ..config(&url) };
        let items = plugin.library(&four_k, LibraryQuery::default()).await.unwrap();
        assert_eq!(items.len(), 2);
        // One without a file has the variant, not on hand.
        assert_eq!(items[1].variants, ["4k"]);
        assert!(items[1].available_variants.is_empty());
        // The same id and art as any Radarr's: the plugin id tells the copies apart.
        assert_eq!((items[0].id.as_str(), items[0].image.as_deref()), ("603", Some("plugin-image:7/poster")));
        assert_eq!(items[0].variants, ["4k"]);
        assert_eq!(items[0].fields["variant"], "4k");
        assert_eq!(items[0].subtitle.as_deref(), Some("1999 · 4k"));
        // Its file is that variant, which is on hand.
        assert_eq!(items[0].available_variants, ["4k"]);
        assert_eq!(items[0].files[0].variant.as_deref(), Some("4k"));

        // Without one, nothing is tagged.
        let items = plugin.library(&config(&url), LibraryQuery::default()).await.unwrap();
        assert!(items[0].variants.is_empty() && !items[0].fields.contains_key("variant"));
        assert!(items[0].available_variants.is_empty() && items[0].files[0].variant.is_none());
        assert_eq!(items[0].subtitle.as_deref(), Some("1999"));
    }
}
