//! The library, calendar, search and fill views, and artwork: Plex's
//! titles as palantarr's items and entries.

use std::collections::BTreeMap;

use palantarr_media_server::prelude::*;
use palantarr_media_server::video::Title;
use palantarr_sdk::{ArtworkMatch, ArtworkResolveRequest, ArtworkRole, ByExternalId};

use crate::{
    Config, Plex,
    upstream::{Envelope, HubList, MetadataList, PlexMeta, Sections, external_ids_of, media_type_of, title},
};

#[async_trait]
impl Views for Plex {
    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let sections: Envelope<Sections> = self.get(c, "library/sections", &[]).await?;
        let mid = self.machine_id(c).await;
        let mut out = vec![];
        for dir in sections.container.directories {
            let Some(mt) = media_type_of(&dir.kind) else { continue };
            if !q.wants_media(mt) {
                continue;
            }
            let list: Envelope<MetadataList> =
                self.get(c, &format!("library/sections/{}/all", dir.key), &[("includeGuids", "1".into())]).await?;
            out.extend(
                list.container
                    .metadata
                    .iter()
                    .filter_map(|m| title(m, c.public_url.as_deref(), mid.as_deref()))
                    .map(|t| t.item()),
            );
        }
        Ok(out)
    }

    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(self.recently_added(c).await?.iter().filter_map(|t| t.added_entry(q.start, q.end, "Plex")).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let mid = self.machine_id(c).await;
        let hubs: Envelope<HubList> = self.get(c, "hubs/search", &[("query", q.q.clone())]).await?;
        let mut out = vec![];
        for hub in hubs.container.hubs {
            for m in &hub.metadata {
                let Some(t) = title(m, c.public_url.as_deref(), mid.as_deref()) else { continue };
                if !q.wants_media(t.media_type) {
                    continue;
                }
                out.push(t.item());
            }
        }
        Ok(held(out))
    }

    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let Some(m) = self.fetch_meta(c, id).await? else { return Ok(None) };
        let mid = self.machine_id(c).await;
        let found = title(&m, c.public_url.as_deref(), mid.as_deref());
        Ok(found.filter(|t| t.media_type == media_type).map(|t| t.item()))
    }

    async fn recent(&self, c: &Config, n: usize) -> Result<Vec<ListItem>, PluginError> {
        Ok(self.recently_added(c).await?.iter().take(n).map(Title::list_item).collect())
    }

    async fn image(&self, c: &Config, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some((rating_key, kind)) = reference.split_once('/') else {
            return Ok(None);
        };
        if rating_key.is_empty() || !rating_key.chars().all(|c| c.is_ascii_digit()) {
            return Ok(None);
        }
        if !matches!(kind, "thumb" | "art") {
            return Ok(None);
        }
        let (width, height) = match (kind, size) {
            ("art", ImageSize::Thumb) => ("400", "225"),
            ("art", ImageSize::Card) => ("960", "540"),
            ("art", ImageSize::Full) => ("1920", "1080"),
            (_, ImageSize::Thumb) => ("250", "375"),
            (_, ImageSize::Card) => ("500", "750"),
            (_, ImageSize::Full) => ("1200", "1800"),
        };
        let resp = self
            .http
            .get(format!("{}/photo/:/transcode", c.url))
            .header("X-Plex-Token", &c.token)
            .query_pairs(&[
                ("width", width),
                ("height", height),
                ("minSize", "1"),
                ("upscale", "1"),
                ("url", &format!("/library/metadata/{rating_key}/{kind}")),
            ])
            .send()
            .await
            .map_err(PluginError::upstream)?;
        ImageResponse::passed_on(resp, "image/jpeg")
    }

    async fn open_viewer(&self, c: &Config, viewer: &str, item: &str) -> Result<ViewerOpenResponse, PluginError> {
        // told: by `machine_id`, in the log.
        let server = self.machine_id(c).await.map(|mid| format!("server/{mid}/")).unwrap_or_default();
        link_viewer(viewer, &["play"], c.public_url.as_deref(), item, |id| {
            format!("/web/index.html#!/{server}details?key=%2Flibrary%2Fmetadata%2F{id}")
        })
    }
}

