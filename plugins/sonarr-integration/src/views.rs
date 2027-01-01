//! The calendar, library, search and item views, and artwork: Sonarr's
//! series and episodes as palantarr's items and entries.

use chrono::NaiveDate;
use palantarr_arr_client::files::{ArrFile, item_files};
use palantarr_arr_client::prelude::*;
use palantarr_ratings::min_age;
use palantarr_sdk::TitleAlias;
use palantarr_titles::episode::episode_id;

use crate::{
    Config, SERIES, Sonarr,
    upstream::{Episode, Series},
};

#[async_trait]
impl Artwork for Sonarr {
    async fn artwork_resolve(&self, c: &Config, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(artwork_in::<Series>(&self.client(c), "series", SERIES, &req).await?)
    }
}

#[async_trait]
impl Views for Sonarr {
    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let episodes: Vec<Episode> = self
            .client(c)
            .get_json(
                "calendar",
                &[
                    ("start", q.start.to_string()),
                    // Sonarr's end is exclusive at midnight: take the whole last day.
                    ("end", (q.end + chrono::Days::new(1)).to_string()),
                    ("includeSeries", "true".into()),
                    ("unmonitored", "false".into()),
                ],
            )
            .await?;
        Ok(c.variant.dated_all(episodes.iter().filter_map(|e| entry(e, q.start, q.end, c.up.public_url.as_deref()))))
    }

    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(SERIES) {
            return Ok(vec![]);
        }
        let series: Vec<Series> = self.client(c).get_json("series", &[]).await?;
        Ok(series.iter().map(|s| c.variant.tagged(item(s, c.up.public_url.as_deref()))).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        if !q.wants_media(SERIES) {
            return Ok(vec![]);
        }
        let series: Vec<Series> = self.client(c).get_json("series/lookup", &[("term", q.q.clone())]).await?;
        let mut found = Vec::new();
        // One it has, as its library has it: the lookup's counts are zero.
        for s in series.into_iter().filter(|s| s.tvdb_id > 0) {
            let s = self.as_held(c, s).await?;
            let it = c.variant.tagged(item(&s, c.up.public_url.as_deref()));
            found.push(SearchResult { item: it, in_library: s.in_library() });
        }
        Ok(found)
    }

    /// A series by its TVDB id: one in the library as the library has it,
    /// with its episodes, in its seasons, and their files.
    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let Ok(tvdb_id) = Self::tvdb_id(&ItemRef::new(media_type, id)) else {
            return Ok(None);
        };
        let found: Vec<Series> =
            self.client(c).get_json("series/lookup", &[("term", format!("tvdb:{tvdb_id}"))]).await?;
        let Some(s) = found.into_iter().find(|s| s.tvdb_id == tvdb_id) else {
            return Ok(None);
        };
        let s = self.as_held(c, s).await?;
        let mut it = item(&s, c.up.public_url.as_deref());
        if s.in_library() {
            let q = [("seriesId", s.id.to_string())];
            let episodes: Vec<Episode> = self.client(c).get_json("episode", &q).await?;
            let files: Vec<ArrFile> = self.client(c).get_json("episodefile", &q).await?;
            it.parts = s.parts(&episodes);
            it.files = series_files(&episodes, &files);
        }
        Ok(Some(c.variant.tagged(it)))
    }
}

pub(crate) fn fields() -> Vec<Field> {
    palantarr_arr_client::declared_fields(
        [Field::studio(), Field::release_status(), Field::new("certification", "Certification", FieldKind::Enum)]
            .into_iter()
            .chain(palantarr_titles::episode::count_fields()),
    )
}

fn item(s: &Series, public_url: Option<&str>) -> Item {
    let texts = [("release_status", &s.status), ("certification", &s.certification)];
    let mut fields = item_fields(s.year, &s.genres, s.ratings.as_ref().map(|r| r.value), &texts);
    put_tags(&mut fields, &[("studio", s.network.as_deref())]);
    if s.in_library() {
        fields.extend(s.statistics.counts().fields());
    } else if s.statistics.season_count > 0 {
        fields.insert("seasons".into(), json!(s.statistics.season_count));
    }
    let certification = s.certification.as_deref().filter(|c| !c.trim().is_empty());
    let aliases: Vec<TitleAlias> = s
        .alternate_titles
        .iter()
        .map(|a| a.title.trim())
        .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case(&s.title))
        .map(TitleAlias::new)
        .collect();
    Item {
        content_rating: palantarr_sdk::ContentRating::of(
            certification.map(str::to_owned),
            certification.and_then(min_age),
        ),
        id: s.tvdb_id.to_string(),
        media_type: SERIES.into(),
        title: s.title.clone(),
        subtitle: s.year.filter(|y| *y > 0).map(|y| y.to_string()),
        overview: s.overview.clone().filter(|o| !o.is_empty()),
        image: s.poster(),
        link: s.link(public_url),
        available: s.available(),
        fields,
        external_ids: s.external_ids(),
        aliases,
        parts: s.parts(&[]),
        ..Default::default()
    }
}

