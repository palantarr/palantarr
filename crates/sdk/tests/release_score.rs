//! `release.score`'s payloads as they cross the wire: what's left out
//! defaults, and an answer reads back as sent.

use palantarr_sdk::{PartsFit, Release, ReleaseScore, ReleaseScoreRequest, ReleaseScores, ReleaseToScore};
use serde_json::json;

#[test]
fn an_ask_needs_only_a_media_type_and_its_releases() {
    let asked: ReleaseScoreRequest = serde_json::from_value(
        json!({ "media_type": "film", "releases": [{ "release": { "title": "A.Film.2026.1080p" } }] }),
    )
    .unwrap();
    assert_eq!(asked.profile, None);
    assert_eq!(asked.have, None);
    assert_eq!(asked.have_release, None);
    assert_eq!(asked.releases[0].release.title, "A.Film.2026.1080p");
    assert_eq!(asked.releases[0].parts, None);
    // And writes back none of what it wasn't given.
    let sent = serde_json::to_value(&asked).unwrap();
    assert!(
        sent.get("profile").is_none() && sent.get("have").is_none() && sent.get("have_release").is_none(),
        "{sent}"
    );
    assert!(sent["releases"][0].get("parts").is_none(), "{sent}");
    assert!(sent["releases"][0].get("file_quality").is_none(), "{sent}");
}

#[test]
fn an_answer_reads_back_as_sent() {
    let asked = ReleaseScoreRequest {
        media_type: "series".into(),
        profile: Some("hd".into()),
        fallback: Some("any".into()),
        have: Some("HDTV 720p".into()),
        have_release: Some("A.Show.S01.720p.HDTV-GRP".into()),
        releases: vec![ReleaseToScore {
            release: Release { title: "A.Show.S01.1080p.WEB-DL".into(), ..Default::default() },
            parts: Some(PartsFit { covered: 3, wanted: 3, whole: true }),
            file_quality: Some("HDTV 1080p".into()),
        }],
    };
    let back: ReleaseScoreRequest = serde_json::from_value(serde_json::to_value(&asked).unwrap()).unwrap();
    assert_eq!(back, asked);

    let answer = ReleaseScores {
        profile: "hd".into(),
        cutoff_met: false,
        scores: vec![ReleaseScore {
            accepted: true,
            score: 500,
            quality: "WEB-DL 1080p".into(),
            reasons: vec!["quality WEB-DL 1080p".into()],
        }],
    };
    let back: ReleaseScores = serde_json::from_value(serde_json::to_value(&answer).unwrap()).unwrap();
    assert_eq!(back, answer);
    // A rejection needs no score.
    let rejected: ReleaseScore =
        serde_json::from_value(json!({ "accepted": false, "quality": "CAM", "reasons": ["rejected word cam"] }))
            .unwrap();
    assert_eq!(rejected.score, 0);
}
