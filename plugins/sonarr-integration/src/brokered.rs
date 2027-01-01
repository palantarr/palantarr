//! The brokered capabilities: Sonarr's queue and history, removing a series
//! and reporting a problem with one.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_arr_client::{
    ArrClient,
    brokered::{Arr, Held, Library},
    variant::Variant,
};
use palantarr_sdk::runtime::PluginError;
use serde_json::{Value, json};

use crate::{Config, PLUGIN_ID, SERIES, Sonarr, upstream::Series};

/// Sonarr's series, as its brokered capabilities tell them.
pub(crate) const SHOWS: Library = Library {
    plugin: PLUGIN_ID,
    media_types: &[SERIES],
    path: "series",
    include: &["includeSeries"],
    of: &[("series", "title")],
    media_type_of: Library::none,
    exclusion: "addImportListExclusion",
};

#[async_trait]
impl Arr for Sonarr {
    fn client<'a>(&'a self, c: &'a Config) -> ArrClient<'a> {
        ArrClient::v3(&self.http, &c.up.url, &c.up.key, "Sonarr")
    }

    /// Its own: a cover's ref naming a variant (`v/<variant>/...`) is this
    /// instance's only if it's its own.
    fn variant(c: &Config) -> Option<&Variant> {
        Some(&c.variant)
    }

    fn holds(_: &Config) -> Library<'_> {
        SHOWS
    }

    async fn held(
        &self,
        c: &Config,
        _media_type: &str,
        item_id: &str,
        external_ids: &BTreeMap<String, String>,
    ) -> Result<Option<Held>, PluginError> {
        self.find_library_series(c, item_id, external_ids).await
    }

    /// Searches again for a series, or the season the problem is with.
    fn search_again(s: &Held, part: Option<&str>) -> (Value, String) {
        match part.and_then(palantarr_titles::episode::season_part) {
            Some(season) => (
                json!({ "name": "SeasonSearch", "seriesId": s.id, "seasonNumber": season }),
                format!("Season {season} search"),
            ),
            None => (json!({ "name": "SeriesSearch", "seriesId": s.id }), "re-search".into()),
        }
    }

    async fn export(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        self.catalogue(c, payload).await
    }
}

impl Sonarr {
    /// `found` (from Sonarr's lookup) as the library has it, if it's there:
    /// a lookup answers a series it has with none of its statistics.
    pub(crate) async fn as_held(&self, c: &Config, found: Series) -> Result<Series, PluginError> {
        if !found.in_library() {
            return Ok(found);
        }
        Ok(self.library_series(c, found.tvdb_id).await?.unwrap_or(found))
    }

    /// The library's series with this TVDB id, asked of Sonarr by it.
    async fn library_series(&self, c: &Config, tvdb: i64) -> Result<Option<Series>, PluginError> {
        let series: Vec<Series> = self.client(c).get_json("series", &[("tvdbId", tvdb.to_string())]).await?;
        Ok(series.into_iter().find(|s| s.id > 0 && s.tvdb_id == tvdb))
    }

    async fn find_library_series(
        &self,
        c: &Config,
        item_id: &str,
        external_ids: &BTreeMap<String, String>,
    ) -> Result<Option<Held>, PluginError> {
        let held = |s: Series| Held { id: s.id, title: s.title };
        let want_tvdb =
            item_id.trim().parse::<i64>().ok().or_else(|| {
                external_ids.get(palantarr_titles::scheme::TVDB).and_then(|v| v.trim().parse::<i64>().ok())
            });
        if let Some(tvdb) = want_tvdb
            && let Some(s) = self.library_series(c, tvdb).await?
        {
            return Ok(Some(held(s)));
        }
        // Sonarr finds by TVDB id only: by another, its whole library.
        let want_imdb = external_ids.get(palantarr_titles::scheme::IMDB).map(|s| s.trim()).filter(|s| !s.is_empty());
        let want_tmdb = external_ids.get(palantarr_titles::scheme::TMDB).and_then(|v| v.trim().parse::<i64>().ok());
        if want_imdb.is_none() && want_tmdb.is_none() {
            return Ok(None);
        }
        let series: Vec<Series> = self.client(c).get_json("series", &[]).await?;
        Ok(series
            .into_iter()
            .find(|s| {
                s.id > 0
                    && (want_imdb.is_some_and(|im| s.imdb_id.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(im)))
                        || want_tmdb.is_some_and(|tm| s.tmdb_id == Some(tm)))
            })
            .map(held))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use palantarr_arr_client::integration::Managed;
    use palantarr_sdk::integration::Brokered;