/// A series' episode files, each holding the episodes it's the file of
/// (`s1e3`, as its parts are named).
fn series_files(episodes: &[Episode], files: &[ArrFile]) -> Vec<palantarr_sdk::ItemFile> {
    item_files(files, &[], |f| {
        episodes
            .iter()
            .filter(|e| f.id > 0 && e.episode_file_id == f.id)
            .filter_map(Episode::numbers)
            .map(|(season, number)| episode_id(season, number))
            .collect()
    })
}

/// An episode as a calendar entry, if it airs within `[start, end]`.
fn entry(e: &Episode, start: NaiveDate, end: NaiveDate, public_url: Option<&str>) -> Option<CalendarEntry> {
    let at = e.air_date_utc?;
    let series = e.series.as_ref()?;
    if !(start..=end).contains(&at.date_naive()) {
        return None;
    }
    let number = format!("S{:02}E{:02}", e.season_number, e.episode_number);
    let label = match (e.season_number, e.episode_number) {
        (1, 1) => "Series premiere",
        (_, 1) => "Season premiere",
        _ => "Airs",
    };
    let certification = series.certification.as_deref().filter(|c| !c.trim().is_empty());
    Some(CalendarEntry {
        content_rating: palantarr_sdk::ContentRating::of(
            certification.map(str::to_owned),
            certification.and_then(min_age),
        ),
        id: e.id.to_string(),
        media_type: SERIES.into(),
        title: series.title.clone(),
        subtitle: Some(match e.title.as_deref().filter(|t| !t.is_empty()) {
            Some(t) => format!("{number} · {t}"),
            None => number,
        }),
        label: label.into(),
        at,
        all_day: false,
        available: e.has_file,
        image: series.poster(),
        link: series.link(public_url),
        external_ids: series.external_ids(),
    })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::collections::BTreeMap;

    use palantarr_sdk::{ArtworkRole, RequestStatus, integration::Integration as _, testing::everyones_library};

    use super::*;
    use crate::tests::{library_series, series};
    use palantarr_arr_client::integration::Managed;

    #[test]
    fn certifications_become_ages() {
        for (code, age) in [
            ("TV-Y", Some(0)),
            ("TV-Y7", Some(7)),
            ("TV-G", Some(0)),
            ("TV-PG", Some(8)),
            ("TV-14", Some(14)),
            ("TV-MA", Some(17)),
            ("PG-13", Some(13)),
            ("16", Some(16)),
            ("NR", None),
            ("", None),
        ] {
            assert_eq!(min_age(code), age, "{code}");
        }
    }

    #[test]
    fn a_library_series_maps_to_an_item_with_its_fields() {
        let s = series(library_series());
        let i = item(&s, Some("https://sonarr.example"));
        assert_eq!(i.id, "81189");
        assert!(i.available);
        assert_eq!(i.link.as_deref(), Some("https://sonarr.example/series/breaking-bad"));
        assert_eq!(i.fields["rating"], 9.5);
        assert_eq!(i.fields["studio"], json!(["AMC"]), "its network, a tag");
        assert_eq!(i.fields["genre"], json!(["Crime", "Drama"]));
        assert_eq!(i.fields["release_status"], "ended", "not the native series' own status");
        assert_eq!(i.fields["seasons"], 5);
        assert_eq!((&i.fields["episodes_have"], &i.fields["missing_episodes"]), (&json!(40), &json!(22)));
        let declared: Vec<String> = fields().into_iter().map(|f| f.id).collect();
        assert!(i.fields.keys().all(|k| declared.contains(k)));
    }

    #[test]
    fn a_lookup_series_is_not_in_the_library_and_has_no_link() {
        let s = series(json!({"tvdbId": 7, "title": "New", "year": 0, "titleSlug": "new"}));
        assert!(!s.in_library());
        assert_eq!(s.status(), RequestStatus::Requested);
        let i = item(&s, Some("https://sonarr.example"));
        assert!(i.link.is_none() && i.subtitle.is_none() && !i.fields.contains_key("episodes"));
    }

    #[test]
    fn episodes_in_range_become_entries_with_their_numbers() {
        let ep = |id: i64, season: i64, number: i64, at: &str| -> Episode {
            serde_json::from_value(json!({
                "id": id, "seasonNumber": season, "episodeNumber": number, "title": "Pilot",
                "airDateUtc": at, "hasFile": false, "series": library_series()
            }))
            .unwrap()
        };
        let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        let e =
            entry(&ep(5, 1, 1, "2026-12-03T02:00:00Z"), d(12, 1), d(12, 31), Some("https://sonarr.example")).unwrap();
        assert_eq!((e.id.as_str(), e.title.as_str()), ("5", "Breaking Bad"));
        assert_eq!(e.subtitle.as_deref(), Some("S01E01 · Pilot"));
        assert_eq!(e.label, "Series premiere");
        assert!(!e.all_day);
        assert_eq!(e.image.as_deref(), Some("plugin-image:12/poster"));
        assert_eq!(
            entry(&ep(6, 3, 1, "2026-12-10T02:00:00Z"), d(12, 1), d(12, 31), None).unwrap().label,
            "Season premiere"
        );
        assert_eq!(entry(&ep(7, 3, 4, "2026-12-17T02:00:00Z"), d(12, 1), d(12, 31), None).unwrap().label, "Airs");
        assert!(entry(&ep(8, 3, 5, "2027-01-02T02:00:00Z"), d(12, 1), d(12, 31), None).is_none());
        let no_date: Episode = serde_json::from_value(json!({"id": 9, "series": library_series()})).unwrap();
        assert!(entry(&no_date, d(12, 1), d(12, 31), None).is_none());
    }

    #[test]
    fn its_episode_files_are_held_to_its_file_corpus() {
        palantarr_arr_client::testing::hold_cases(include_str!("../tests/files.json"), |c| {
            let episodes: Vec<Episode> = serde_json::from_value(c["episodes"].clone()).unwrap();
            let files: Vec<ArrFile> = serde_json::from_value(c["episode_files"].clone()).unwrap();
            series_files(&episodes, &files)
        });
    }

    #[test]
    fn its_seasons_and_episodes_are_held_to_its_parts_corpus() {
        palantarr_arr_client::testing::hold_cases(include_str!("../tests/parts.json"), |c| {
            let episodes: Vec<Episode> = serde_json::from_value(c["episodes"].clone()).unwrap();
            series(c["series"].clone()).parts(&episodes)
        });
    }

    #[test]
    fn each_file_names_an_episode_part_of_its_series() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../tests/files.json")).unwrap();
        for c in cases {
            let episodes: Vec<Episode> = serde_json::from_value(c["episodes"].clone()).unwrap();
            let files: Vec<ArrFile> = serde_json::from_value(c["episode_files"].clone()).unwrap();
            let parts = series(library_series()).parts(&episodes);
            let ids: Vec<&str> = parts.iter().flat_map(|s| &s.parts).map(|e| e.id.as_str()).collect();
            for f in series_files(&episodes, &files) {
                assert!(f.parts.iter().all(|p| ids.contains(&p.as_str())), "{}: {:?} in {ids:?}", c["case"], f.parts);
            }
        }
    }

    #[tokio::test]
    async fn a_library_series_lists_its_episode_files_and_one_it_hasnt_none() {
        let url = palantarr_arr_client::testing::answering(vec![
            (
                "/api/v3/series/lookup",
                json!([
                    { "id": 12, "tvdbId": 81189, "title": "Breaking Bad" },
                    { "tvdbId": 121361, "title": "Game of Thrones" }
                ]),
            ),
            ("/api/v3/episodefile", json!([{ "id": 40, "relativePath": "Season 01/S01E01.mkv", "size": 700 }])),
            ("/api/v3/episode", json!([{ "id": 1, "seasonNumber": 1, "episodeNumber": 1, "episodeFileId": 40 }])),
            (
                "/api/v3/series",
                json!([{ "id": 12, "tvdbId": 81189, "title": "Breaking Bad",
                         "statistics": { "episodeFileCount": 1, "episodeCount": 62 } }]),
            ),
        ])
        .await;
        let plugin = Managed(Sonarr::default());
        let cfg = crate::tests::config(&url);
        let held = plugin.item(&cfg, SERIES, "81189").await.unwrap().unwrap();
        assert!(held.available, "as the library has it, not as its lookup");
        assert_eq!(
            (held.files[0].name.as_str(), held.files[0].parts.as_slice()),
            ("Season 01/S01E01.mkv", &["s1e1".to_owned()][..])
        );
        assert_eq!(held.parts[0].parts[0].id, "s1e1", "its seasons hold its episodes");
        let not_held = plugin.item(&cfg, SERIES, "121361").await.unwrap().unwrap();
        assert!(not_held.files.is_empty());
    }

    #[tokio::test]
    async fn seasons_parts_aliases_artwork_resolve_and_image_proxy_work() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let s = series(json!({
            "id": 12, "tvdbId": 81189, "imdbId": "tt0903747", "tmdbId": 1396,
            "title": "Breaking Bad", "alternateTitles": [{"title": "BB"}],
            "images": [{"coverType": "poster"}, {"coverType": "fanart"}],
            "seasons": [
                {"seasonNumber": 0, "statistics": {"episodeFileCount": 0, "episodeCount": 2}},
                {"seasonNumber": 1, "statistics": {"episodeFileCount": 7, "episodeCount": 7}},
                {"seasonNumber": 2, "statistics": {"episodeFileCount": 3, "episodeCount": 13}}
            ],
            "statistics": {"seasonCount": 2, "episodeFileCount": 10, "episodeCount": 20}
        }));
        let mapped = item(&s, None);
        assert_eq!(mapped.external_ids.get("tvdb").map(String::as_str), Some("81189"));
        assert_eq!(mapped.external_ids.get("imdb").map(String::as_str), Some("tt0903747"));
        assert_eq!(mapped.external_ids.get("tmdb").map(String::as_str), Some("1396"));
        assert_eq!(mapped.aliases.len(), 1);
        assert_eq!(mapped.aliases[0].title, "BB");
        assert_eq!(mapped.parts.len(), 3);
        assert_eq!(mapped.parts[0].label, "Season 0 (0/2)");
        assert!(mapped.parts[1].available);
        assert!(!mapped.parts[2].available);

        let up = Upstream::start(|asked| {
            if asked.is("GET", "/api/v3/series") {
                Answer::text(
                    "application/json",
                    r#"[{"id":12,"tvdbId":81189,"title":"Breaking Bad","images":[{"coverType":"poster"},{"coverType":"fanart"}]}]"#,
                )
            } else if asked.is("GET", "/MediaCover/12/poster-500.jpg") {
                Answer::text("image/jpeg", "card")
            } else {
                Answer::status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = Managed(Sonarr::default());
        let cfg = crate::tests::config(&url);
        let res = plugin
            .artwork_resolve(
                &cfg,
                ArtworkResolveRequest {
                    items: vec![palantarr_sdk::ArtworkLookup {
                        media_type: "series".into(),
                        external_ids: BTreeMap::from([(palantarr_titles::scheme::TVDB.into(), "81189".into())]),
                        roles: vec![ArtworkRole::Cover, ArtworkRole::Backdrop],
                        ..Default::default()
                    }],
                },
            )
            .await
            .unwrap();
        assert_eq!(res[0].roles.get(&ArtworkRole::Cover).map(String::as_str), Some("12/poster"));
        assert_eq!(res[0].roles.get(&ArtworkRole::Backdrop).map(String::as_str), Some("12/fanart"));

        let img = plugin.image(&cfg, "12/poster", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!(img.body, b"card");
        assert!(plugin.image(&cfg, "../12/poster", ImageSize::Card).await.unwrap().is_none());

        // A ref naming a variant is served only by the Sonarr holding it.
        assert!(matches!(plugin.image(&cfg, "v/4k/12/poster", ImageSize::Card).await, Err(PluginError::BadRequest(_))));
        let four_k = Config { variant: Variant::new("Sonarr", Some("4k")), ..cfg };
        assert_eq!(plugin.image(&four_k, "v/4k/12/poster", ImageSize::Card).await.unwrap().unwrap().body, b"card");
    }

    #[tokio::test]
    async fn a_configured_variant_tags_its_series_and_episodes() {
        let url = palantarr_arr_client::testing::answering(vec![
            ("/api/v3/series", json!([library_series()])),
            (
                "/api/v3/calendar",
                json!([{ "id": 5, "seasonNumber": 1, "episodeNumber": 2, "title": "Cat's in the Bag",
                         "airDateUtc": "2026-12-03T02:00:00Z", "series": library_series() }]),
            ),
        ])
        .await;
        let plugin = Managed(Sonarr::default());
        let four_k = Config { variant: Variant::new("Sonarr", Some("4k")), ..crate::tests::config(&url) };
        let items = everyones_library(&plugin.manifest(), || plugin.library(&four_k, LibraryQuery::default())).await;
        // The same id as any Sonarr's: the plugin id tells the copies apart.
        assert_eq!((items[0].id.as_str(), items[0].subtitle.as_deref()), ("81189", Some("2008 · 4k")));
        assert_eq!(
            (items[0].variants.as_slice(), items[0].available_variants.as_slice()),
            (&["4k".into()][..], &["4k".into()][..])
        );
        assert_eq!(items[0].fields["variant"], "4k");
        let entries = plugin.calendar(&four_k, CalendarQuery::month(2026, 12).unwrap()).await.unwrap();
        assert_eq!(entries[0].subtitle.as_deref(), Some("S01E02 · Cat's in the Bag · 4k"));

        // Without one, nothing is tagged.
        let items = plugin.library(&crate::tests::config(&url), LibraryQuery::default()).await.unwrap();
        assert!(items[0].variants.is_empty() && !items[0].fields.contains_key("variant"));
    }
}
