//! The brokered capabilities: Radarr's queue and history, removing a film
//! and reporting a problem with one.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_arr_client::{
    ArrClient,
    brokered::{Arr, Held, Library},
    variant::Variant,
};
use palantarr_sdk::{ItemRef, runtime::PluginError};
use palantarr_titles::scheme;
use serde_json::{Value, json};

use crate::{Config, MOVIE, PLUGIN_ID, Radarr, upstream::Movie};

/// Radarr's films, as its brokered capabilities tell them.
pub(crate) const FILMS: Library = Library {
    plugin: PLUGIN_ID,
    media_types: &[MOVIE],
    path: "movie",
    include: &["includeMovie"],
    of: &[("movie", "title")],
    media_type_of: Library::none,
    exclusion: "addImportExclusion",
};

#[async_trait]
impl Arr for Radarr {
    fn client<'a>(&'a self, c: &'a Config) -> ArrClient<'a> {
        ArrClient::v3(&self.http, &c.up.url, &c.up.key, "Radarr")
    }

    /// Its own: a cover's ref naming a variant (`v/<variant>/...`) is this
    /// instance's only if it's its own.
    fn variant(c: &Config) -> Option<&Variant> {
        Some(&c.variant)
    }

    fn holds(_: &Config) -> Library<'_> {
        FILMS
    }

    async fn held(
        &self,
        c: &Config,
        _media_type: &str,
        item_id: &str,
        external_ids: &BTreeMap<String, String>,
    ) -> Result<Option<Held>, PluginError> {
        self.find_library_movie(c, item_id, external_ids).await
    }

    fn search_again(held: &Held, _part: Option<&str>) -> (Value, String) {
        (json!({ "name": "MoviesSearch", "movieIds": [held.id] }), "re-search".into())
    }

    async fn export(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        self.catalogue(c, payload).await
    }
}

impl Radarr {
    /// The library film an id (its TMDB id) or its external ids name.
    async fn find_library_movie(
        &self,
        c: &Config,
        item_id: &str,
        external_ids: &BTreeMap<String, String>,
    ) -> Result<Option<Held>, PluginError> {
        let want_tmdb = Self::tmdb_id(&ItemRef::new(MOVIE, item_id))
            .ok()
            .or_else(|| external_ids.get(scheme::TMDB).and_then(|v| v.trim().parse::<i64>().ok()));
        if let Some(tmdb) = want_tmdb
            && let Some(m) = self.library_movie(c, tmdb).await?
        {
            return Ok(Some(Held { id: m.id, title: m.title }));
        }
        // Radarr finds by TMDB id only: by IMDb id, its whole library.
        let Some(want_imdb) = external_ids.get(scheme::IMDB).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let movies: Vec<Movie> = self.client(c).get_json("movie", &[]).await?;
        Ok(movies
            .into_iter()
            .find(|m| m.id > 0 && m.imdb_id.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(want_imdb)))
            .map(|m| Held { id: m.id, title: m.title }))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::tests::config;
    use palantarr_arr_client::integration::Managed;
    use palantarr_sdk::integration::Brokered;

