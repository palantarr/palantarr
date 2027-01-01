//! Films that share a title with a remake, identified against the real
//! catalogue: the year settles which, and without one nothing is settled.
//! Needs a TMDB key (`PALANTARR_TMDB_INTEGRATION_API_TOKEN`, a free one) and
//! `--features catalogue`.

use palantarr_e2e_integration::TestStack;
use serde_json::{Value, json};

#[tokio::test]
async fn the_year_settles_which_film_a_name_is() {
    assert!(
        std::env::var_os("PALANTARR_TMDB_INTEGRATION_API_TOKEN").is_some(),
        "needs PALANTARR_TMDB_INTEGRATION_API_TOKEN, a TMDB key"
    );
    let mut stack = TestStack::start().await;
    stack.mount("tmdb-integration", json!({})).await;
    let movies = stack.mount("palantarr-movies", json!({})).await;

    let cases = [
        ("Night.of.the.Living.Dead.1968.1080p.BluRay.x264", Some("10331")),
        ("Night.of.the.Living.Dead.1990.720p.BluRay.x264", Some("19185")),
        ("Nosferatu.1922.1080p.BluRay.x264", Some("653")),
        ("A.Star.Is.Born.1937.DVDRip.x264", Some("22692")),
        ("The.Little.Shop.of.Horrors.1960.720p.BluRay.x264", Some("24452")),
        // A remake, and a namesake: without a year, no film of its own.
        ("Night.of.the.Living.Dead.1080p.BluRay.x264", None),
        // The Internet Archive's files of one film, as its uploaders named them.
        ("The Great Train Robbery (1903).mp4", Some("5698")),
        ("The great train robbery (1903).mov", Some("5698")),
        ("The_Great_Train_Robbery_(1903).webm", Some("5698")),
        ("The Great Train Robbery ( 1903).ogv", Some("5698")),
        ("The Great Train Robbery (1903) Directed by Edwin S. Porter.mp4", Some("5698")),
    ];
    let items: Vec<Value> = cases.iter().map(|(name, _)| json!({ "key": name, "name": name })).collect();
    let answer =
        stack.call(&movies, "identify", json!({ "items": items })).await.unwrap_or_else(|e| panic!("identify: {e:?}"));

    for (name, tmdb) in cases {
        let item = answer["items"].as_array().unwrap().iter().find(|i| i["key"] == name).expect(name);
        let candidate = &item["candidates"][0];
        assert_eq!(candidate["external_ids"]["tmdb"].as_str(), tmdb, "{name}: {candidate}");
    }
}
