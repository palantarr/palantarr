//! Titles by tag (`catalogue.tagged`): a studio's games (those it
//! developed), a publisher's, a collection's (or else a franchise's) and a
//! genre's, as a lookup tags them. IGDB knows no other prefix.

use chrono::NaiveDate;
use palantarr_catalogue::{newest_first, same_name};
use palantarr_sdk::{CatalogueTaggedRequest, CatalogueTitle, runtime::PluginError};
use palantarr_titles::media_type::GAME;
use serde::Deserialize;

use super::{GAME_FIELDS, Igdb, IgdbConfig, IgdbGameDto, escape_apicalypse, normalize_game};

/// Where IGDB names what a prefix tags (its endpoint), and the games'
/// field holding it, with what else that part of a game says.
struct Source {
    named: &'static str,
    field: &'static str,
    part: &'static str,
}

/// What each prefix is found by, in order: the first that names it.
fn sources(prefix: &str) -> &'static [Source] {
    const COMPANY: &str = "involved_companies.company";
    match prefix {
        "studio" => &[Source { named: "companies", field: COMPANY, part: "involved_companies.developer = true" }],
        "publisher" => &[Source { named: "companies", field: COMPANY, part: "involved_companies.publisher = true" }],
        "collection" => &[
            Source { named: "collections", field: "collections", part: "" },
            Source { named: "franchises", field: "franchises", part: "" },
        ],
        "genre" => &[Source { named: "genres", field: "genres", part: "" }],
        _ => &[],
    }
}

/// Something IGDB found by name.
#[derive(Debug, Default, Deserialize)]
struct IgdbNamedId {
    id: u64,
    #[serde(default)]
    name: String,
}

impl Igdb {
    /// The games carrying `req`'s tag, newest first; each question's answer
    /// cached as a lookup is.
    pub(crate) async fn tagged_with(
        &self,
        cfg: &IgdbConfig,
        req: &CatalogueTaggedRequest,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        if !req.wants_media(GAME) || sources(&req.prefix).is_empty() {
            return Ok(vec![]);
        }
        let since = req.since.map(|d| d.to_string()).unwrap_or_default();
        let key = format!("tagged:{}:{}:{since}:{}", req.prefix, req.value.to_lowercase(), req.limit_or(20, 50));
        let fetched = async { self.tagged_fresh(cfg, req).await.map(Some) };
        Ok(self.cache.kept(&key, cfg.cache_ttl_hours, fetched).await?.unwrap_or_default())
    }

    /// One call to find what `req` names, then one for its games: the
    /// newest, out since its date, at most its limit.
    async fn tagged_fresh(
        &self,
        cfg: &IgdbConfig,
        req: &CatalogueTaggedRequest,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        let name = escape_apicalypse(&req.value);
        for source in sources(&req.prefix) {
            let params =
                vec![("fields".into(), "id,name".into()), ("where".into(), format!("name ~ \"{name}\"")), limit(50)];
            let found: Vec<IgdbNamedId> = self.apicalypse_post(cfg, source.named, &params).await?;
            let Some(filter) = games_filter(source, &exactly(found, &req.value), req.since) else { continue };
            let params = vec![
                ("fields".into(), GAME_FIELDS.into()),
                ("where".into(), filter),
                ("sort".into(), "first_release_date desc".into()),
                limit(req.limit_or(20, 50)),
            ];
            let games: Vec<IgdbGameDto> = self.apicalypse_post(cfg, "games", &params).await?;
            return Ok(newest_first(games.into_iter().map(normalize_game).collect()));
        }
        Ok(vec![])
    }
}

fn limit(n: usize) -> (String, String) {
    ("limit".into(), n.to_string())
}

/// Of `found`, the ids of those named `name`, case aside.
fn exactly(found: Vec<IgdbNamedId>, name: &str) -> Vec<u64> {
    found.into_iter().filter(|f| same_name(&f.name, name)).map(|f| f.id).collect()
}

