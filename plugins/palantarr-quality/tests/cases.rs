//! The rules, as a corpus any implementation is held to.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_plugin_palantarr_quality::{Profile, Quality, default_profiles, profiles_from, unknown};
use palantarr_sdk::{ReleaseScores, ReleaseToScore, runtime::Plugin};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Corpus {
    /// The settings a `configured` case is judged under.
    settings: Value,
    /// The settings every profile shares, added for a `global` case.
    global: Value,
    judged: Vec<Judged>,
    best: Vec<Best>,
    cutoff: Vec<Cutoff>,
}

#[derive(Deserialize)]
struct Judged {
    case: String,
    #[serde(default)]
    configured: bool,
    #[serde(default)]
    global: bool,
    media_type: String,
    profile: Option<String>,
    have: Option<String>,
    have_release: Option<String>,
    /// When it's judged; none, a fixed time long after any release's.
    now: Option<String>,
    release: Value,
    /// Its file's quality as read, for one here already.
    file_quality: Option<String>,
    expect: JudgedExpect,
}

#[derive(Deserialize)]
struct JudgedExpect {
    accepted: bool,
    quality: Option<String>,
    reason: Option<String>,
    /// A reason it mustn't give.
    not_reason: Option<String>,
}

#[derive(Deserialize)]
struct Best {
    case: String,
    #[serde(default)]
    configured: bool,
    media_type: String,
    profile: Option<String>,
    releases: Vec<ReleaseToScore>,
    expect: String,
}

#[derive(Deserialize)]
struct Cutoff {
    case: String,
    #[serde(default)]
    configured: bool,
    media_type: String,
    have: Option<String>,
    have_release: Option<String>,
    expect: bool,
}

fn corpus() -> Corpus {
    serde_json::from_str(include_str!("cases.json")).unwrap()
}

/// The profiles a case is judged under: the corpus' settings', if it's
/// `configured` (with its global ones, if it's `global`), else the
/// defaults.
fn profiles(configured: bool, global: bool) -> Vec<Profile> {
    if !configured {
        return default_profiles();
    }
    let corpus = corpus();
    let mut settings = corpus.settings;
    if global {
        let shared = corpus.global.as_object().unwrap().clone();
        settings.as_object_mut().unwrap().extend(shared);
    }
    profiles_from(|k| settings.get(k))
}

struct Asked<'a> {
    configured: bool,
    global: bool,
    now: Option<&'a str>,
    media_type: &'a str,
    profile: Option<&'a str>,
    have: Option<&'a str>,
    have_release: Option<&'a str>,
}

impl<'a> Asked<'a> {
    fn of(media_type: &'a str, profile: Option<&'a str>) -> Self {
        Asked { configured: false, global: false, now: None, media_type, profile, have: None, have_release: None }
    }

    fn ask(&self, releases: &Value) -> ReleaseScores {
        let payload = json!({
            "media_type": self.media_type, "profile": self.profile, "have": self.have,
            "have_release": self.have_release, "releases": releases,
        });
        let now = self.now.unwrap_or("2030-01-01T00:00:00Z").parse().unwrap();
        let answer = Quality
            .handle_capability_at(&profiles(self.configured, self.global), now, "release.score", payload)
            .unwrap();
        serde_json::from_value(answer).unwrap()
    }
}

fn ask(media_type: &str, profile: Option<&str>, have: Option<&str>, releases: &Value) -> ReleaseScores {
    Asked { have, ..Asked::of(media_type, profile) }.ask(releases)
}