#[async_trait]
impl Artwork for Plex {
    async fn artwork_resolve(&self, c: &Config, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        let sections: Envelope<Sections> = self.get(c, "library/sections", &[]).await?;
        let mut indexed: Vec<PlexMeta> = vec![];
        for dir in sections.container.directories {
            if media_type_of(&dir.kind).is_none() {
                continue;
            }
            let list = self
                .get::<Envelope<MetadataList>>(
                    c,
                    &format!("library/sections/{}/all", dir.key),
                    &[("includeGuids", "1".into())],
                )
                .await;
            match list {
                Ok(list) => indexed.extend(list.container.metadata),
                Err(e) => tracing::warn!(section = %dir.title, error = %e, "a library's art can't be looked up"),
            }
        }
        let held =
            ByExternalId::new(indexed.iter().filter_map(|m| Some((m, media_type_of(&m.kind)?, external_ids_of(m)))));
        let out = req
            .items
            .iter()
            .map(|lookup| {
                let mut roles = BTreeMap::new();
                if let Some(m) = held.find(lookup) {
                    if m.thumb.as_deref().is_some_and(|t| !t.is_empty()) {
                        roles.insert(ArtworkRole::Cover, format!("{}/thumb", m.rating_key));
                    }
                    if m.art.as_deref().is_some_and(|a| !a.is_empty()) {
                        roles.insert(ArtworkRole::Backdrop, format!("{}/art", m.rating_key));
                    }
                }
                ArtworkMatch::from(roles)
            })
            .collect();
        Ok(out)
    }
}

