//! Titles by tag (`catalogue.tagged`): a person's (`director`, `cast`,
//! `author`), a company's (`studio`), a collection's and a genre's, as a
//! lookup tags them. TMDB knows no other prefix.

use palantarr_catalogue::{newest_first, same_name};
use palantarr_sdk::{CatalogueTaggedRequest, CatalogueTitle, runtime::PluginError};
use palantarr_titles::media_type::{MOVIE, SERIES};
use serde::Deserialize;

use super::{GENRES, PagedResults, Tmdb, TmdbConfig, TmdbSearchDto, normalize_search_dto};

/// Where TMDB lists each media type's titles, and the date they're dated by.
const DISCOVERED: [(&str, &str, &str); 2] =
    [(MOVIE, "discover/movie", "primary_release_date"), (SERIES, "discover/tv", "first_air_date")];

/// A person, company or collection TMDB found by name.
#[derive(Debug, Default, Deserialize)]
struct TmdbNamedId {
    id: u64,
    #[serde(default)]
    name: String,
}

/// One of a person's credits: a title, and their part in it.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct TmdbCredit {
    #[serde(flatten)]
    title: TmdbSearchDto,
    #[serde(default)]
    job: String,
    #[serde(default)]
    department: String,
}

/// A person's titles, films and shows: those they appear in, and their
/// part in the others.
#[derive(Debug, Default, Deserialize)]
struct TmdbPersonCredits {
    #[serde(default)]
    cast: Vec<TmdbSearchDto>,
    #[serde(default)]
    crew: Vec<TmdbCredit>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbCollection {
    #[serde(default)]
    parts: Vec<TmdbSearchDto>,
}

impl Tmdb {
    /// The titles carrying `req`'s tag, newest first; each question's
    /// answer cached as a lookup is.
    pub(crate) async fn tagged_with(
        &self,
        cfg: &TmdbConfig,
        req: &CatalogueTaggedRequest,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        if !req.wants_media(MOVIE) && !req.wants_media(SERIES) {
            return Ok(vec![]);
        }
        let since = req.since.map(|d| d.to_string()).unwrap_or_default();
        let asked = req.media_type.as_deref().unwrap_or_default();
        let key = format!("tagged:{}:{}:{asked}:{since}", req.prefix, req.value.to_lowercase());
        let fetched = async { self.tagged_fresh(cfg, req).await.map(Some) };
        Ok(self.cache.kept(&key, cfg.cache_ttl_hours, fetched).await?.unwrap_or_default())
    }

    async fn tagged_fresh(
        &self,
        cfg: &TmdbConfig,
        req: &CatalogueTaggedRequest,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        let titles = match req.prefix.as_str() {
            "director" | "cast" | "author" => self.persons_titles(cfg, req).await?,
            "studio" => self.studios_titles(cfg, req).await?,
            "collection" => self.collections_films(cfg, req).await?,
            "genre" => {
                let genre = |mt: &str| genre_id(&req.value, mt).map(|id| ("with_genres", id.to_string()));
                self.discovered(cfg, req, genre).await?
            }
            _ => vec![],
        };
        Ok(newest_first(titles.into_iter().filter(|t| req.wants_media(&t.media_type)).collect()))
    }

    /// The ids of what TMDB's `search/<kind>` finds named `name`, case
    /// aside, best match first: none rather than a guess.
    async fn named(&self, cfg: &TmdbConfig, kind: &str, name: &str) -> Result<Vec<u64>, PluginError> {
        let found: PagedResults<TmdbNamedId> =
            self.tmdb_get(cfg, &format!("search/{kind}"), &[("query".into(), name.into())]).await?;
        Ok(exactly(found.results, name))
    }

    /// The titles of every company named as `req` names one (TMDB has
    /// several of one name).
    async fn studios_titles(
        &self,
        cfg: &TmdbConfig,
        req: &CatalogueTaggedRequest,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        let ids = self.named(cfg, "company", &req.value).await?;
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let any = ids.iter().map(u64::to_string).collect::<Vec<_>>().join("|");
        self.discovered(cfg, req, |_| Some(("with_companies", any.clone()))).await
    }