#[test]
fn each_release_is_judged_as_the_corpus_says() {
    let mut wrong = vec![];
    for c in corpus().judged {
        let asked = Asked {
            configured: c.configured,
            global: c.global,
            now: c.now.as_deref(),
            have: c.have.as_deref(),
            have_release: c.have_release.as_deref(),
            ..Asked::of(&c.media_type, c.profile.as_deref())
        };
        let got = asked.ask(&json!([{ "release": c.release, "file_quality": c.file_quality }]));
        let s = &got.scores[0];
        let gives = |r: &String| s.reasons.iter().any(|g| g.contains(r.as_str()));
        let reason_ok = c.expect.reason.as_ref().is_none_or(gives) && !c.expect.not_reason.as_ref().is_some_and(gives);
        let quality_ok = c.expect.quality.as_ref().is_none_or(|q| &s.quality == q);
        if s.accepted != c.expect.accepted || !reason_ok || !quality_ok {
            wrong.push(format!("{}: {s:?}", c.case));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_best_release_scores_highest() {
    let mut wrong = vec![];
    for c in corpus().best {
        let asked = Asked { configured: c.configured, ..Asked::of(&c.media_type, c.profile.as_deref()) };
        let got = asked.ask(&serde_json::to_value(&c.releases).unwrap());
        let best = got
            .scores
            .iter()
            .zip(&c.releases)
            .filter(|(s, _)| s.accepted)
            .max_by_key(|(s, _)| s.score)
            .map(|(_, r)| r.release.title.clone());
        if best.as_deref() != Some(c.expect.as_str()) {
            wrong.push(format!("{}: {best:?} from {:?}", c.case, got.scores));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn what_is_on_hand_meets_the_cutoff_as_the_corpus_says() {
    for c in corpus().cutoff {
        let asked = Asked {
            configured: c.configured,
            have: c.have.as_deref(),
            have_release: c.have_release.as_deref(),
            ..Asked::of(&c.media_type, None)
        };
        let got = asked.ask(&json!([]));
        assert_eq!(got.cutoff_met, c.expect, "{}", c.case);
    }
}

#[test]
fn a_profile_is_found_by_its_id_its_name_or_what_its_name_suggests() {
    let profile = |media_type: &str, named: Option<&str>| ask(media_type, named, None, &json!([])).profile;
    assert_eq!(profile("movie", Some("UHD-2160P")), "uhd-2160p");
    assert_eq!(profile("movie", Some("Ultra HD 2160p")), "uhd-2160p");
    // Another manager's names.
    assert_eq!(profile("movie", Some("Ultra-HD")), "uhd-2160p");
    assert_eq!(profile("series", Some("HD-1080p")), "hd-1080p");
    assert_eq!(profile("movie", Some("Any")), "any");
    // A name that says nothing: the media type's default.
    assert_eq!(profile("movie", Some("Mine")), "hd-1080p");
    assert_eq!(profile("movie", Some("Bluray-1080p")), "hd-1080p");
    assert_eq!(profile("movie", Some("UHD Remux")), "uhd-2160p");
    assert_eq!(profile("movie", Some("HD - 720p/1080p")), "hd-1080p");
    // Else the one asked for in its place.
    let payload = json!({ "media_type": "movie", "profile": "Mine", "fallback": "Ultra HD 2160p", "releases": [] });
    let answer = Quality.handle_capability_with(&default_profiles(), "release.score", payload).unwrap();
    assert_eq!(answer["profile"], "uhd-2160p");
    assert_eq!(profile("movie", None), "hd-1080p");
    assert_eq!(profile("game", None), "games");
    assert_eq!(profile("book", None), "any");
}

#[test]
fn configured_profiles_replace_the_defaults() {
    use palantarr_plugin_palantarr_quality::profile_for;
    let set = json!([
        { "id": "Books", "name": "Books", "mediaTypes": "book", "rejectWords": "abridged" },
        { "id": "rest", "name": "Rest" },
        { "name": "no id" }
    ]);
    let profiles = profiles_from(|k| (k == "profiles").then_some(&set));
    assert_eq!(profiles.len(), 2);
    assert_eq!(profile_for(&profiles, "book", None, None).id, "books");
    assert_eq!(profile_for(&profiles, "movie", None, None).id, "rest");
    let none = json!([]);
    assert_eq!(profiles_from(|k| (k == "profiles").then_some(&none)), default_profiles());
}

#[test]
fn a_profile_scores_the_custom_formats_it_names_and_no_others() {
    let formats = json!([
        { "name": "HDR", "terms": "HDR" },
        { "name": "Nothing to match" },
        { "terms": "no name" }
    ]);
    let settings = |profiles: Value| json!({ "profiles": profiles, "customFormats": formats });
    let set =
        settings(json!([{ "id": "p", "name": "P", "formatScores": "hdr=50, Nothing to match=5, Unknown=9, bad" }]));
    let profiles = profiles_from(|k| set.get(k));
    let scored: Vec<(&str, i32)> = profiles[0].formats.iter().map(|(f, s)| (f.name.as_str(), *s)).collect();
    assert_eq!(scored, [("HDR", 50)]);
    // An object of scores reads the same.
    let set = settings(json!([{ "id": "p", "name": "P", "formatScores": { "HDR": 50 } }]));
    assert_eq!(profiles_from(|k| set.get(k))[0].formats, profiles[0].formats);
}

#[test]
fn global_terms_apply_to_the_built_in_profiles_too() {
    let set = json!({ "rejectWords": "Hardsub" });
    let profiles = profiles_from(|k| set.get(k));
    assert_eq!(profiles.len(), default_profiles().len());
    let payload = json!({ "media_type": "movie", "releases": [{ "release": {
        "title": "Film.2026.1080p.WEB-DL.Hardsub.x264-GRP", "protocol": "nzb", "download_url": "https://idx.example/1.nzb"
    } }] });
    let answer = Quality.handle_capability_with(&profiles, "release.score", payload).unwrap();
    assert_eq!(answer["scores"][0]["reasons"][0], "rejected global word Hardsub");
}

#[test]
fn a_codec_to_prefer_is_one_a_name_is_read_as() {
    let settings = palantarr_sdk::runtime::Plugin::manifest(&Quality).settings;
    let fields = &settings.iter().find(|s| s.id == "profiles").unwrap().fields;
    let codecs = &fields.iter().find(|f| f.id == "preferredCodecs").unwrap().options;
    assert!(!codecs.is_empty());
    for codec in codecs {
        let read =
            palantarr_titles::quality::parse_quality(&format!("Film.2026.1080p.WEB-DL.{}-GRP", codec.value)).codec;
        assert_eq!(read.as_deref(), Some(codec.value.as_str()));
    }
}

#[test]
fn what_is_said_of_a_value_names_the_setting_and_what_is_known() {
    let set = json!({
        "profiles": [{
            "id": "p", "name": "Mine", "formatScores": "HDR=50, hrd=5, HDR", "rejectWords": "source:Bluroy, /(/, CAM",
        }],
        "customFormats": [{ "name": "HDR", "terms": "HDR, resolution:4k, resolutoin:1080p", "exclude": "language:Frnch" }],
        "requiredWords": "quality:WEB-DL 1080q, quality:web dl 1080p, group:anyone, codec:x265",
    });
    let said = unknown(|k| set.get(k));
    let says = |parts: &[&str]| said.iter().any(|s| parts.iter().all(|p| s.contains(p)));
    assert!(says(&["Quality profiles, Mine", "Custom format scores", "hrd", "HDR"]), "{said:#?}");
    assert!(says(&["Custom format scores", "\"HDR\"", "format=score"]), "{said:#?}");
    assert!(says(&["Rejected words", "source:Bluroy", "Bluray", "WEB-DL"]), "{said:#?}");
    assert!(says(&["Rejected words", "/(/", "pattern"]), "{said:#?}");
    assert!(says(&["Custom formats, HDR", "Terms", "resolutoin:1080p", "resolution", "group"]), "{said:#?}");
    assert!(says(&["Excluded terms", "language:Frnch", "French"]), "{said:#?}");
    assert!(says(&["Required words, every profile", "quality:WEB-DL 1080q", "1080p"]), "{said:#?}");
    assert_eq!(said.len(), 7, "{said:#?}");
}

#[test]
fn nothing_is_said_of_what_is_known() {
    assert_eq!(unknown(|_| None), Vec::<String>::new());
    // The corpus scores one format there isn't, twice, and nothing else
    // unknown.
    let Corpus { mut settings, global, .. } = corpus();
    settings.as_object_mut().unwrap().extend(global.as_object().unwrap().clone());
    let said = unknown(|k| settings.get(k));
    assert!(said.len() == 2 && said.iter().all(|s| s.contains("\"Unknown\"")), "{said:#?}");
}

#[test]
fn the_built_in_profiles_are_ones_an_admin_could_pick() {
    let settings = Quality.manifest().settings;
    let field = |id: &str| settings[0].fields.iter().find(|f| f.id == id).unwrap().clone();
    for p in default_profiles() {
        for (id, value) in [("allowed", p.allowed.join(",")), ("cutoff", p.cutoff)] {
            if !value.is_empty() {
                assert_eq!(field(id).accept(&json!(value)), Some(json!(value)), "{}'s {id}", p.id);
            }
        }
    }
}
