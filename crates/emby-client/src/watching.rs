//! The brokered `discover`, `discover.personal` and `progress`: what's new on
//! the server, what it recommends its account, and what that watched and how far.

use async_trait::async_trait;
use palantarr_media_server::Gets;
use palantarr_media_server::video::TYPES;
use palantarr_media_server::watching::{discover_recent, discover_recommended, progress_of};
use palantarr_sdk::integration::Watching;
use palantarr_sdk::{DiscoverItem, ProgressItem, ProgressQuery, runtime::PluginError};
use palantarr_titles::media_type::MOVIE;
use serde_json::Value;

use crate::{
    Client, Config, ITEM_FIELDS, Server,
    upstream::{ItemsResponse, Recommendation, ServerItem, title},
};

/// How many films are read at once, the last played first.
const PLAYED_PAGE: usize = 100;

#[async_trait]
impl<S: Server> Watching for Client<S> {
    async fn discover(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        discover_recent(payload, &TYPES, |req, limit| async move {
            let Some(types) = Self::include_types(req.media_type.as_deref().map(str::trim).filter(|s| !s.is_empty()))
            else {
                return Ok(vec![]);
            };
            let query = [
                ("IncludeItemTypes", types.to_owned()),
                ("Recursive", "true".into()),
                ("Fields", ITEM_FIELDS.into()),
                ("SortBy", "DateCreated".into()),
                ("SortOrder", "Descending".into()),
                ("Limit", limit.to_string()),
            ];
            let resp: ItemsResponse = self.get(c, &Self::items_path(c), &query).await?;
            Ok(discover_items::<S>(resp.items.iter(), c).collect())
        })
        .await
    }

    /// Recommends films, and nothing else.
    async fn discover_personal(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        discover_recommended(payload, &[MOVIE], |_, limit| self.recommended(c, limit)).await
    }

    async fn progress(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        progress_of(&payload, async |q: ProgressQuery| {
            if q.taken_up && q.items().is_none() {
                return Ok(self.taken_up(c).await?.iter().filter_map(to_progress_item::<S>).collect());
            }
            let mut query = vec![
                ("IncludeItemTypes", "Movie,Series".to_owned()),
                ("Fields", Self::watched("ProviderIds,UserData,MediaSources")),
            ];
            match q.items() {
                // Only some: those that could be this server's, by id.
                Some(ids) => {
                    let ids: Vec<&str> = ids.iter().map(String::as_str).filter(|id| S::is_own_id(id)).collect();
                    if ids.is_empty() {
                        return Ok(vec![]);
                    }
                    query.push(("Ids", ids.join(",")));
                }
                None => query.push(("Recursive", "true".into())),
            }
            let resp: ItemsResponse = self.get(c, &Self::items_path(c), &query).await?;
            Ok(resp.items.iter().filter_map(to_progress_item::<S>).collect())
        })
        .await
    }
}

