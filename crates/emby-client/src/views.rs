//! The library, calendar, search and fill views, and artwork: the server's
//! items as palantarr's items and entries.

use std::collections::BTreeMap;

use palantarr_media_server::prelude::*;
use palantarr_sdk::{ArtworkMatch, ArtworkResolveRequest, ArtworkRole, ByExternalId};

use crate::{
    Client, Config, ITEM_FIELDS, Server,
    upstream::{ItemsResponse, external_ids_of, media_type_of, title},
};

#[async_trait]
impl<S: Server> Views for Client<S> {
    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let Some(types) = Self::include_types(q.media_type.as_deref()) else {
            return Ok(vec![]);
        };
        let resp: ItemsResponse = self
            .get(
                c,
                &Self::items_path(c),
                &[
                    ("IncludeItemTypes", types.into()),
                    ("Recursive", "true".into()),
                    ("Fields", ITEM_FIELDS.into()),
                    ("SortBy", "SortName".into()),
                ],
            )
            .await?;
        Ok(resp.items.iter().filter_map(|j| title::<S>(j, c.public_url.as_deref())).map(|t| t.item()).collect())
    }

    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let resp = self.recently_added(c, 100).await?;
        Ok(resp
            .items
            .iter()
            .filter_map(|j| title::<S>(j, c.public_url.as_deref())?.added_entry(q.start, q.end, S::NAME))
            .collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let Some(types) = Self::include_types(q.media_type.as_deref()) else {
            return Ok(vec![]);
        };
        let query = [
            ("IncludeItemTypes", types.into()),
            ("Recursive", "true".into()),
            ("SearchTerm", q.q),
            ("Fields", ITEM_FIELDS.into()),
            ("Limit", "30".into()),
        ];
        let resp: ItemsResponse = self.get(c, &Self::items_path(c), &query).await?;
        Ok(held(resp.items.iter().filter_map(|j| title::<S>(j, c.public_url.as_deref())).map(|t| t.item())))
    }

    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let id = crate::own_id::<S>(id)?;
        let query = [("Ids", id.into()), ("Fields", ITEM_FIELDS.into())];
        let resp: ItemsResponse = self.get(c, &Self::items_path(c), &query).await?;
        let found = resp.items.iter().filter(|j| j.id == id).find_map(|j| title::<S>(j, c.public_url.as_deref()));
        Ok(found.filter(|t| t.media_type == media_type).map(|t| t.item()))
    }

    async fn recent(&self, c: &Config, n: usize) -> Result<Vec<ListItem>, PluginError> {
        let resp = self.recently_added(c, n).await?;
        Ok(resp.items.iter().filter_map(|j| title::<S>(j, c.public_url.as_deref())).map(|t| t.list_item()).collect())
    }

    async fn image(&self, c: &Config, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some((item_id, kind)) = reference.split_once('/') else {
            return Ok(None);
        };
        if crate::own_id::<S>(item_id).is_err() || !matches!(kind, "Primary" | "Backdrop" | "Logo") {
            return Ok(None);
        }
        let max_width = match (kind, size) {
            ("Backdrop", ImageSize::Thumb) => "400",
            ("Backdrop", ImageSize::Card) => "960",
            ("Backdrop", ImageSize::Full) => "1920",
            (_, ImageSize::Thumb) => "250",
            (_, ImageSize::Card) => "500",
            (_, ImageSize::Full) => "1600",
        };
        let resp = self
            .http
            .get(format!("{}/Items/{item_id}/Images/{kind}", c.url))
            .header("Authorization", c.auth_header())
            .query_pair("maxWidth", max_width)
            .send()
            .await
            .map_err(PluginError::upstream)?;
        ImageResponse::passed_on(resp, "image/jpeg")
    }

    async fn open_viewer(&self, c: &Config, viewer: &str, item: &str) -> Result<ViewerOpenResponse, PluginError> {
        let server = self.server_id(c).await?;
        link_viewer(viewer, &["play"], c.public_url.as_deref(), item, |id| S::web_path(id, &server))
    }
}

#[async_trait]
impl<S: Server> Artwork for Client<S> {
    async fn artwork_resolve(&self, c: &Config, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        let query = [
            ("IncludeItemTypes", "Movie,Series".into()),
            ("Recursive", "true".into()),
            ("Fields", "ProviderIds".into()),
        ];
        let resp: ItemsResponse = self.get(c, &Self::items_path(c), &query).await?;
        let held =
            ByExternalId::new(resp.items.iter().filter_map(|j| Some((j, media_type_of(&j.kind)?, external_ids_of(j)))));
        let out = req
            .items
            .iter()
            .map(|lookup| {
                let mut roles = BTreeMap::new();
                if let Some(j) = held.find(lookup) {
                    if j.image_tags.contains_key("Primary") {
                        roles.insert(ArtworkRole::Cover, format!("{}/Primary", j.id));
                    }
                    if !j.backdrop_image_tags.is_empty() {
                        roles.insert(ArtworkRole::Backdrop, format!("{}/Backdrop", j.id));
                    }
                    if j.image_tags.contains_key("Logo") {
                        roles.insert(ArtworkRole::Logo, format!("{}/Logo", j.id));
                    }
                }
                ArtworkMatch::from(roles)
            })
            .collect();
        Ok(out)
    }
}