impl Plex {
    /// The films and series Plex added last, newest first.
    async fn recently_added(&self, c: &Config) -> Result<Vec<Title>, PluginError> {
        let mid = self.machine_id(c).await;
        let list: Envelope<MetadataList> = self.get(c, "library/recentlyAdded", &[]).await?;
        Ok(list.container.metadata.iter().filter_map(|m| title(m, c.public_url.as_deref(), mid.as_deref())).collect())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_media_server::testing;
    use palantarr_sdk::integration::{Datasets, Integration};
    use palantarr_sdk::testing::{Answer, Upstream};
    use serde_json::json;

    use super::*;
    use crate::upstream::watch_link;

    #[test]
    fn maps_plex_metadata_with_machine_watch_link() {
        let m: PlexMeta = serde_json::from_value(json!({
            "ratingKey": "42",
            "type": "movie",
            "title": "Arrival",
            "year": 2016,
            "summary": "Linguist meets visitors.",
            "contentRating": "PG-13",
            "audienceRating": 8.15,
            "duration": 6960000,
            "studio": "Paramount",
            "addedAt": 1730000000,
            "Genre": [{"tag": "Sci-Fi"}, {"tag": "Drama"}],
            "Director": [{"tag": "Ada Vance"}],
            "Writer": [{"tag": "Bo Lund"}, {"tag": " "}],
            "Role": [{"tag": "Cy Marr"}, {"tag": "Dee Holt"}],
            "Collection": [{"tag": "Orbit Line Collection"}]
        }))
        .unwrap();
        let i = title(&m, Some("https://plex.example"), Some("srv1")).unwrap().item();
        assert_eq!(i.media_type, "movie");
        assert_eq!(i.fields["rating"], 8.2);
        assert_eq!(i.fields["runtime"], 116);
        let tags = ["director", "author", "cast", "studio", "collection"].map(|p| i.fields.get(p).cloned());
        let want = [
            ["Ada Vance"].as_slice(),
            &["Bo Lund"],
            &["Cy Marr", "Dee Holt"],
            &["Paramount"],
            &["Orbit Line Collection"],
        ];
        assert_eq!(tags, want.map(|names| Some(json!(names))), "a blank one none");
        assert_eq!(i.content_rating.and_then(|r| r.min_age), Some(13));
        assert_eq!(
            i.link.as_deref(),
            Some("https://plex.example/web/index.html#!/server/srv1/details?key=%2Flibrary%2Fmetadata%2F42")
        );
        assert_eq!(
            watch_link(&m, Some("https://plex.example"), None).as_deref(),
            Some("https://plex.example/web/index.html#!/details?key=%2Flibrary%2Fmetadata%2F42")
        );
    }

    #[tokio::test]
    async fn full_plex_flows_work_against_mock_server() {
        let up = Upstream::start(|asked| {
            if asked.header("x-plex-token") != Some("secret") {
                Answer::status(401)
            } else if asked.is("GET", "/library/sections/1/all") {
                Answer::json(json!({"MediaContainer":{"totalSize":42,"Metadata":[{"ratingKey":"10","type":"movie","title":"Dune","year":2021}]}}))
            } else if asked.is("GET", "/library/sections/2/all") {
                Answer::json(json!({"MediaContainer":{"totalSize":18,"Metadata":[{"ratingKey":"20","type":"show","title":"Silo","year":2023}]}}))
            } else if asked.is("GET", "/library/sections") {
                Answer::json(json!({"MediaContainer":{"Directory":[{"key":"1","title":"Movies","type":"movie"},{"key":"2","title":"TV Shows","type":"show"},{"key":"3","title":"Music","type":"artist"}]}}))
            } else if asked.is("GET", "/library/recentlyAdded") {
                // 2026-11-20T00:00:00Z = 1795132800
                Answer::json(json!({"MediaContainer":{"Metadata":[
                    {"ratingKey":"10","type":"movie","title":"Dune","year":2021,"addedAt":1795132800},
                    {"ratingKey":"99","type":"track","title":"Ignored","addedAt":1795132800}
                ]}}))
            } else if asked.is("GET", "/hubs/search") {
                Answer::json(json!({"MediaContainer":{"Hub":[{"Metadata":[
                    {"ratingKey":"10","type":"movie","title":"Dune","year":2021},
                    {"ratingKey":"20","type":"show","title":"Silo","year":2023}
                ]}]}}))
            } else {
                Answer::text("application/json", r#"{"MediaContainer":{"friendlyName":"Den","version":"1.41.2","machineIdentifier":"m1"}}"#)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = Plex::default();
        let cfg = Config {
            url: url.clone(),
            token: "secret".into(),
            public_url: Some("https://plex.example".into()),
            media_root: None,
        };

        let ok = plugin.check_upstream(&cfg).await;
        assert!(ok.ok && ok.message == "Den (Plex v1.41.2)", "{ok:?}");
        let bad =
            plugin.check_upstream(&Config { url, token: "nope".into(), public_url: None, media_root: None }).await;
        assert!(!bad.ok && bad.message.contains("token"), "{bad:?}");

        let all = plugin.library(&cfg, LibraryQuery::default()).await.unwrap();
        assert_eq!(all.len(), 2);
        let movies = plugin.library(&cfg, LibraryQuery::of("movie")).await.unwrap();
        assert_eq!(movies.len(), 1);
        assert_eq!(movies[0].title, "Dune");

        let entry = palantarr_sdk::testing::one_dated(&plugin, &cfg, CalendarQuery::month(2026, 11).unwrap()).await;
        assert_eq!(entry.title, "Dune");

        let hits =
            plugin.search(&cfg, SearchQuery { q: "du".into(), media_type: Some("series".into()) }).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].item.title, "Silo");

        let palantarr_sdk::FillData::List { items } = plugin.fill(&cfg, "recent", Default::default()).await.unwrap()
        else {
            panic!("expected list")
        };
        assert_eq!(items.len(), 1);
        assert!(matches!(plugin.fill(&cfg, "bad", Default::default()).await, Err(PluginError::BadRequest(_))));

        let ds = plugin.dataset(&cfg, "sections").await.unwrap();
        assert_eq!(ds.rows.len(), 3);
        assert_eq!(ds.rows[0]["section"], "Movies");
        assert_eq!(ds.rows[0]["items"], 42);
        assert_eq!(ds.rows[1]["section"], "TV Shows");
        assert_eq!(ds.rows[1]["items"], 18);
        assert!(matches!(plugin.dataset(&cfg, "bad").await, Err(PluginError::Unsupported)));
    }

    #[tokio::test]
    async fn plex_guids_artwork_resolve_and_transcode_proxy_work() {
        let up = Upstream::start(|asked| {
            if asked.header("x-plex-token") != Some("secret") {
                Answer::status(401)
            } else if asked.is("GET", "/library/sections/1/all") {
                Answer::json(json!({"MediaContainer":{"Metadata":[{
                    "ratingKey":"10","type":"movie","title":"Dune","year":2021,
                    "thumb":"/library/metadata/10/thumb","art":"/library/metadata/10/art",
                    "Guid":[{"id":"tmdb://438631"},{"id":"imdb://tt1160419"}]
                }]}}))
            } else if asked.is("GET", "/library/sections") {
                Answer::json(json!({"MediaContainer":{"Directory":[{"key":"1","title":"Movies","type":"movie"}]}}))
            } else if asked.is("GET", "/photo/:/transcode") && asked.query.contains("width=250") {
                Answer::text("image/jpeg", "plex-thumb")
            } else {
                Answer::status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = Plex::default();
        let cfg = Config { url, token: "secret".into(), public_url: None, media_root: None };

        let resolved = plugin
            .artwork_resolve(
                &cfg,
                testing::tmdb_artwork("movie", "438631", &[ArtworkRole::Cover, ArtworkRole::Backdrop]),
            )
            .await
            .unwrap();
        assert_eq!(resolved[0].roles.get(&ArtworkRole::Cover).map(String::as_str), Some("10/thumb"));
        assert_eq!(resolved[0].roles.get(&ArtworkRole::Backdrop).map(String::as_str), Some("10/art"));

        let thumb = plugin.image(&cfg, "10/thumb", ImageSize::Thumb).await.unwrap().unwrap();
        assert_eq!(thumb.content_type, "image/jpeg");
        assert_eq!(thumb.body, b"plex-thumb");
        assert!(plugin.image(&cfg, "abc/thumb", ImageSize::Thumb).await.unwrap().is_none());
        assert!(plugin.image(&cfg, "10/evil", ImageSize::Thumb).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn one_title_is_looked_up_with_its_rating() {
        let up = Upstream::start(|asked| {
            let one = |kind: &str| {
                let meta = json!({ "ratingKey": "42", "type": kind, "title": "Arrival", "contentRating": "R" });
                Answer::json(json!({ "MediaContainer": { "Metadata": [meta] } }))
            };
            if asked.is("GET", "/library/metadata/42") {
                one("movie")
            } else if asked.is("GET", "/library/metadata/43") {
                one("episode")
            } else {
                Answer::status(404)
            }
        })
        .await;
        let c = Config { url: up.url().into(), token: "secret".into(), public_url: None, media_root: None };
        let plugin = Plex::default();
        let found = plugin.item(&c, "movie", "42").await.unwrap().unwrap();
        assert_eq!((found.title.as_str(), found.content_rating.unwrap().min_age), ("Arrival", Some(17)));
        for (media_type, id) in [("series", "42"), ("movie", "43"), ("movie", "44")] {
            assert!(plugin.item(&c, media_type, id).await.unwrap().is_none(), "no {media_type} {id}");
        }
        assert!(plugin.item(&c, "movie", "../x").await.is_err());
    }
}
