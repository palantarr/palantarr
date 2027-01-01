//! Bazarr's fills and dataset served as the server calls them, for a user:
//! the wanted titles asked of the policies, and a film's panel found by its
//! TMDB id among the films of its title.

#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_plugin_bazarr_integration::Bazarr;
use palantarr_sdk::testing::{Answer, Asked, Upstream};
use palantarr_sdk::{GRANT_HEADER, KEY_HEADER, USER_HEADER, USER_PERMISSIONS_HEADER, http, runtime};
use serde_json::{Value, json};

/// Two films of one title (a remake), one wanting subtitles, and a series'
/// episode wanting them.
fn bazarr(asked: &Asked) -> Answer {
    let film = |title: &str, radarr: i64, tmdb: &str, year: &str| {
        json!({ "title": title, "year": year, "radarrId": radarr, "tmdbId": tmdb,
                "subtitles": [{ "name": "English", "code2": "en" }],
                "missing_subtitles": [{ "name": format!("Spanish {year}"), "code2": "es" }] })
    };
    if asked.header("x-api-key") != Some("k1") {
        Answer::status(401)
    } else if asked.is("GET", "/api/movies/wanted") {
        Answer::json(json!({ "data": [
            { "title": "Dune", "radarrId": 2, "missing_subtitles": [{ "name": "English", "code2": "en" }] },
            { "title": "Hidden Film", "radarrId": 9, "missing_subtitles": [{ "name": "French", "code2": "fr" }] },
        ] }))
    } else if asked.is("GET", "/api/episodes/wanted") {
        Answer::json(json!({ "data": [
            { "seriesTitle": "Silo", "sonarrSeriesId": 7, "episode_number": "1x02", "missing_subtitles": [{ "name": "", "code2": "fr" }] },
            { "seriesTitle": "Hidden Show", "sonarrSeriesId": 8, "episode_number": "1x01", "missing_subtitles": [{ "name": "", "code2": "de" }] },
        ] }))
    } else if asked.is("GET", "/api/system/searches") {
        let q = asked.query_value("query").unwrap_or_default().to_lowercase();
        let found: Vec<Value> = [("Dune", 1, "1984"), ("Dune", 2, "2021"), ("Arrival", 3, "2016")]
            .into_iter()
            .filter(|(t, ..)| t.to_lowercase().contains(&q))
            .map(|(title, radarr, year)| json!({ "title": title, "year": year, "radarrId": radarr }))
            .chain(std::iter::once(json!({ "title": "Dune: Prophecy", "sonarrSeriesId": 4 })))
            .collect();
        Answer::json(found)
    } else if asked.is("GET", "/api/movies") {
        let all =
            [film("Dune", 1, "841", "1984"), film("Dune", 2, "438631", "2021"), film("Arrival", 3, "329865", "2016")];
        let ids: Vec<String> = asked
            .query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .filter(|(k, _)| matches!(*k, "radarrid[]" | "radarrid%5B%5D"))
            .map(|(_, v)| v.to_owned())
            .collect();
        Answer::json(
            json!({ "data": all.into_iter().filter(|m| ids.contains(&m["radarrId"].to_string())).collect::<Vec<_>>() }),
        )
    } else {
        Answer::status(404)
    }
}

/// The server: registration, the plugin's settings, and policies hiding the
/// titles Bazarr knows as 9 (a film) and 8 (a series).
fn server(bazarr_url: String) -> impl Fn(&Asked) -> Answer + Send + Sync + 'static {
    move |asked| {
        if asked.is("POST", "/api/v1/plugins") {
            Answer::json(json!({ "key": "bazarr-key", "settings_version": 1 }))
        } else if asked.is("GET", "/api/v1/settings/plugin") {
            Answer::json(json!({ "version": 1, "values": { "url": bazarr_url, "apiKey": "k1" } }))
        } else if asked.is("POST", "/api/v1/policy/check") {
            let items = asked.json();
            let allowed: Vec<bool> = items
                .as_array()
                .unwrap()
                .iter()
                .map(|i| {
                    !matches!(
                        (i["media_type"].as_str(), i["item_id"].as_str()),
                        (Some("movie"), Some("9")) | (Some("series"), Some("8"))
                    )
                })
                .collect();
            Answer::json(allowed)
        } else {
            Answer::status(404)
        }
    }
}