impl<S: Server> Client<S> {
    /// Its newest films and series, `limit` of them.
    async fn recently_added(&self, c: &Config, limit: usize) -> Result<ItemsResponse, PluginError> {
        let query = [
            ("IncludeItemTypes", "Movie,Series".into()),
            ("Recursive", "true".into()),
            ("Fields", ITEM_FIELDS.into()),
            ("SortBy", "DateCreated".into()),
            ("SortOrder", "Descending".into()),
            ("Limit", limit.to_string()),
        ];
        self.get(c, &Self::items_path(c), &query).await
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_media_server::testing;
    use palantarr_media_server::video::fields;
    use palantarr_sdk::testing::{Answer, Upstream};
    use serde_json::json;

    use super::*;
    use crate::{
        tests::{TestClient, TestServer, token_is_good},
        upstream::ServerItem,
    };

    #[test]
    fn maps_movie_and_series_with_watch_link_and_poster() {
        let j: ServerItem = serde_json::from_value(json!({
            "Id": "abc123",
            "Name": "Dune",
            "Type": "Movie",
            "ProductionYear": 2021,
            "Overview": "Desert planet.",
            "CommunityRating": 8.04,
            "OfficialRating": "PG-13",
            "RunTimeTicks": 93000000000i64,
            "Genres": ["Sci-Fi"],
            "Studios": [{"Name": "Legendary"}, {"Name": "Warner Bros."}],
            "ImageTags": {"Primary": "t1"},
            "ProviderIds": {"Tmdb": "438631", "Imdb": "tt1160419"}
        }))
        .unwrap();
        let i = title::<TestServer>(&j, Some("https://jellyfin.example")).unwrap().item();
        assert_eq!(i.media_type, "movie");
        assert_eq!(i.id, "abc123");
        assert_eq!(i.content_rating.and_then(|r| r.min_age), Some(13));
        assert_eq!(i.fields["rating"], 8.0);
        assert_eq!(i.fields["runtime"], 155);
        assert_eq!(i.fields["studio"], json!(["Legendary", "Warner Bros."]), "each of its studios, a tag");
        assert_eq!(i.external_ids.get("tmdb").map(String::as_str), Some("438631"));
        assert_eq!(i.external_ids.get("imdb").map(String::as_str), Some("tt1160419"));
        assert_eq!(i.link.as_deref(), Some("https://jellyfin.example/web/index.html#!/details?id=abc123"));
        assert_eq!(i.image.as_deref(), Some("plugin-image:abc123/Primary"));
        let declared: Vec<String> = fields(&[]).into_iter().map(|f| f.id).collect();
        assert!(i.fields.keys().all(|k| declared.contains(k)));
    }

    #[tokio::test]
    async fn library_calendar_search_and_recent_fill_work_end_to_end() {
        let payload = json!({
            "Items": [
                {
                    "Id": "m1", "Name": "Arrival", "Type": "Movie", "ProductionYear": 2016,
                    "DateCreated": "2026-11-20T12:00:00Z", "OfficialRating": "PG-13",
                    "ImageTags": {"Primary": "p1"}
                },
                {
                    "Id": "s1", "Name": "Severance", "Type": "Series", "ProductionYear": 2022,
                    "DateCreated": "2026-10-01T12:00:00Z", "OfficialRating": "TV-MA"
                },
                {
                    "Id": "x1", "Name": "Ignored Track", "Type": "Audio"
                }
            ]
        })
        .to_string();
        let up = Upstream::start(move |asked| {
            if !token_is_good(asked) {
                return Answer::status(401);
            }
            if asked.is("GET", "/System/Info") {
                return Answer::text("application/json", r#"{"Version":"10.10.3","ServerName":"Home"}"#);
            }
            Answer::text("application/json", payload.clone())
        })
        .await;
        let url = up.url().to_owned();
        let plugin = TestClient::default();
        let cfg = Config {
            url: url.clone(),
            api_key: "good".into(),
            public_url: Some("https://jf.example".into()),
            user_id: Some("u1".into()),
            media_root: None,
        };

        let ok = plugin.check_upstream(&cfg).await;
        assert!(ok.ok && ok.message == "Home (Jellyfin v10.10.3)", "{ok:?}");
        let bad = plugin
            .check_upstream(&Config {
                api_key: "wrong".into(),
                ..Config { url: url.clone(), api_key: String::new(), public_url: None, user_id: None, media_root: None }
            })
            .await;
        assert!(!bad.ok && bad.message.contains("API key"), "{bad:?}");

        let lib = plugin.library(&cfg, LibraryQuery::default()).await.unwrap();
        assert_eq!(lib.len(), 2);
        assert!(plugin.library(&cfg, LibraryQuery::of("book")).await.unwrap().is_empty());

        let entry = palantarr_sdk::testing::one_dated(&plugin, &cfg, CalendarQuery::month(2026, 11).unwrap()).await;
        assert_eq!(entry.id, "added:m1");

        let hits =
            plugin.search(&cfg, SearchQuery { q: "arr".into(), media_type: Some("movie".into()) }).await.unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits[0].in_library);

        let palantarr_sdk::FillData::List { items } = plugin.fill(&cfg, "recent", Default::default()).await.unwrap()
        else {
            panic!("expected list")
        };
        assert_eq!(items.len(), 2, "films and series only");
        assert_eq!(items[0].title, "Arrival");
        assert!(matches!(plugin.fill(&cfg, "nope", Default::default()).await, Err(PluginError::BadRequest(_))));
    }

    #[tokio::test]
    async fn artwork_resolve_and_image_proxy_cover_backdrop_and_logo() {
        let payload = json!({
            "Items": [{
                "Id": "jf-42", "Name": "Dune", "Type": "Movie",
                "ImageTags": {"Primary": "p1", "Logo": "l1"},
                "BackdropImageTags": ["b1"],
                "ProviderIds": {"Tmdb": "438631", "Imdb": "tt1160419"}
            }]
        })
        .to_string();
        let up = Upstream::start(move |asked| {
            if !token_is_good(asked) {
                return Answer::status(401);
            }
            if asked.is("GET", "/Items/jf-42/Images/Primary") && asked.query.starts_with("maxWidth=250") {
                return Answer::text("application/json", "jf-thumb");
            }
            if asked.is("GET", "/Items/jf-42/Images/Backdrop") && asked.query.starts_with("maxWidth=1920") {
                return Answer::text("application/json", "jf-backdrop");
            }
            if asked.is("GET", "/Items/jf-42/Images/") {
                return Answer::status(404);
            }
            Answer::text("application/json", payload.clone())
        })
        .await;
        let url = up.url().to_owned();
        let plugin = TestClient::default();
        let cfg = Config { url, api_key: "good".into(), public_url: None, user_id: None, media_root: None };

        let resolved = plugin
            .artwork_resolve(
                &cfg,
                testing::tmdb_artwork(
                    "movie",
                    "438631",
                    &[ArtworkRole::Cover, ArtworkRole::Backdrop, ArtworkRole::Logo],
                ),
            )
            .await
            .unwrap();
        assert_eq!(resolved[0].roles.get(&ArtworkRole::Cover).map(String::as_str), Some("jf-42/Primary"));
        assert_eq!(resolved[0].roles.get(&ArtworkRole::Backdrop).map(String::as_str), Some("jf-42/Backdrop"));
        assert_eq!(resolved[0].roles.get(&ArtworkRole::Logo).map(String::as_str), Some("jf-42/Logo"));

        let thumb = plugin.image(&cfg, "jf-42/Primary", ImageSize::Thumb).await.unwrap().unwrap();
        assert_eq!(thumb.body, b"jf-thumb");
        let bd = plugin.image(&cfg, "jf-42/Backdrop", ImageSize::Full).await.unwrap().unwrap();
        assert_eq!(bd.body, b"jf-backdrop");
        assert!(plugin.image(&cfg, "jf-42/Unknown", ImageSize::Card).await.unwrap().is_none());
        assert!(plugin.image(&cfg, "../bad/Primary", ImageSize::Card).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn one_title_is_looked_up_with_its_rating() {
        let up = Upstream::start(|asked| {
            let items = match asked.query_value("Ids").as_deref() {
                Some("jf-1") => json!([{ "Id": "jf-1", "Name": "Dune", "Type": "Movie", "OfficialRating": "R" }]),
                Some("ep-1") => json!([{ "Id": "ep-1", "Name": "Pilot", "Type": "Episode" }]),
                _ => json!([]),
            };
            Answer::json(json!({ "Items": items }))
        })
        .await;
        let c =
            Config { url: up.url().into(), api_key: "good".into(), public_url: None, user_id: None, media_root: None };
        let plugin = TestClient::default();
        let found = plugin.item(&c, "movie", "jf-1").await.unwrap().unwrap();
        assert_eq!((found.title.as_str(), found.content_rating.unwrap().min_age), ("Dune", Some(17)));
        for (media_type, id) in [("series", "jf-1"), ("movie", "ep-1"), ("movie", "gone")] {
            assert!(plugin.item(&c, media_type, id).await.unwrap().is_none(), "no {media_type} {id}");
        }
        assert!(plugin.item(&c, "movie", "../x").await.is_err());
    }
}