/// The games `source`'s `ids` name, out on or after `since`: none, for no
/// ids.
fn games_filter(source: &Source, ids: &[u64], since: Option<NaiveDate>) -> Option<String> {
    if ids.is_empty() {
        return None;
    }
    let ids = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let mut filter = format!("{} = ({ids})", source.field);
    if !source.part.is_empty() {
        filter += &format!(" & {}", source.part);
    }
    if let Some(since) = since {
        let at = since.and_hms_opt(0, 0, 0).expect("midnight is a time of day").and_utc().timestamp();
        filter += &format!(" & first_release_date >= {at}");
    }
    Some(filter)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_catalogue::brokered;
    use palantarr_sdk::{
        catalogue_cache,
        testing::{Answer, Asked, Upstream},
    };
    use serde_json::{Value, json};

    use super::*;

    /// A made-up IGDB: two companies called Northlight, the franchise Orbit
    /// (no collection of that name), the genre Puzzle, and two games.
    fn answer(asked: &Asked) -> Answer {
        // `~`: equal, case aside.
        let named = |name: &str| asked.text().to_lowercase().contains(&format!("name ~ \"{}\"", name.to_lowercase()));
        Answer::json(match asked.path.as_str() {
            "/token" => json!({ "access_token": "t", "expires_in": 3600 }),
            "/companies" if named("Northlight") => json!([
                { "id": 3, "name": "Northlight" }, { "id": 4, "name": "Northlight Works" }, { "id": 5, "name": "NORTHLIGHT" }
            ]),
            "/franchises" if named("Orbit") => json!([{ "id": 8, "name": "Orbit" }]),
            "/genres" if named("Puzzle") => json!([{ "id": 9, "name": "Puzzle" }]),
            "/games" => json!([
                { "id": 1, "name": "Orbit Line", "first_release_date": 1_600_000_000 },
                { "id": 2, "name": "Orbit Line II" }
            ]),
            _ => json!([]),
        })
    }

    struct Fake {
        up: Upstream,
        g: Igdb,
        c: IgdbConfig,
    }

    impl Fake {
        async fn start() -> Self {
            let up = Upstream::start(answer).await;
            let c = IgdbConfig {
                client_id: "id".into(),
                client_secret: "secret".into(),
                auth_url: format!("{}/token", up.url()),
                api_url: up.url().into(),
                image_base_url: "http://images".into(),
                cache_ttl_hours: catalogue_cache::DEFAULT_TTL_HOURS,
            };
            Self { up, g: Igdb::default(), c }
        }

        /// The ids `payload` is answered with.
        async fn tagged(&self, payload: Value) -> Vec<String> {
            let got = brokered(&self.g, &self.c, "catalogue.tagged", payload).await.expect("answered");
            got["items"].as_array().expect("items").iter().map(|i| i["id"].as_str().expect("text").to_owned()).collect()
        }

        /// What IGDB was asked, each `<endpoint>: <where>`.
        fn asked(&self) -> Vec<String> {
            let queried = |a: &Asked| {
                let text = a.text();
                let filter = text.split("; ").find_map(|p| p.strip_prefix("where ")).unwrap_or_default().to_owned();
                format!("{}: {}", a.path.trim_start_matches('/'), filter.trim_end_matches(';'))
            };
            self.up.asked().iter().filter(|a| a.path != "/token").map(queried).collect()
        }
    }

    #[tokio::test]
    async fn a_studios_games_are_those_every_company_of_its_name_developed_newest_first() {
        let f = Fake::start().await;
        assert_eq!(f.tagged(json!({ "prefix": "studio", "value": "northlight" })).await, ["2", "1"], "undated first");
        let published = f.tagged(json!({ "prefix": "publisher", "value": "Northlight", "since": "2020-01-01" }));
        assert_eq!(published.await, ["2", "1"]);
        assert_eq!(
            f.asked(),
            [
                "companies: name ~ \"northlight\"",
                "games: involved_companies.company = (3,5) & involved_companies.developer = true",
                "companies: name ~ \"Northlight\"",
                "games: involved_companies.company = (3,5) & involved_companies.publisher = true & first_release_date >= 1577836800",
            ]
        );
        f.tagged(json!({ "prefix": "studio", "value": "Northlight" })).await;
        assert_eq!(f.asked().len(), 4, "a question asked again is answered from the cache");
    }

    #[tokio::test]
    async fn a_collections_games_are_its_or_else_its_franchises_and_a_genres_its() {
        let f = Fake::start().await;
        assert_eq!(f.tagged(json!({ "prefix": "collection", "value": "Orbit", "limit": 1 })).await, ["2"]);
        assert_eq!(f.tagged(json!({ "prefix": "genre", "value": "Puzzle" })).await, ["2", "1"]);
        assert!(f.tagged(json!({ "prefix": "genre", "value": "Puzzles" })).await.is_empty(), "none of that name");
        assert_eq!(
            f.asked(),
            [
                "collections: name ~ \"Orbit\"",
                "franchises: name ~ \"Orbit\"",
                "games: franchises = (8)",
                "genres: name ~ \"Puzzle\"",
                "games: genres = (9)",
                "genres: name ~ \"Puzzles\"",
            ]
        );
        assert!(f.tagged(json!({ "prefix": "director", "value": "Ada Vance" })).await.is_empty());
        assert!(f.tagged(json!({ "prefix": "genre", "value": "Puzzle", "media_type": "movie" })).await.is_empty());
        assert_eq!(f.asked().len(), 6, "no call for what IGDB has none of");
    }
}