    /// A Radarr with three downloads and a history of each kind of event;
    /// and the config that reaches it.
    async fn mock_downloads() -> (palantarr_sdk::testing::Upstream, Config) {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            Answer::json(
                if asked.is("GET", "/api/v3/queue") {
                    json!({
                        "records": [
                            {
                                "id": 10,
                                "title": "Dune.2021.2160p",
                                "status": "downloading",
                                "trackedDownloadStatus": "ok",
                                "trackedDownloadState": "downloading",
                                "size": 1000.0,
                                "sizeleft": 250.0,
                                "timeleft": "00:05:30",
                                "protocol": "torrent",
                                "downloadClient": "qBittorrent"
                            },
                            {
                                "id": 11,
                                "title": "Arrival.2016",
                                "status": "completed",
                                "trackedDownloadStatus": "warning",
                                "trackedDownloadState": "importPending",
                                "size": 500.0,
                                "sizeleft": 0.0,
                                "statusMessages": [{"title": "Manual import required", "messages": ["Found matching movie"]}],
                                "protocol": "usenet",
                                "downloadClient": "SABnzbd"
                            },
                            {
                                "id": 12,
                                "title": "Broken.Release",
                                "status": "warning",
                                "trackedDownloadStatus": "error",
                                "trackedDownloadState": "failed",
                                "size": 800.0,
                                "sizeleft": 800.0,
                                "errorMessage": "Unpack failed"
                            }
                        ]
                    })
                } else if asked.is("GET", "/api/v3/history") {
                    json!({
                        "records": [
                            {
                                "id": 101,
                                "sourceTitle": "Dune.2021.2160p",
                                "eventType": "grabbed",
                                "date": "2026-11-25T10:00:00Z",
                                "quality": {"quality": {"name": "Remux-2160p"}},
                                "data": {"indexer": "NZBgeek", "downloadClient": "qBittorrent"}
                            },
                            {
                                "id": 102,
                                "sourceTitle": "Dune.2021.2160p",
                                "eventType": "downloadFolderImported",
                                "date": "2026-11-25T11:00:00Z",
                                "quality": {"quality": {"name": "Remux-2160p"}}
                            },
                            {
                                "id": 103,
                                "sourceTitle": "Bad.Release",
                                "eventType": "downloadFailed",
                                "date": "2026-11-25T09:00:00Z",
                                "data": {"message": "CRC error"}
                            },
                            {
                                "id": 104,
                                "sourceTitle": "Old.Movie",
                                "eventType": "movieFileDeleted",
                                "date": "2026-11-25T08:00:00Z"
                            },
                            {
                                "id": 105,
                                "sourceTitle": "Renamed.Movie",
                                "eventType": "movieFileRenamed",
                                "date": "2026-11-25T07:00:00Z"
                            }
                        ]
                    })
                } else {
                    json!([])
                }
            )
        })
        .await;
        let url = up.url().to_owned();

        let cfg = config(&url);
        (up, cfg)
    }

    #[tokio::test]
    async fn the_queue_is_radarrs_downloads_by_state() {
        let (_up, cfg) = mock_downloads().await;
        let plugin = Managed(Radarr::default());
        let q = plugin.capability(&cfg, "queue", json!({})).await.unwrap();
        let items = q["items"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0]["status"], "downloading");
        assert_eq!(items[0]["progress"], 75.0);
        assert_eq!(items[0]["eta_secs"], 330);
        assert_eq!(items[0]["media_type"], "movie");
        assert_eq!(items[1]["status"], "importing");
        assert_eq!(items[1]["progress"], 100.0);
        assert_eq!(items[1]["error"], "Found matching movie");
        assert_eq!(items[2]["status"], "failed");
        assert_eq!(items[2]["error"], "Unpack failed");

        // Non-matching media_type returns empty items without error.
        let empty_q = plugin.capability(&cfg, "queue", json!({"media_type": "series"})).await.unwrap();
        assert!(empty_q["items"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_history_is_radarrs_events_filtered_and_paged() {
        let (_up, cfg) = mock_downloads().await;
        let plugin = Managed(Radarr::default());
        let h_all = plugin.capability(&cfg, "history", json!({})).await.unwrap();
        let h_items = h_all["items"].as_array().unwrap();
        assert_eq!(h_items.len(), 4, "movieFileRenamed must be filtered out");
        assert_eq!(h_items[0]["event_type"], "imported");
        assert_eq!(h_items[1]["event_type"], "grabbed");
        assert_eq!(h_items[1]["quality"], "Remux-2160p");
        assert_eq!(h_items[2]["event_type"], "failed");
        assert_eq!(h_items[2]["details"], "CRC error");
        assert_eq!(h_items[3]["event_type"], "deleted");

        let h_only_failed = plugin.capability(&cfg, "history", json!({"event_type": "failed"})).await.unwrap();
        assert_eq!(h_only_failed["items"].as_array().unwrap().len(), 1);
        assert_eq!(h_only_failed["items"][0]["id"], "103");

        let h_paged = plugin.capability(&cfg, "history", json!({"limit": 1, "offset": 1})).await.unwrap();
        assert_eq!(h_paged["items"].as_array().unwrap().len(), 1);
        assert_eq!(h_paged["items"][0]["id"], "101");

        assert!(matches!(
            plugin.capability(&cfg, "history", json!({"event_type": "invalid"})).await,
            Err(PluginError::BadRequest(_))
        ));
    }

    #[tokio::test]
    async fn brokered_media_remove_and_problem_report_work() {
        let matrix = json!([{"id":7,"tmdbId":603,"imdbId":"tt0133093","title":"The Matrix","hasFile":true}]);
        let up = palantarr_arr_client::testing::holding("/api/v3/movie", matrix).await;
        let plugin = Managed(Radarr::default());
        let cfg = config(up.url());

        // Problem report triggers MoviesSearch when in library.
        let pr = plugin
            .capability(
                &cfg,
                "problem.report",
                json!({
                    "id": "prob-1",
                    "plugin": "radarr-integration",
                    "media_type": "movie",
                    "item_id": "603",
                    "message": "Corrupt audio track",
                    "reporter": "alice"
                }),
            )
            .await
            .unwrap();
        assert_eq!(pr["handled"], true);
        assert_eq!(pr["action"], "search_triggered");

        // Problem report addressed to another plugin is politely ignored.
        let other = plugin
            .capability(
                &cfg,
                "problem.report",
                json!({ "plugin": "sonarr-integration", "media_type": "movie", "item_id": "603", "message": "x" }),
            )
            .await
            .unwrap();
        assert_eq!(other["handled"], false);

        // Missing item returns handled: false.
        let missing = plugin
            .capability(&cfg, "problem.report", json!({ "media_type": "movie", "item_id": "99999", "message": "x" }))
            .await
            .unwrap();
        assert_eq!(missing["handled"], false);

        // media.remove addressed to another plugin returns Unsupported so DispatchMode::One falls through.
        assert!(matches!(
            plugin
                .capability(
                    &cfg,
                    "media.remove",
                    json!({ "plugin": "other-plugin", "media_type": "movie", "item_id": "603" }),
                )
                .await,
            Err(PluginError::Unsupported)
        ));

        // media.remove works via TMDB id (default delete_files = true) and via external_ids fallback.
        let rem = plugin
            .capability(&cfg, "media.remove",
                json!({ "media_type": "movie", "item_id": "jf-1", "external_ids": { "imdb": "tt0133093" }, "delete_files": false }),
            )
            .await
            .unwrap();
        assert_eq!(rem["deleted_files"], false);
        assert!(rem["message"].as_str().unwrap().contains("The Matrix"));

        let calls: Vec<_> = up
            .asked()
            .into_iter()
            .filter(|a| a.is("DELETE", "/api/v3/movie/7") || a.is("POST", "/api/v3/command"))
            .collect();
        assert!(calls[0].text().contains("MoviesSearch") && calls[0].text().contains("[7]"));
        assert!(
            calls[1].method == "DELETE"
                && calls[1].path == "/api/v3/movie/7"
                && calls[1].query == "deleteFiles=false&addImportExclusion=false"
        );
    }
}