struct Harness {
    bazarr: Upstream,
    _server: Upstream,
    served: runtime::Served,
    url: String,
}

impl Harness {
    async fn start() -> Self {
        Self::with(bazarr).await
    }

    async fn with(bazarr: impl Fn(&Asked) -> Answer + Send + Sync + 'static) -> Self {
        let bazarr = Upstream::start(bazarr).await;
        let server = Upstream::start(server(bazarr.url().to_owned())).await;
        let bound = runtime::bind().await.unwrap();
        let url = bound.url.clone();
        let served = bound.serve(palantarr_sdk::integration::Integrated(Bazarr::default()), server.url(), None);
        served.host.register().await.unwrap();
        Harness { bazarr, _server: server, served, url }
    }

    /// `GET`s the plugin's `path` for Ada, who may browse.
    async fn get(&self, path: &str) -> Value {
        self.answer(path).await.json().unwrap()
    }

    async fn answer(&self, path: &str) -> http::Response {
        http::Client::new()
            .get(format!("{}{path}", self.url))
            .header(KEY_HEADER, "bazarr-key")
            .header(USER_HEADER, "ada@example.com")
            .header(GRANT_HEADER, "ada@example.com")
            .header(USER_PERMISSIONS_HEADER, "browse")
            .send()
            .await
            .unwrap()
    }
}

fn titles(items: &Value, key: &str) -> Vec<String> {
    items.as_array().unwrap().iter().map(|i| i[key].as_str().unwrap().to_owned()).collect()
}

#[tokio::test]
async fn wanted_subtitles_leave_out_what_the_user_s_policies_hide() {
    let h = Harness::start().await;
    let wanted = h.get("/v1/fills/wanted").await;
    assert_eq!(titles(&wanted["items"], "title"), ["Dune", "Silo"]);
    let rows = h.get("/v1/datasets/wanted").await;
    assert_eq!(titles(&rows["rows"], "title"), ["Dune", "Silo"]);
    h.served.stop();
}

#[tokio::test]
async fn wanted_subtitles_that_can_t_be_read_aren_t_shown_as_none() {
    for failing in ["/api/movies/wanted", "/api/episodes/wanted"] {
        let h = Harness::with(move |asked| if asked.is("GET", failing) { Answer::status(500) } else { bazarr(asked) });
        let h = h.await;
        assert_eq!(h.answer("/v1/fills/wanted").await.status(), 502, "{failing}");
        h.served.stop();
    }
}

#[tokio::test]
async fn a_film_s_panel_is_the_film_of_its_tmdb_id_asked_by_title() {
    let h = Harness::start().await;
    let panel = |id: &str, title: &str| {
        format!("/v1/fills/item-subtitles?media_type=movie&item_id={id}&title={}", title.replace(' ', "%20"))
    };
    let languages = |v: &Value| titles(&v["items"], "title");

    // Of the two films titled Dune, the one whose TMDB id is the item's.
    assert_eq!(languages(&h.get(&panel("438631", "Dune")).await), ["English", "Spanish 2021"]);
    assert_eq!(languages(&h.get(&panel("841", "dune")).await), ["English", "Spanish 1984"]);
    // An id that isn't a TMDB id, and a title two films share: neither guessed.
    assert!(languages(&h.get(&panel("plex-77", "Dune")).await).is_empty());
    // One film of the title: that one.
    assert_eq!(languages(&h.get(&panel("plex-77", "Arrival")).await), ["English", "Spanish 2016"]);
    // A film Bazarr doesn't have, and a series: nothing.
    assert!(languages(&h.get(&panel("1", "Solaris")).await).is_empty());
    assert!(languages(&h.get("/v1/fills/item-subtitles?media_type=series&item_id=4&title=Dune").await).is_empty());

    let every_film = h
        .bazarr
        .asked()
        .into_iter()
        .filter(|a| a.is("GET", "/api/movies") && !a.is("GET", "/api/movies/"))
        .any(|a| !a.query.contains("radarrid"));
    assert!(!every_film, "never every film Bazarr has");
    h.served.stop();
}
