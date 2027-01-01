//! Free arcade games (Exidy's, which mamedev.org distributes) that share a
//! title with other games, found in the real catalogue: the year picks
//! one, and the one requested is the one Games keeps. Needs IGDB
//! credentials (`PALANTARR_IGDB_INTEGRATION_CLIENT_ID` and `_CLIENT_SECRET`,
//! a free Twitch application) and `--features catalogue`.

use palantarr_e2e_integration::TestStack;
use serde_json::{Value, json};

#[tokio::test]
async fn the_year_picks_which_game_a_title_is_and_games_keeps_it() {
    for var in ["PALANTARR_IGDB_INTEGRATION_CLIENT_ID", "PALANTARR_IGDB_INTEGRATION_CLIENT_SECRET"] {
        assert!(std::env::var_os(var).is_some(), "needs {var}, from a Twitch application");
    }
    let mut stack = TestStack::start().await;
    let igdb = stack.mount("igdb-integration", json!({})).await;
    let games = stack.mount("palantarr-games", json!({})).await;

    // Circus beside games of 1982, 1983 and 2010; Crash beside one of 1996,
    // after the first 20 (Crash Bandicoot and the like): hence 50.
    let cases = [("Circus", 1977, "12944"), ("Crash", 1979, "171273")];
    for (title, year, igdb_id) in cases {
        let found = stack
            .call(&igdb, "catalogue.search", json!({ "query": title, "media_type": "game", "limit": 50 }))
            .await
            .unwrap_or_else(|e| panic!("{title}: {e:?}"));
        let named: Vec<&Value> = found["items"].as_array().unwrap().iter().filter(|i| i["title"] == title).collect();
        assert!(named.len() > 1, "{title} is a title several games share: {named:?}");
        let picked: Vec<&Value> = named.into_iter().filter(|i| i["year"] == year).collect();
        assert_eq!(picked.len(), 1, "{title} {year}: {picked:?}");
        assert_eq!(picked[0]["external_ids"]["igdb"], igdb_id, "{title} {year}");

        let item = json!({ "media_type": "game", "item_id": igdb_id });
        stack.call(&games, "request", item).await.unwrap_or_else(|e| panic!("request {title}: {e}"));
    }

    let (status, kept) = stack.get_json("datasets/palantarr-games/games").await;
    assert_eq!(status, 200, "games: {kept}");
    let kept: Vec<(String, Option<i64>)> = kept["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["title"].as_str().unwrap().to_owned(), r.get("year").and_then(Value::as_i64)))
        .collect();
    for (title, year, _) in cases {
        assert!(kept.contains(&(title.to_owned(), Some(year))), "{title} {year} not kept: {kept:?}");
    }
}
