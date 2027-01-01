//! Requests: adding a series to Sonarr and searching for its episodes, and
//! what has become of those asked for.

use palantarr_arr_client::prelude::*;

use crate::{Config, SERIES, Sonarr, upstream::Series};

impl Sonarr {
    /// The language profile a v3 Sonarr adds a series with; v4 has none (and
    /// no endpoint for them).
    async fn language_profile(&self, c: &Config) -> Result<Option<i64>, PluginError> {
        match self.client(c).get_json::<Vec<Named>>("languageprofile", &[]).await {
            Ok(langs) if !langs.is_empty() => {
                Ok(Some(pick("Sonarr", &langs, c.language_profile.as_deref(), "language profile")?.id))
            }
            _ => Ok(None),
        }
    }
}

#[async_trait]
impl Requests for Sonarr {
    async fn request(&self, c: &Config, r: ItemRef) -> Result<RequestOutcome, PluginError> {
        let tvdb_id = Self::tvdb_id(&r)?;
        c.variant.serves(r.variant.as_deref())?;
        let found: Vec<Value> =
            self.client(c).get_json("series/lookup", &[("term", format!("tvdb:{tvdb_id}"))]).await?;
        let found = found
            .into_iter()
            .next()
            .ok_or_else(|| PluginError::upstream(format!("Sonarr found no series {tvdb_id}")))?;
        let series: Series = serde_json::from_value(found.clone()).map_err(PluginError::upstream)?;
        let series = self.as_held(c, series).await?;
        if series.in_library() {
            let message =
                Some(if series.available() { "Already in Sonarr" } else { "Already wanted in Sonarr" }.into());
            return Ok(RequestOutcome { status: series.status(), message });
        }
        let placement = self.client(c).placement(c.quality_profile.as_deref(), c.root_folder.as_deref()).await?;
        let mut fields = vec![
            ("seasonFolder", json!(true)),
            ("addOptions", json!({ "monitor": "all", "searchForMissingEpisodes": true })),
        ];
        if let Some(language) = self.language_profile(c).await? {
            fields.push(("languageProfileId", json!(language)));
        }
        self.client(c).add("series", found, &placement, &fields).await?;
        palantarr_sdk::log::info!(tvdb_id = tvdb_id, variant = c.variant.tag().unwrap_or_default(), title = series.title; "added to Sonarr");
        Ok(RequestOutcome { status: RequestStatus::Approved, message: Some("Added to Sonarr; searching".into()) })
    }