    #[tokio::test]
    async fn brokered_queue_and_history_capabilities_work() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            Answer::json(if asked.is("GET", "/api/v3/queue") {
                json!({
                    "records": [
                        {
                            "id": 21,
                            "title": "Severance.S02E01.1080p",
                            "status": "downloading",
                            "trackedDownloadStatus": "ok",
                            "trackedDownloadState": "downloading",
                            "size": 2000.0,
                            "sizeleft": 1000.0,
                            "timeleft": "00:10:00",
                            "protocol": "usenet",
                            "downloadClient": "SABnzbd"
                        },
                        {
                            "id": 22,
                            "status": "paused",
                            "size": 1000.0,
                            "sizeleft": 1000.0,
                            "series": {"title": "Silo"}
                        }
                    ]
                })
            } else if asked.is("GET", "/api/v3/history") {
                json!({
                    "records": [
                        {
                            "id": 201,
                            "sourceTitle": "Severance.S02E01.1080p",
                            "eventType": "downloadFolderImported",
                            "date": "2026-11-26T01:00:00Z",
                            "quality": {"quality": {"name": "WEBDL-1080p"}}
                        },
                        {
                            "id": 202,
                            "sourceTitle": "Severance.S02E01.1080p",
                            "eventType": "grabbed",
                            "date": "2026-11-26T00:30:00Z",
                            "data": {"indexer": "DrunkenSlug"}
                        },
                        {
                            "id": 203,
                            "sourceTitle": "Silo.S01E01",
                            "eventType": "episodeFileDeleted",
                            "date": "2026-11-25T20:00:00Z"
                        }
                    ]
                })
            } else {
                json!([])
            })
        })
        .await;
        let url = up.url().to_owned();

        let plugin = Managed(Sonarr::default());
        let cfg = crate::tests::config(&url);

        let q = plugin.capability(&cfg, "queue", Value::Null).await.unwrap();
        let items = q["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["media_type"], "series");
        assert_eq!(items[0]["status"], "downloading");
        assert_eq!(items[0]["progress"], 50.0);
        assert_eq!(items[0]["eta_secs"], 600);
        assert_eq!(items[1]["title"], "Silo");
        assert_eq!(items[1]["status"], "paused");

        let empty = plugin.capability(&cfg, "queue", json!({"media_type": "movie"})).await.unwrap();
        assert!(empty["items"].as_array().unwrap().is_empty());

        let hist = plugin.capability(&cfg, "history", json!({})).await.unwrap();
        let h_items = hist["items"].as_array().unwrap();
        assert_eq!(h_items.len(), 3);
        assert_eq!(h_items[0]["event_type"], "imported");
        assert_eq!(h_items[1]["event_type"], "grabbed");
        assert_eq!(h_items[1]["details"], "DrunkenSlug");
        assert_eq!(h_items[2]["event_type"], "deleted");

        let deleted_only = plugin.capability(&cfg, "history", json!({"event_type": "deleted"})).await.unwrap();
        assert_eq!(deleted_only["items"].as_array().unwrap().len(), 1);
        assert!(matches!(
            plugin.capability(&cfg, "history", json!({"event_type": "bogus"})).await,
            Err(PluginError::BadRequest(_))
        ));
    }

    #[tokio::test]
    async fn brokered_media_remove_and_problem_report_work() {
        let bb = json!([{"id":12,"tvdbId":81189,"imdbId":"tt0903747","title":"Breaking Bad"}]);
        let up = palantarr_arr_client::testing::holding("/api/v3/series", bb).await;
        let url = up.url().to_owned();

        let plugin = Managed(Sonarr::default());
        let cfg = crate::tests::config(&url);

        // Problem report with season part triggers SeasonSearch.
        let pr_s = plugin
            .capability(
                &cfg,
                "problem.report",
                json!({ "media_type": "series", "item_id": "81189", "part": "s2", "message": "Missing subs" }),
            )
            .await
            .unwrap();
        assert_eq!(pr_s["handled"], true);
        assert!(pr_s["message"].as_str().unwrap().contains("Season 2"));

        // Problem report without season triggers SeriesSearch.
        let pr_all = plugin
            .capability(
                &cfg,
                "problem.report",
                json!({ "media_type": "series", "item_id": "81189", "message": "Wrong rip" }),
            )
            .await
            .unwrap();
        assert_eq!(pr_all["handled"], true);

        // media.remove addressed to another plugin returns Unsupported.
        assert!(matches!(
            plugin
                .capability(
                    &cfg,
                    "media.remove",
                    json!({ "plugin": "radarr-integration", "media_type": "series", "item_id": "81189" })
                )
                .await,
            Err(PluginError::Unsupported)
        ));

        let rem = plugin
            .capability(
                &cfg,
                "media.remove",
                json!({ "media_type": "series", "item_id": "81189", "delete_files": true }),
            )
            .await
            .unwrap();
        assert_eq!(rem["deleted_files"], true);

        let calls: Vec<_> = up
            .asked()
            .into_iter()
            .filter(|a| a.is("DELETE", "/api/v3/series/12") || a.is("POST", "/api/v3/command"))
            .collect();
        assert!(calls[0].text().contains("SeasonSearch") && calls[0].text().contains("\"seasonNumber\":2"));
        assert!(calls[1].text().contains("SeriesSearch") && calls[1].text().contains("\"seriesId\":12"));
        assert!(
            calls[2].method == "DELETE"
                && calls[2].path == "/api/v3/series/12"
                && calls[2].query == "deleteFiles=true&addImportListExclusion=false"
        );
    }
}
