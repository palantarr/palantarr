//! Pioneer One (CC), identified by TV from its releases' real names (VODO's,
//! as the Internet Archive keeps them, and the Archive's own, which numbers
//! an episode with no season): the series from TVDB, through a Sonarr that
//! holds it, imported into TV, whose library gives each name its ids (and
//! the season-less one its season). Names only: no bytes are needed.

use palantarr_e2e_integration::{TestStack, seed};
use serde_json::{Value, json};

/// Pioneer One's TVDB id.
const PIONEER_ONE: &str = "170551";

#[tokio::test]
async fn pioneer_one_s_releases_are_its_episodes() {
    let up = seed::sonarr_with(170551, 5).await;
    let mut stack = TestStack::start().await;
    stack.mount("sonarr-integration", json!({ "url": up.url(), "apiKey": up.secret })).await;
    stack.mount("palantarr-quality", json!({})).await;
    let tv = stack.mount("palantarr-tv", json!({})).await;

    let (status, report) = stack.post_json("plugins/palantarr-tv/app/import", json!({})).await;
    assert_eq!(status, 200, "importing: {report}");

    let cases: [(&str, &[&str]); 7] = [
        // The Archive's own name: no season, placed by TV's library.
        ("PIONEER ONE Ep.1 Earthfall-Pilot.mp4", &["s1e1"]),
        ("Pioneer.One.S01E01.REDUX.720p.x264-VODO", &["s1e1"]),
        ("Pioneer.One.S01E02.720p.x264-VODO", &["s1e2"]),
        ("Pioneer.One.S01E06.720p.x264-VODO.mkv", &["s1e6"]),
        ("Pioneer.One.S01E01.REDUX.720p.x264.Sample-VODO.mkv", &["s1e1"]),
        ("Pioneer.One.SEASON1.720p.x264-VODO", &["s1"]),
        ("Pioneer One - 01x03 - Alone in the Night.VODO.English.updated.Addic7ed.com.srt", &["s1e3"]),
    ];
    let items: Vec<Value> = cases.iter().map(|(name, _)| json!({ "key": name, "name": name })).collect();
    let answer =
        stack.call(&tv, "identify", json!({ "items": items })).await.unwrap_or_else(|e| panic!("identify: {e:?}"));

    for (name, parts) in cases {
        let item = answer["items"].as_array().unwrap().iter().find(|i| i["key"] == name).expect(name);
        let candidate = &item["candidates"][0];
        assert_eq!(candidate["title"], "Pioneer One", "{name}: {item}");
        assert_eq!(candidate["external_ids"]["tvdb"], PIONEER_ONE, "{name}: {candidate}");
        assert_eq!(candidate["year"], 2010, "{name}: {candidate}");
        assert_eq!(candidate["parts"], json!(parts), "{name}: {candidate}");
    }
}