    async fn request_status(&self, c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let series: Vec<Series> = self.client(c).get_json("series", &[]).await?;
        Ok(items
            .into_iter()
            .filter(|i| i.media_type == SERIES && c.variant.holds(i))
            .filter_map(|item| {
                let s = series.iter().find(|s| s.tvdb_id.to_string() == item.item_id)?;
                Some(ItemStatus { status: s.status(), item, ..Default::default() })
            })
            .collect())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_arr_client::testing::answering_posts;
    use palantarr_sdk::testing::{Answer, Upstream};

    use super::*;
    use palantarr_arr_client::integration::Managed;

    #[test]
    fn only_series_by_tvdb_id_can_be_requested() {
        let r = |t: &str, id: &str| ItemRef::new(t, id);
        assert_eq!(Sonarr::tvdb_id(&r("series", "81189")).unwrap(), 81189);
        assert!(Sonarr::tvdb_id(&r("movie", "81189")).is_err());
        assert!(Sonarr::tvdb_id(&r("series", "abc")).is_err());
    }

    const BREAKING_BAD: &str = "81189";

    /// A Sonarr answering a GET of exactly a path in `routes` with its JSON,
    /// a POST with 201, and 404 else.
    async fn sonarr(routes: Vec<(&'static str, Value)>) -> (Upstream, Config) {
        let up = answering_posts(routes, 201).await;
        let c = crate::tests::config(up.url());
        (up, c)
    }

    fn lookup(series: Value) -> (&'static str, Value) {
        ("/api/v3/series/lookup", Value::Array(vec![series]))
    }

    fn placements() -> Vec<(&'static str, Value)> {
        vec![
            ("/api/v3/qualityprofile", json!([{ "id": 1, "name": "Any" }, { "id": 6, "name": "HD-1080p" }])),
            ("/api/v3/rootfolder", json!([{ "id": 2, "path": "/tv" }, { "id": 3, "path": "/anime" }])),
        ]
    }

    fn series(id: &str) -> ItemRef {
        ItemRef::new(SERIES, id)
    }

    fn added(up: &Upstream) -> Vec<Value> {
        up.asked().iter().filter(|a| a.is("POST", "/api/v3/series")).map(|a| a.json()).collect()
    }

    #[tokio::test]
    async fn a_new_series_is_added_monitored_and_searched_for() {
        let mut routes = placements();
        routes.push(lookup(json!({ "title": "Breaking Bad", "tvdbId": 81189, "titleSlug": "breaking-bad" })));
        let (up, c) = sonarr(routes).await;
        let out = Managed(Sonarr::default()).request(&c, series(BREAKING_BAD)).await.unwrap();
        assert_eq!(out.status, RequestStatus::Approved);
        assert_eq!(out.message.as_deref(), Some("Added to Sonarr; searching"));
        let lookups: Vec<_> = up.asked().into_iter().filter(|a| a.path == "/api/v3/series/lookup").collect();
        assert_eq!(lookups[0].query_value("term").as_deref(), Some("tvdb:81189"));
        // Sonarr v4: no language profiles, so none is sent.
        assert_eq!(
            added(&up),
            [json!({
                "title": "Breaking Bad", "tvdbId": 81189, "titleSlug": "breaking-bad",
                "qualityProfileId": 1, "rootFolderPath": "/tv", "monitored": true, "seasonFolder": true,
                "addOptions": { "monitor": "all", "searchForMissingEpisodes": true }
            })]
        );
    }

    #[tokio::test]
    async fn the_settings_place_it_and_a_v3_sonarr_gets_a_language_profile() {
        let mut routes = placements();
        routes.push(lookup(json!({ "title": "Breaking Bad", "tvdbId": 81189 })));
        routes.push(("/api/v3/languageprofile", json!([{ "id": 1, "name": "English" }, { "id": 2, "name": "Any" }])));
        let (up, mut c) = sonarr(routes).await;
        c.quality_profile = Some("HD-1080p".into());
        c.root_folder = Some("/anime".into());
        Managed(Sonarr::default()).request(&c, series(BREAKING_BAD)).await.unwrap();
        let body = &added(&up)[0];
        assert_eq!((&body["qualityProfileId"], &body["rootFolderPath"]), (&json!(6), &json!("/anime")));
        assert_eq!(body["languageProfileId"], 1, "with none named, the first");
        c.language_profile = Some("Any".into());
        Managed(Sonarr::default()).request(&c, series(BREAKING_BAD)).await.unwrap();
        assert_eq!(added(&up)[1]["languageProfileId"], 2);
        c.language_profile = Some("Klingon".into());
        let err = Managed(Sonarr::default()).request(&c, series(BREAKING_BAD)).await.unwrap_err();
        assert_eq!(err.to_string(), "upstream: Sonarr has no language profile Klingon");
        assert_eq!(added(&up).len(), 2, "nothing added for it");
    }

    #[tokio::test]
    async fn a_series_it_has_is_not_added_again() {
        // Its lookup has none of its statistics: the library's record has them.
        let held = |files: i64| {
            let series = |stats| json!({ "id": 7, "title": "Breaking Bad", "tvdbId": 81189, "statistics": stats });
            vec![
                lookup(series(json!({ "episodeFileCount": 0, "episodeCount": 0 }))),
                ("/api/v3/series", json!([series(json!({ "episodeFileCount": files, "episodeCount": 62 }))])),
            ]
        };
        for (files, status, message) in [
            (0, RequestStatus::Approved, "Already wanted in Sonarr"),
            (10, RequestStatus::PartiallyAvailable, "Already in Sonarr"),
            (62, RequestStatus::Available, "Already in Sonarr"),
        ] {
            let (up, c) = sonarr(held(files)).await;
            let out = Managed(Sonarr::default()).request(&c, series(BREAKING_BAD)).await.unwrap();
            assert_eq!((out.status, out.message.as_deref()), (status, Some(message)), "{files} files");
            assert!(added(&up).is_empty());
        }
    }

    #[tokio::test]
    async fn what_it_cannot_request_says_why() {
        let (up, c) = sonarr(vec![("/api/v3/series/lookup", json!([]))]).await;
        let s = Managed(Sonarr::default());
        let film = s.request(&c, ItemRef::new("film", "1")).await.unwrap_err();
        assert!(matches!(film, PluginError::BadRequest(m) if m == "Sonarr has series, not film"));
        let id = s.request(&c, series("tt0903747")).await.unwrap_err();
        assert!(matches!(id, PluginError::BadRequest(m) if m == "tt0903747 is not a TVDB id"));
        let unknown = s.request(&c, series("1")).await.unwrap_err();
        assert_eq!(unknown.to_string(), "upstream: Sonarr found no series 1");
        let other = ItemRef { variant: Some("4k".into()), ..series(BREAKING_BAD) };
        let err = s.request(&c, other).await.unwrap_err();
        assert!(matches!(err, PluginError::BadRequest(m) if m == "no Sonarr instance for variant \"4k\""));
        assert!(added(&up).is_empty());

        // Set up without a quality profile or root folder.
        let (_, c) = sonarr(vec![
            lookup(json!({ "title": "Breaking Bad", "tvdbId": 81189 })),
            ("/api/v3/qualityprofile", json!([])),
            ("/api/v3/rootfolder", json!([{ "id": 2, "path": "/tv" }])),
        ])
        .await;
        let err = s.request(&c, series(BREAKING_BAD)).await.unwrap_err();
        assert_eq!(err.to_string(), "upstream: Sonarr has no quality profile set up");

        // An answer that isn't a series.
        let (_, c) = sonarr(vec![lookup(json!({ "tvdbId": "many" }))]).await;
        assert!(matches!(s.request(&c, series(BREAKING_BAD)).await, Err(PluginError::Upstream(_))));
    }

    #[tokio::test]
    async fn a_variants_status_is_only_its_sonarrs() {
        let held = json!([{ "id": 7, "title": "Breaking Bad", "tvdbId": 81189,
                            "statistics": { "episodeFileCount": 62, "episodeCount": 62 } }]);
        let (_, c) = sonarr(vec![("/api/v3/series", held)]).await;
        let four_k = ItemRef { variant: Some("4k".into()), ..series(BREAKING_BAD) };
        let s = Managed(Sonarr::default());
        let asked = vec![series(BREAKING_BAD), four_k.clone()];
        let plain = s.request_status(&c, asked.clone()).await.unwrap();
        assert_eq!(plain.iter().map(|i| i.item.variant.as_deref()).collect::<Vec<_>>(), [None]);
        let c = Config { variant: Variant::new("Sonarr", Some("4k")), ..c };
        let tagged = s.request_status(&c, asked).await.unwrap();
        assert_eq!(tagged.len(), 2, "one naming none is its own too");
    }

    #[tokio::test]
    async fn sonarr_refusing_the_add_is_its_error() {
        let mut routes = placements();
        routes.push(lookup(json!({ "title": "Breaking Bad", "tvdbId": 81189 })));
        let up = Upstream::start(move |asked| match routes.iter().find(|(p, _)| asked.path == *p) {
            Some((_, v)) if asked.method == "GET" => Answer::json(v),
            _ => Answer::json(json!([{ "errorMessage": "This series has already been added" }])).with_status(400),
        })
        .await;
        let c = crate::tests::config(up.url());
        let err = Managed(Sonarr::default()).request(&c, series(BREAKING_BAD)).await.unwrap_err();
        assert_eq!(err.to_string(), "upstream: Sonarr answered HTTP 400");
    }
}