    /// The titles of the person `req` names, by their part in them.
    async fn persons_titles(
        &self,
        cfg: &TmdbConfig,
        req: &CatalogueTaggedRequest,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        let Some(&id) = self.named(cfg, "person", &req.value).await?.first() else {
            return Ok(vec![]);
        };
        let credits: TmdbPersonCredits = self.tmdb_get(cfg, &format!("person/{id}/combined_credits"), &[]).await?;
        Ok(credited(&req.prefix, credits))
    }

    /// The films of the collection `req` names.
    async fn collections_films(
        &self,
        cfg: &TmdbConfig,
        req: &CatalogueTaggedRequest,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        if !req.wants_media(MOVIE) {
            return Ok(vec![]);
        }
        let Some(&id) = self.named(cfg, "collection", &req.value).await?.first() else {
            return Ok(vec![]);
        };
        let collection: TmdbCollection = self.tmdb_get(cfg, &format!("collection/{id}"), &[]).await?;
        Ok(collection.parts.into_iter().filter_map(|d| normalize_search_dto(d, MOVIE)).collect())
    }

    /// Each media type's titles `req` asks for that TMDB's discover lists
    /// by `filter` (a parameter and its value; none, none asked), newest
    /// first and out since its date: one call a media type.
    async fn discovered(
        &self,
        cfg: &TmdbConfig,
        req: &CatalogueTaggedRequest,
        filter: impl Fn(&str) -> Option<(&'static str, String)>,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        let mut titles = vec![];
        for (mt, path, dated) in DISCOVERED {
            let Some((by, value)) = filter(mt).filter(|_| req.wants_media(mt)) else { continue };
            let mut params = vec![(by.into(), value), ("sort_by".into(), format!("{dated}.desc"))];
            if let Some(since) = req.since {
                params.push((format!("{dated}.gte"), since.to_string()));
            }
            let page: PagedResults<TmdbSearchDto> = self.tmdb_get(cfg, path, &params).await?;
            titles.extend(page.results.into_iter().filter_map(|d| normalize_search_dto(d, mt)));
        }
        Ok(titles)
    }
}

/// Of `found`, the ids of those named `name`, case aside.
fn exactly(found: Vec<TmdbNamedId>, name: &str) -> Vec<u64> {
    found.into_iter().filter(|f| same_name(&f.name, name)).map(|f| f.id).collect()
}

/// Whether `credit` is one a person's `prefix` tags a title by, as a
/// lookup tags it: a film they directed (`director`), a film they wrote or
/// a show they created (`author`).
fn credited_as(prefix: &str, credit: &TmdbCredit) -> bool {
    match (prefix, credit.title.media_type.as_deref()) {
        ("director", Some("movie")) => credit.job == "Director",
        ("author", Some("movie")) => credit.department == "Writing",
        ("author", Some("tv")) => credit.department == "Creator",
        _ => false,
    }
}

/// Whether a crew credit, as TMDB answers it, is one a prefix reads: all a
/// recording of a person's crew credits keeps.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn crew_read(credit: &serde_json::Value) -> bool {
    serde_json::from_value::<TmdbCredit>(credit.clone())
        .is_ok_and(|c| credited_as("director", &c) || credited_as("author", &c))
}

/// A person's titles their `credits` tag with `prefix`: those they appear
/// in (`cast`), or their part in.
fn credited(prefix: &str, credits: TmdbPersonCredits) -> Vec<CatalogueTitle> {
    let titles = match prefix {
        "cast" => credits.cast,
        _ => credits.crew.into_iter().filter(|c| credited_as(prefix, c)).map(|c| c.title).collect(),
    };
    titles.into_iter().filter_map(|d| normalize_search_dto(d, MOVIE)).collect()
}

/// TMDB's id of the genre `name` (case aside) of `media_type`'s.
fn genre_id(name: &str, media_type: &str) -> Option<u64> {
    let of_it = |(_, _, film, show): &(u32, &str, bool, bool)| if media_type == MOVIE { *film } else { *show };
    GENRES.iter().find(|g| g.1.eq_ignore_ascii_case(name.trim()) && of_it(g)).map(|g| u64::from(g.0))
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

    /// A made-up TMDB: Ada Vance, the studio Northlight (two of that name), the Orbit Line
    /// collection, and each discover list one title.
    fn answer(asked: &Asked) -> Answer {
        let path = asked.path.as_str();
        Answer::json(match path {
            "/search/person" => {
                json!({ "results": [{ "id": 5, "name": "Ada Vancette" }, { "id": 6, "name": "ada vance" }] })
            }
            "/person/6/combined_credits" => json!({
                "cast": [{ "id": 1, "media_type": "movie", "title": "Stage Left", "release_date": "2019-01-01" }],
                "crew": [
                    { "id": 2, "media_type": "movie", "title": "Orbit Line", "release_date": "2021-03-04", "job": "Director", "department": "Directing" },
                    { "id": 2, "media_type": "movie", "title": "Orbit Line", "release_date": "2021-03-04", "job": "Screenplay", "department": "Writing" },
                    { "id": 3, "media_type": "tv", "name": "Harbour Watch", "first_air_date": "2023-01-01", "job": "Director", "department": "Directing" },
                    { "id": 3, "media_type": "tv", "name": "Harbour Watch", "first_air_date": "2023-01-01", "job": "Writer", "department": "Writing" },
                    { "id": 4, "media_type": "tv", "name": "Night Shift", "first_air_date": "2024-02-02", "job": "Creator", "department": "Creator" },
                    { "id": 5, "media_type": "movie", "title": "Quiet Hours", "job": "Producer", "department": "Production" },
                    { "id": 6, "media_type": "movie", "title": "Paper Moons", "job": "Director", "department": "Directing" }
                ]
            }),
            "/search/company" => json!({ "results": [
                { "id": 9, "name": "Northlight" }, { "id": 8, "name": "Northlight Films" }, { "id": 10, "name": "NORTHLIGHT" }
            ] }),
            "/search/collection" => json!({ "results": [{ "id": 20, "name": "Orbit Line Collection" }] }),
            "/collection/20" => json!({ "parts": [
                { "id": 2, "media_type": "movie", "title": "Orbit Line", "release_date": "2021-03-04" },
                { "id": 7, "media_type": "movie", "title": "Orbit Line II", "release_date": "2024-06-07" }
            ] }),
            "/discover/movie" => {
                json!({ "results": [{ "id": 11, "title": "Dust Road", "release_date": "2025-01-01" }] })
            }
            "/discover/tv" => json!({ "results": [{ "id": 12, "name": "Dust Town", "first_air_date": "2026-01-01" }] }),
            _ => json!({ "results": [] }),
        })
    }

    struct Fake {
        up: Upstream,
        t: Tmdb,
        c: TmdbConfig,
    }

    impl Fake {
        async fn start() -> Self {
            let up = Upstream::start(answer).await;
            let c = TmdbConfig {
                api_token: "k".into(),
                api_url: up.url().into(),
                image_base_url: "http://images".into(),
                language: "en-US".into(),
                region: None,
                cache_ttl_hours: catalogue_cache::DEFAULT_TTL_HOURS,
            };
            Self { up, t: Tmdb::default(), c }
        }

        /// The ids `payload` is answered with, each `<media type>/<id>`.
        async fn tagged(&self, payload: Value) -> Vec<String> {
            let got = brokered(&self.t, &self.c, "catalogue.tagged", payload).await.expect("answered");
            let items = got["items"].as_array().expect("items");
            items
                .iter()
                .map(|i| format!("{}/{}", i["media_type"].as_str().expect("text"), i["id"].as_str().expect("text")))
                .collect()
        }

        /// The paths it was asked, each with its query's `<name>=<value>`s
        /// that `names` names.
        fn asked(&self, names: &[&str]) -> Vec<String> {
            let with = |a: &Asked| {
                let q: Vec<String> =
                    names.iter().filter_map(|n| a.query_value(n).map(|v| format!("{n}={v}"))).collect();
                [a.path.clone()].into_iter().chain(q).collect::<Vec<_>>().join(" ")
            };
            self.up.asked().iter().map(with).collect()
        }
    }

    #[tokio::test]
    async fn a_persons_titles_are_the_films_they_directed_or_wrote_the_shows_they_created_or_those_they_are_in() {
        let f = Fake::start().await;
        let directed = f.tagged(json!({ "prefix": "director", "value": "Ada Vance" })).await;
        assert_eq!(directed, ["movie/6", "movie/2"], "films only, each once, the undated first");
        assert_eq!(f.asked(&["query"]), ["/search/person query=Ada Vance", "/person/6/combined_credits"]);
        let authored = f.tagged(json!({ "prefix": "author", "value": "Ada Vance" })).await;
        assert_eq!(authored, ["series/4", "movie/2"], "a show they created, not one they wrote for");
        let shows = f.tagged(json!({ "prefix": "author", "value": "ada vance", "media_type": "series" })).await;
        assert_eq!(shows, ["series/4"]);
        assert_eq!(f.tagged(json!({ "prefix": "cast", "value": "Ada Vance" })).await, ["movie/1"]);
        assert_eq!(f.up.asked().len(), 8, "two calls a question");
        f.tagged(json!({ "prefix": "director", "value": "ada vance" })).await;
        assert_eq!(f.up.asked().len(), 8, "a question asked again is answered from the cache");
        assert!(f.tagged(json!({ "prefix": "director", "value": "Ada" })).await.is_empty(), "no one by that name");
        assert_eq!(f.up.asked().len(), 9, "not a guess: their credits aren't asked");
    }

    #[tokio::test]
    async fn a_studios_and_a_genres_titles_are_discovered_newest_first_since_the_date_asked() {
        let f = Fake::start().await;
        let studio = f.tagged(json!({ "prefix": "studio", "value": "northlight", "since": "2024-01-01" })).await;
        assert_eq!(studio, ["series/12", "movie/11"]);
        let names =
            ["query", "with_companies", "with_genres", "sort_by", "primary_release_date.gte", "first_air_date.gte"];
        assert_eq!(
            f.asked(&names),
            [
                "/search/company query=northlight",
                "/discover/movie with_companies=9|10 sort_by=primary_release_date.desc primary_release_date.gte=2024-01-01",
                "/discover/tv with_companies=9|10 sort_by=first_air_date.desc first_air_date.gte=2024-01-01",
            ]
        );
        assert_eq!(f.tagged(json!({ "prefix": "genre", "value": "Horror" })).await, ["movie/11"], "a film genre");
        assert_eq!(f.tagged(json!({ "prefix": "genre", "value": "western" })).await, ["series/12", "movie/11"]);
        let tv = f.tagged(json!({ "prefix": "genre", "value": "Sci-Fi & Fantasy", "media_type": "movie" })).await;
        assert!(tv.is_empty(), "a show's genre, asked of films");
        assert!(f.tagged(json!({ "prefix": "narrator", "value": "Ada Vance" })).await.is_empty());
        assert!(f.tagged(json!({ "prefix": "genre", "value": "Horror", "media_type": "book" })).await.is_empty());
        assert_eq!(
            f.asked(&["with_genres"])[3..],
            ["/discover/movie with_genres=27", "/discover/movie with_genres=37", "/discover/tv with_genres=37"],
            "one call a media type; none for what TMDB has none of"
        );
    }

    #[tokio::test]
    async fn a_collections_titles_are_its_films() {
        let f = Fake::start().await;
        let films = f.tagged(json!({ "prefix": "collection", "value": "Orbit Line Collection" })).await;
        assert_eq!(films, ["movie/7", "movie/2"]);
        let none =
            f.tagged(json!({ "prefix": "collection", "value": "Orbit Line Collection", "media_type": "series" }));
        assert!(none.await.is_empty());
        assert_eq!(f.asked(&[]), ["/search/collection", "/collection/20"], "no shows in a collection: not asked");
    }

    #[test]
    fn a_recorded_persons_crew_credits_are_those_read() {
        let credit = |mt: &str, job: &str, department: &str| {
            crew_read(&json!({ "id": 1, "media_type": mt, "job": job, "department": department }))
        };
        assert!(credit("movie", "Director", "Directing") && credit("movie", "Writer", "Writing"));
        assert!(credit("tv", "Creator", "Creator"));
        assert!(!credit("tv", "Director", "Directing") && !credit("tv", "Writer", "Writing"));
        assert!(!credit("movie", "Producer", "Production"));
    }
}
