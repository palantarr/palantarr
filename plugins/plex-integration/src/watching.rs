//! The brokered `discover`, `discover.personal` and `progress`: what's new on
//! Plex, what it recommends its account, and what that watched and how far.

use async_trait::async_trait;
use chrono::DateTime;
use palantarr_media_server::Gets;
use palantarr_media_server::{
    video,
    watching::{discover_recent, discover_recommended, progress_of},
};
use palantarr_sdk::integration::Watching;
use palantarr_sdk::{DiscoverItem, DiscoverRequest, ProgressItem, ProgressQuery, runtime::PluginError};
use serde_json::Value;

use crate::{
    Config, Plex,
    upstream::{Envelope, Hub, HubList, MetadataList, PlexMeta, Sections, is_rating_key, media_type_of, title},
};

#[async_trait]
impl Watching for Plex {
    async fn discover(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        discover_recent(payload, &video::TYPES, |req, limit| async move {
            let mid = self.machine_id(c).await;
            let list: Envelope<MetadataList> =
                self.get(c, "library/recentlyAdded", &[("includeGuids", "1".into())]).await?;
            let added = list.container.metadata.iter();
            Ok(added
                .filter_map(|m| title(m, c.public_url.as_deref(), mid.as_deref()))
                .filter(|t| req.wants_media(t.media_type))
                .take(limit)
                .map(|t| t.discover_item())
                .collect())
        })
        .await
    }

    async fn discover_personal(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        discover_recommended(payload, &video::TYPES, |req, limit| async move {
            let mid = self.machine_id(c).await;
            self.recommended(c, &req, mid.as_deref(), limit).await
        })
        .await
    }

    async fn progress(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        progress_of(&payload, async |q: ProgressQuery| match q.items() {
            Some(keys) => self.progress_of_titles(c, keys).await,
            None => self.progress_of_all(c).await,
        })
        .await
    }
}

impl Plex {
    /// How far every title in the library got.
    async fn progress_of_all(&self, c: &Config) -> Result<Vec<ProgressItem>, PluginError> {
        let sections: Envelope<Sections> = self.get(c, "library/sections", &[]).await?;
        let mut items = Vec::new();
        for dir in sections.container.directories {
            if media_type_of(&dir.kind).is_none() {
                continue;
            }
            let list: Envelope<MetadataList> =
                self.get(c, &format!("library/sections/{}/all", dir.key), &[("includeGuids", "1".into())]).await?;
            items.extend(list.container.metadata.iter().filter_map(to_progress_item));
        }
        Ok(items)
    }

    /// How far the titles `keys` got, each read alone: none for a key
    /// that isn't Plex's, or that Plex doesn't have.
    async fn progress_of_titles(&self, c: &Config, keys: &[String]) -> Result<Vec<ProgressItem>, PluginError> {
        let mut items = Vec::new();
        for key in keys.iter().filter(|k| is_rating_key(k)) {
            items.extend(self.fetch_meta(c, key).await?.as_ref().and_then(to_progress_item));
        }
        Ok(items)
    }

    /// Plex's own recommendations: each wanted section's Recommended hubs
    /// (`/hubs/sections/{id}`) in Plex's order, a section at a time in turn,
    /// leaving out what's watched and anything already listed.
    async fn recommended(
        &self,
        c: &Config,
        req: &DiscoverRequest,
        mid: Option<&str>,
        limit: usize,
    ) -> Result<Vec<DiscoverItem>, PluginError> {
        let sections: Envelope<Sections> = self.get(c, "library/sections", &[]).await?;
        let mut per_section = vec![];
        for dir in sections.container.directories {
            if !media_type_of(&dir.kind).is_some_and(|mt| req.wants_media(mt)) {
                continue;
            }
            let hubs: Envelope<HubList> =
                self.get(c, &format!("hubs/sections/{}", dir.key), &[("includeGuids", "1".into())]).await?;
            let metas: Vec<PlexMeta> = hubs
                .container
                .hubs
                .into_iter()
                .filter(Hub::recommends)
                .flat_map(|h| h.metadata)
                .filter(|m| m.view_count.unwrap_or(0) == 0)
                .collect();
            per_section.push(metas.into_iter());
        }
        let mut seen = std::collections::HashSet::new();
        let mut items = vec![];
        while items.len() < limit && !per_section.is_empty() {
            per_section.retain_mut(|metas| {
                let Some(m) = metas.next() else { return false };
                if seen.insert(m.rating_key.clone())
                    && let Some(t) = title(&m, c.public_url.as_deref(), mid)
                    && req.wants_media(t.media_type)
                {
                    items.push(t.discover_item());
                }
                true
            });
        }
        items.truncate(limit);
        Ok(items)
    }
}