impl<S: Server> Client<S> {
    /// The films its account played, and every series: the server sorts films
    /// by when they were last played, so they're read until one never was,
    /// with those marked played but not when. A series has no such date.
    async fn taken_up(&self, c: &Config) -> Result<Vec<ServerItem>, PluginError> {
        let path = Self::items_path(c);
        let of = |types: &str, fields: &str, more: &[(&'static str, String)]| {
            let mut query = vec![
                ("IncludeItemTypes", types.to_owned()),
                ("Fields", Self::watched(fields)),
                ("Recursive", "true".into()),
            ];
            query.extend_from_slice(more);
            query
        };
        let films = |more: &[(&'static str, String)]| of("Movie", "ProviderIds,UserData,MediaSources", more);
        let mut all = self.get::<ItemsResponse>(c, &path, &of("Series", "ProviderIds,UserData", &[])).await?.items;
        all.extend(self.get::<ItemsResponse>(c, &path, &films(&[("Filters", "IsPlayed".into())])).await?.items);
        let mut lasts = std::collections::HashSet::new();
        for page in 0.. {
            let latest = films(&[
                ("SortBy", "DatePlayed".into()),
                ("SortOrder", "Descending".into()),
                ("StartIndex", (page * PLAYED_PAGE).to_string()),
                ("Limit", PLAYED_PAGE.to_string()),
            ]);
            let films = self.get::<ItemsResponse>(c, &path, &latest).await?.items;
            let dated = |f: &ServerItem| f.user_data.as_ref().is_some_and(|u| u.last_played_date.is_some());
            // A page answered again is the end too.
            let more =
                films.len() == PLAYED_PAGE && films.last().is_some_and(|f| dated(f) && lasts.insert(f.id.clone()));
            all.extend(films.into_iter().filter(dated));
            if !more {
                break;
            }
        }
        let mut seen = std::collections::HashSet::new();
        all.retain(|i| seen.insert(i.id.clone()));
        Ok(all)
    }

    /// The server's own film recommendations, its categories in its order, each
    /// film once.
    async fn recommended(&self, c: &Config, limit: usize) -> Result<Vec<DiscoverItem>, PluginError> {
        let mut query = vec![("fields", ITEM_FIELDS.into()), ("itemLimit", limit.to_string())];
        query.extend(c.user_id.iter().filter(|u| !u.is_empty()).map(|u| ("userId", u.clone())));
        let categories: Vec<Recommendation> = self.get(c, "Movies/Recommendations", &query).await?;
        let mut seen = std::collections::HashSet::new();
        Ok(discover_items::<S>(categories.iter().flat_map(|r| &r.items).filter(|j| seen.insert(j.id.clone())), c)
            .take(limit)
            .collect())
    }
}

/// The films and series of `items`, as `discover` lists them.
fn discover_items<'a, S: Server>(
    items: impl Iterator<Item = &'a ServerItem>,
    c: &Config,
) -> impl Iterator<Item = DiscoverItem> {
    items.filter_map(|j| Some(title::<S>(j, c.public_url.as_deref())?.discover_item()))
}

fn to_progress_item<S: Server>(j: &ServerItem) -> Option<ProgressItem> {
    let t = title::<S>(j, None)?;
    let (watched, play_count, last_played_at, position) = match j.user_data.as_ref() {
        Some(u) => (
            u.played,
            u.play_count,
            u.last_played_date,
            u.played_percentage.and_then(|p| ProgressItem::partly(p, 100.0)),
        ),
        None => (false, 0, None, None),
    };
    let size = j.media_sources.iter().filter_map(|s| s.size).sum();
    Some(t.progress(watched, position, play_count, last_played_at, size))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_media_server::testing;
    use palantarr_sdk::testing::{Answer, Upstream};
    use serde_json::json;

    use super::*;
    use crate::tests::{TestClient, token_is_good};

    const DUNE_PART_TWO: &str = "4b6a1d2e3f40a1b2c3d4e5f60718293a";

    /// A Jellyfin with recommendations, a recently added film and a
    /// watched film and a part-watched series; and the config that reaches it.
    async fn watching_upstream() -> (Upstream, Config) {
        let up = Upstream::start(move |asked| {
            if !token_is_good(asked) {
                return Answer::status(401);
            }
            if asked.is("GET", "/Movies/Recommendations") {
                // Jellyfin's categories, in its order; a film in two is listed once.
                let arrival = json!({
                    "Id": "jf-rec-1",
                    "Name": "Arrival",
                    "Type": "Movie",
                    "ProductionYear": 2016,
                    "Overview": "Linguist meets aliens.",
                    "ImageTags": {"Primary": "p1"},
                    "ProviderIds": {"Tmdb": "329865", "Imdb": "tt2543164"}
                });
                return Answer::json(json!([
                    {"BaselineItemName": "Dune", "RecommendationType": "SimilarToRecentlyPlayed", "Items": [
                        arrival, {"Id": "jf-rec-2", "Name": "Heat", "Type": "Movie"}
                    ]},
                    {"BaselineItemName": "Denis Villeneuve", "RecommendationType": "HasDirectorFromRecentlyPlayed", "Items": [
                        arrival, {"Id": "jf-rec-3", "Name": "Sicario", "Type": "Movie"}
                    ]}
                ]));
            }
            if let Some(ids) = asked.query_value("Ids") {
                // Jellyfin's ids are GUIDs: it has the one, not the other.
                let has = ids.split(',').filter(|id| *id == DUNE_PART_TWO).map(|id| {
                    json!({"Id": id, "Name": "Dune: Part Two", "Type": "Movie",
                        "UserData": {"Played": false, "PlayCount": 0, "PlayedPercentage": 50.0}})
                });
                return Answer::json(json!({ "Items": has.collect::<Vec<_>>() }));
            }
            if asked.query.contains("MediaSources") {
                return Answer::json(json!({
                    "Items": [
                        {
                            "Id": "jf-1",
                            "Name": "Dune",
                            "Type": "Movie",
                            "ProviderIds": {"Tmdb": "438631", "Imdb": "tt1160419"},
                            "UserData": {
                                "Played": true,
                                "PlayCount": 2,
                                "LastPlayedDate": "2026-10-15T20:00:00Z"
                            },
                            "MediaSources": [{"Size": 4_000_000_000u64}, {"Size": 500_000_000u64}]
                        },
                        {
                            "Id": "jf-2",
                            "Name": "Silo",
                            "Type": "Series",
                            "ProviderIds": {"Tvdb": "403245"},
                            "UserData": {"Played": false, "PlayCount": 0, "PlayedPercentage": 37.5}
                        }
                    ]
                }));
            }
            Answer::json(json!({
                "Items": [{
                    "Id": "jf-new-1",
                    "Name": "Dune",
                    "Type": "Movie",
                    "ProductionYear": 2021,
                    "ImageTags": {"Primary": "p2"},
                    "ProviderIds": {"Tmdb": "438631"}
                }]
            }))
        })
        .await;
        let cfg = Config {
            url: up.url().to_owned(),
            api_key: "good".into(),
            public_url: Some("https://jf.example".into()),
            user_id: Some("u1".into()),
            media_root: None,
        };
        (up, cfg)
    }

    /// What Jellyfin recommends comes from what its account watched: never
    /// in `discover`, which anyone is shown.
    #[tokio::test]
    async fn discover_lists_the_recent_and_the_recommended_are_its_accounts() {
        let (up, cfg) = watching_upstream().await;
        let suggested = ["Arrival", "Heat", "Sicario"];
        let (anyones, its) = testing::discovered(&TestClient::default(), &cfg, &["Dune"], &suggested).await;
        assert_eq!(anyones["lists"][0]["items"][0]["external_ids"]["tmdb"], "438631");
        assert_eq!(its["lists"][0]["items"][0]["external_ids"]["imdb"], "tt2543164");
        let asked: Vec<_> = up.asked().into_iter().filter(|a| a.path == "/Movies/Recommendations").collect();
        assert_eq!(asked.len(), 1, "for its account alone");
        assert_eq!(asked[0].query_value("userId").as_deref(), Some("u1"));
    }

    #[tokio::test]
    async fn discover_narrows_to_the_list_and_media_type_asked() {
        let (_up, cfg) = watching_upstream().await;
        let plugin = TestClient::default();
        let recommended = json!({"list": "recommended", "media_type": "movie", "limit": 2});
        assert_eq!(testing::lists(&plugin.discover(&cfg, recommended.clone()).await.unwrap()), []);
        let two = testing::lists(&plugin.discover_personal(&cfg, recommended).await.unwrap());
        assert_eq!((two.len(), two[0].1.len()), (1, 2));
        // Jellyfin recommends films only: a series has no recommended list.
        for none in [json!({"media_type": "series"}), json!({"list": "recent"})] {
            assert_eq!(testing::lists(&plugin.discover_personal(&cfg, none).await.unwrap()), []);
        }
        for none in [json!({"list": "trending"}), json!({"media_type": "book"})] {
            assert_eq!(testing::lists(&plugin.discover(&cfg, none).await.unwrap()), []);
        }
        assert!(matches!(plugin.discover(&cfg, json!({"list": "nope"})).await, Err(PluginError::BadRequest(_))));
    }

    #[tokio::test]
    async fn progress_of_some_titles_reads_only_theirs() {
        let (up, cfg) = watching_upstream().await;
        let plugin = TestClient::default();
        let other = "0f0e0d0c-0b0a-0908-0706-050403020100";
        let asked = json!({"media_type": "movie", "items": [DUNE_PART_TWO, other, "10"]});
        let got = plugin.progress(&cfg, asked).await.unwrap();
        let items = got["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{got}");
        assert_eq!((&items[0]["item_id"], &items[0]["position"]), (&json!(DUNE_PART_TWO), &json!(0.5)));
        let asked = up.asked();
        assert_eq!(asked.len(), 1, "one call, for the titles alone");
        assert_eq!(asked[0].query_value("Ids"), Some(format!("{DUNE_PART_TWO},{other}")), "a GUID or none");
        assert!(asked[0].query_value("Recursive").is_none(), "not the whole library");
        let none = plugin.progress(&cfg, json!({"items": ["10"]})).await.unwrap();
        assert_eq!(none["items"], json!([]));
        assert_eq!(up.asked().len(), 1, "no GUID asked, Jellyfin isn't");
    }

    /// Five thousand films, 150 of them played, the first without a date.
    #[tokio::test]
    async fn what_was_taken_up_is_read_without_the_rest_of_the_films() {
        let up = Upstream::start(|asked| {
            let film = |n: usize| {
                let played = json!({"Played": n.is_multiple_of(2), "PlayCount": 1, "PlayedPercentage": 40.0,
                    "LastPlayedDate": (n > 0).then_some("2026-10-15T20:00:00Z")});
                let data = if n < 150 { played } else { json!({"Played": false, "PlayCount": 0}) };
                json!({"Id": format!("f{n}"), "Name": format!("Film {n}"), "Type": "Movie", "UserData": data})
            };
            let asks = |name: &str| asked.query_value(name);
            let items: Vec<_> = if asks("IncludeItemTypes").as_deref() == Some("Series") {
                vec![json!({"Id": "s1", "Name": "Silo", "Type": "Series", "UserData": {"PlayedPercentage": 37.5}})]
            } else if asks("Filters").as_deref() == Some("IsPlayed") {
                (0..150).step_by(2).map(film).collect()
            } else {
                assert_eq!(
                    (asks("SortBy").as_deref(), asks("SortOrder").as_deref()),
                    (Some("DatePlayed"), Some("Descending"))
                );
                let at = |name: &str| asks(name).unwrap().parse::<usize>().unwrap();
                // Undated last, as Jellyfin has them.
                (1..5_000).chain([0]).skip(at("StartIndex")).take(at("Limit")).map(film).collect()
            };
            Answer::json(json!({ "Items": items }))
        })
        .await;
        let (_other, cfg) = watching_upstream().await;
        let cfg = Config { url: up.url().to_owned(), ..cfg };
        let got = TestClient::default().progress(&cfg, json!({"taken_up": true})).await.unwrap();
        let ids: std::collections::BTreeSet<_> =
            got["items"].as_array().unwrap().iter().map(|i| i["item_id"].as_str().unwrap().to_owned()).collect();
        let expected = (0..150).map(|n| format!("f{n}")).chain(["s1".to_owned()]).collect();
        assert_eq!(ids, expected);
        assert_eq!(got["items"].as_array().unwrap().len(), 151, "each once");
        assert_eq!(up.asked().len(), 4, "the series, the played, and two pages of the last played");
    }

    #[tokio::test]
    async fn progress_reports_what_was_watched_and_how_far() {
        let (_up, cfg) = watching_upstream().await;
        let plugin = TestClient::default();
        let w_items = palantarr_sdk::testing::progressed(&plugin, &cfg).await;
        assert_eq!(w_items.len(), 2);
        assert_eq!(w_items[0]["item_id"], "jf-1");
        assert_eq!(w_items[0]["finished"], true);
        assert_eq!(w_items[0]["count"], 2);
        assert_eq!(w_items[0]["last_at"], "2026-10-15T20:00:00Z");
        assert_eq!(w_items[0]["size_bytes"], 4_500_000_000u64);
        assert_eq!(w_items[0]["external_ids"]["tmdb"], "438631");
        assert_eq!(w_items[1]["finished"], false);
        assert_eq!(w_items[1]["count"], 0);
        assert_eq!(w_items[1]["position"], 0.375, "partly played");
        assert!(w_items[1].get("size_bytes").is_none());
    }
}