fn to_progress_item(m: &PlexMeta) -> Option<ProgressItem> {
    let t = title(m, None, None)?;
    let (watched, play_count) = if let Some(vc) = m.view_count.filter(|c| *c > 0) {
        (true, vc)
    } else if m.kind == "show"
        && let (Some(viewed), Some(total)) = (m.viewed_leaf_count, m.leaf_count)
        && total > 0
        && viewed >= total
    {
        (true, viewed.max(1))
    } else {
        (false, 0)
    };
    let last_played_at = m.last_viewed_at.and_then(|ts| DateTime::from_timestamp(ts, 0));
    let position = match (m.view_offset, m.duration, m.viewed_leaf_count, m.leaf_count) {
        (Some(at), Some(of), ..) => ProgressItem::partly(at as f64, of as f64),
        (_, _, Some(seen), Some(of)) if !watched => ProgressItem::partly(seen as f64, of as f64),
        _ => None,
    };
    let total_size: u64 = m.media.iter().flat_map(|med| &med.parts).filter_map(|p| p.size).sum();
    Some(t.progress(watched, position, play_count, last_played_at, total_size))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_media_server::testing;
    use palantarr_sdk::testing::{Answer, Upstream};
    use serde_json::json;

    use super::*;

    /// A Plex with a film and a series section, their hubs, and a watched,
    /// a part-watched and a finished title; and the config that reaches it.
    async fn watching_upstream() -> (Upstream, Config) {
        let up = Upstream::start(|asked| {
            if asked.header("x-plex-token") != Some("secret") {
                Answer::status(401)
            } else if asked.is("GET", "/library/recentlyAdded") {
                Answer::json(json!({"MediaContainer":{"Metadata":[
                    {
                        "ratingKey":"10","type":"movie","title":"Dune","year":2021,
                        "summary":"Desert planet.",
                        "thumb":"/library/metadata/10/thumb",
                        "Guid":[{"id":"tmdb://438631"},{"id":"imdb://tt1160419"}]
                    }
                ]}}))
            } else if asked.is("GET", "/library/sections/1/all") {
                Answer::json(json!({"MediaContainer":{"Metadata":[
                    {
                        "ratingKey":"10","type":"movie","title":"Dune","year":2021,
                        "audienceRating":8.2,"viewCount":2,"lastViewedAt":1760558400,
                        "Guid":[{"id":"tmdb://438631"}],
                        "Media":[{"Part":[{"size":5000000000u64}]}]
                    },
                    {
                        "ratingKey":"11","type":"movie","title":"Arrival","year":2016,
                        "audienceRating":8.9,"viewOffset":3600000,"duration":7200000,
                        "Guid":[{"id":"tmdb://329865"}]
                    }
                ]}}))
            } else if asked.is("GET", "/library/sections/2/all") {
                Answer::json(json!({"MediaContainer":{"Metadata":[
                    {
                        "ratingKey":"20","type":"show","title":"Silo","year":2023,
                        "audienceRating":8.4,"viewedLeafCount":10,"leafCount":10,
                        "lastViewedAt":1760644800,
                        "Guid":[{"id":"tvdb://403245"}]
                    }
                ]}}))
            } else if asked.is("GET", "/library/metadata/11") {
                Answer::json(json!({"MediaContainer":{"Metadata":[{
                    "ratingKey":"11","type":"movie","title":"Arrival","year":2016,
                    "viewOffset":1800000,"duration":7200000,"Guid":[{"id":"tmdb://329865"}]
                }]}}))
            } else if asked.path.starts_with("/library/metadata/") {
                Answer::status(404)
            } else if asked.is("GET", "/library/sections") {
                Answer::json(json!({"MediaContainer":{"Directory":[
                    {"key":"1","title":"Movies","type":"movie"},
                    {"key":"2","title":"Shows","type":"show"}
                ]}}))
            } else if asked.is("GET", "/hubs/sections/1") {
                // A section's Recommended: its hubs, in Plex's order.
                Answer::json(json!({"MediaContainer":{"Hub":[
                    {"hubIdentifier":"movie.recentlyadded.1","Metadata":[{"ratingKey":"10","type":"movie","title":"Dune"}]},
                    {"hubIdentifier":"movie.inprogress.1","Metadata":[{"ratingKey":"11","type":"movie","title":"Arrival"}]},
                    {"hubIdentifier":"movie.recentlyreleased.1","Metadata":[
                        {"ratingKey":"12","type":"movie","title":"Heat","Guid":[{"id":"tmdb://949"}]},
                        {"ratingKey":"10","type":"movie","title":"Dune","viewCount":2}
                    ]},
                    {"hubIdentifier":"movie.by.actor.or.director.1","Metadata":[
                        {"ratingKey":"13","type":"movie","title":"Alien"},
                        {"ratingKey":"12","type":"movie","title":"Heat"}
                    ]}
                ]}}))
            } else if asked.is("GET", "/hubs/sections/2") {
                Answer::json(json!({"MediaContainer":{"Hub":[
                    {"hubIdentifier":"tv.ondeck.2","Metadata":[{"ratingKey":"20","type":"show","title":"Silo"}]},
                    {"hubIdentifier":"tv.toprated.2","Metadata":[{"ratingKey":"21","type":"show","title":"Severance"}]}
                ]}}))
            } else {
                Answer::text(
                    "application/json",
                    r#"{"MediaContainer":{"friendlyName":"Den","version":"1.41.2","machineIdentifier":"m1"}}"#,
                )
            }
        })
        .await;
        let url = up.url().to_owned();

        let cfg =
            Config { url, token: "secret".into(), public_url: Some("https://plex.example".into()), media_root: None };
        (up, cfg)
    }

    /// Plex's hubs come from what its account watched: never in `discover`,
    /// which anyone is shown.
    #[tokio::test]
    async fn discover_lists_the_recent_and_the_recommended_are_its_accounts() {
        let (up, cfg) = watching_upstream().await;
        // Plex's own hubs, a section at a time in turn: not what's just added
        // (its own list) or started, nor what's watched (Dune), each once.
        let (plex, suggested) = (Plex::default(), ["Heat", "Severance", "Alien"]);
        let (anyones, its) = testing::discovered(&plex, &cfg, &["Dune"], &suggested).await;
        let (recent, first) = (&anyones["lists"][0]["items"][0], &its["lists"][0]["items"][0]);
        assert_eq!((&recent["external_ids"]["tmdb"], &recent["in_library"]), (&json!("438631"), &json!(true)));
        assert_eq!(first["external_ids"]["tmdb"], "949");
        let hubs: Vec<_> = up.asked().into_iter().filter(|a| a.path == "/hubs/sections/1").collect();
        assert_eq!((hubs.len(), hubs[0].query_value("includeGuids").as_deref()), (1, Some("1")), "for it alone");
    }

    #[tokio::test]
    async fn discover_narrows_to_the_list_and_media_type_asked() {
        let (_up, cfg) = watching_upstream().await;
        let plugin = Plex::default();
        let films = json!({"list": "recommended", "media_type": "movie"});
        assert_eq!(testing::lists(&plugin.discover(&cfg, films.clone()).await.unwrap()), []);
        let films = testing::lists(&plugin.discover_personal(&cfg, films).await.unwrap());
        assert_eq!(films[0].1, ["Heat", "Alien"]);
        for none in [json!({"list": "popular"}), json!({"media_type": "music"})] {
            assert_eq!(testing::lists(&plugin.discover(&cfg, none).await.unwrap()), []);
        }
        assert!(matches!(plugin.discover(&cfg, json!({"list": "invalid"})).await, Err(PluginError::BadRequest(_))));
    }

    #[tokio::test]
    async fn progress_of_some_titles_reads_only_theirs() {
        let (up, cfg) = watching_upstream().await;
        let plugin = Plex::default();
        let asked = json!({"media_type": "movie", "items": ["11", "99", "jf-abc"]});
        let got = plugin.progress(&cfg, asked).await.unwrap();
        let items = got["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "one it has; one it hasn't; one not a rating key: {got}");
        assert_eq!((&items[0]["item_id"], &items[0]["position"]), (&json!("11"), &json!(0.25)));
        let paths: Vec<String> = up.asked().into_iter().map(|a| a.path).collect();
        assert_eq!(paths, ["/library/metadata/11", "/library/metadata/99"], "not the whole library");
    }

    #[tokio::test]
    async fn progress_reports_what_was_watched_and_how_far() {
        let (_up, cfg) = watching_upstream().await;
        let plugin = Plex::default();
        let w_items = palantarr_sdk::testing::progressed(&plugin, &cfg).await;
        assert_eq!(w_items.len(), 3);
        assert_eq!(w_items[0]["item_id"], "10");
        assert_eq!(w_items[0]["finished"], true);
        assert_eq!(w_items[0]["count"], 2);
        assert!(w_items[0]["last_at"].as_str().unwrap().starts_with("2025-10-15T"));
        assert_eq!(w_items[0]["size_bytes"], 5_000_000_000u64);
        assert_eq!(w_items[0]["external_ids"]["tmdb"], "438631");
        assert_eq!(w_items[1]["item_id"], "11");
        assert_eq!(w_items[1]["finished"], false);
        assert_eq!(w_items[1]["position"], 0.5, "an hour into two");
        assert_eq!(w_items[2]["item_id"], "20");
        assert_eq!(w_items[2]["finished"], true);
        assert_eq!(w_items[2]["count"], 10);
        assert_eq!(w_items[2]["external_ids"]["tvdb"], "403245");
    }
}
