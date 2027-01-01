//! Releases: what an indexer finds (`indexer.search`) and how releases are
//! scored (`release.score`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `indexer.search`: find releases.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IndexerSearchRequest {
    /// Free text, such as a title and year. Empty, with no
    /// `external_ids`, it asks for the indexers' latest releases (their
    /// feed): see [`IndexerSearchRequest::is_feed`].
    #[serde(default)]
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// IDs in other catalogues, by catalogue.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// The indexers' category numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<i64>,
    /// Only releases over this protocol (one of [`protocol`]'s tags).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
}

impl IndexerSearchRequest {
    /// Read from a call's payload.
    pub fn from_payload(payload: serde_json::Value) -> Result<Self, String> {
        serde_json::from_value(payload).map_err(|e| format!("bad indexer.search payload: {e}"))
    }

    /// The most releases an indexer is asked for.
    pub const MAX_LIMIT: usize = 200;

    /// Whether it asks for the latest releases rather than searching: no
    /// query and no IDs.
    pub fn is_feed(&self) -> bool {
        self.query.trim().is_empty() && self.external_ids.values().all(|v| v.trim().is_empty())
    }

    /// The IDs it gives of `schemes`, trimmed, in `schemes`' order: those
    /// an indexer searches by.
    pub fn ids_among<'s, 'a>(&'a self, schemes: &[&'s str]) -> Vec<(&'s str, &'a str)> {
        schemes
            .iter()
            .filter_map(|&s| Some((s, self.external_ids.get(s)?.trim())))
            .filter(|(_, id)| !id.is_empty())
            .collect()
    }

    /// Why an indexer searching by `schemes` can't run it, if it can't:
    /// a category not positive, a limit of 0, or (unless it's the feed)
    /// neither a query nor one of those IDs.
    pub fn check(&self, schemes: &[&str]) -> Result<(), String> {
        if let Some(cat) = self.categories.iter().find(|c| **c <= 0) {
            return Err(format!("invalid category {cat}: must be positive"));
        }
        if self.limit == Some(0) {
            return Err("limit must be at least 1".into());
        }
        if !self.is_feed() && self.query.trim().is_empty() && self.ids_among(schemes).is_empty() {
            return Err(format!("query or external_ids ({}) required", schemes.join(", ")));
        }
        Ok(())
    }

    /// Its `limit` (at most [`Self::MAX_LIMIT`]) and `offset`, as an
    /// indexer's query parameters.
    pub fn paging(&self) -> Vec<(&'static str, String)> {
        let limit = self.limit.map(|l| ("limit", l.min(Self::MAX_LIMIT).to_string()));
        limit.into_iter().chain(self.offset.map(|o| ("offset", o.to_string()))).collect()
    }

    /// How many releases an answer keeps: its limit, at most
    /// [`Self::MAX_LIMIT`]; else 100.
    pub fn kept(&self) -> usize {
        self.limit.map_or(100, |l| l.min(Self::MAX_LIMIT))
    }
}

/// The answer to `indexer.search`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IndexerSearchResponse {
    #[serde(default)]
    pub results: Vec<Release>,
}

impl IndexerSearchResponse {
    /// Every release in a merged `indexer.search`, and the indexers that gave
    /// none: those that failed, and those whose answer isn't this shape.
    pub fn merge(resp: crate::BrokerResponse) -> (Vec<Release>, Vec<crate::Failure>) {
        let mut failures = resp.failures;
        let mut releases = Vec::new();
        for answer in resp.answers {
            match serde_json::from_value::<Self>(answer.payload) {
                Ok(r) => releases.extend(r.results),
                Err(e) => {
                    failures.push(crate::Failure::new(answer.plugin, format!("unreadable indexer.search answer: {e}")))
                }
            }
        }
        (releases, failures)
    }
}

/// One release an indexer found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Release {
    /// The release's name, as published.
    pub title: String,
    /// The indexer's own id for it.
    #[serde(default)]
    pub guid: String,
    /// The indexer's name.
    #[serde(default)]
    pub indexer: String,
    #[serde(default)]
    pub indexer_id: i64,
    /// One of [`protocol`]'s tags, as the indexer has it; see
    /// [`Release::protocol_tag`].
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub size_bytes: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seeders: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leechers: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grabs: Option<i64>,
    /// Its picture's height in pixels, when the indexer knows it beyond
    /// the name (a file's own metadata); the name's resolution wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_height: Option<i64>,
    /// Where the release's file (`.torrent`, `.nzb`) is fetched from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magnet_url: Option<String>,
    /// The indexer's page for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info_url: Option<String>,
    /// RFC 3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publish_date: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// What the indexer asks a torrent of it be seeded to, when it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_goal: Option<SeedGoal>,
}

impl Release {
    /// What a download client is handed: the file's URL, else the magnet.
    pub fn source(&self) -> Option<&str> {
        [&self.download_url, &self.magnet_url].into_iter().flatten().map(|s| s.trim()).find(|s| !s.is_empty())
    }

    /// The download client tag that fetches it ([`protocol`]): a magnet
    /// link is `magnet`; else the protocol the indexer names (one of a
    /// client's own as it's named); a file with none named is its URL's
    /// scheme.
    pub fn protocol_tag(&self) -> Option<&str> {
        let source = self.source()?;
        if source.starts_with("magnet:") {
            return Some(protocol::MAGNET);
        }
        let named = self.protocol.trim();
        if let Some(p) = protocol::ALL.into_iter().find(|p| p.eq_ignore_ascii_case(named)) {
            return Some(p);
        }
        if !named.is_empty() {
            return Some(named);
        }
        [protocol::HTTPS, protocol::HTTP].into_iter().find(|scheme| {
            source.get(..scheme.len() + 3).is_some_and(|start| start.eq_ignore_ascii_case(&format!("{scheme}://")))
        })
    }
}

/// How long a torrent is seeded before its client may stop it: a share
/// ratio, a time spent seeding, or both (whichever its client reaches
/// first). A part not given is the client's own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SeedGoal {
    /// Uploaded over downloaded, e.g. `1.0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f64>,
    /// Minutes spent seeding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u64>,
}

// A JSON number is never NaN, so a goal read or written equals itself.
impl Eq for SeedGoal {}

impl SeedGoal {
    /// Its parts that ask for something (a ratio and minutes above 0);
    /// none if neither does.
    pub fn given(self) -> Option<Self> {
        let goal =
            Self { ratio: self.ratio.filter(|r| r.is_finite() && *r > 0.0), minutes: self.minutes.filter(|m| *m > 0) };
        (goal.ratio.is_some() || goal.minutes.is_some()).then_some(goal)
    }
}

/// The tags download clients offer `download.submit` by: how a release's
/// source is fetched.
pub mod protocol {
    pub const HTTP: &str = "http";
    pub const HTTPS: &str = "https";
    pub const MAGNET: &str = "magnet";
    /// A `.torrent` file.
    pub const TORRENT: &str = "torrent";
    /// An `.nzb` file, for a Usenet client.
    pub const NZB: &str = "nzb";
    /// A media site's page, for a client that finds the media in it.
    pub const MEDIA_PAGE: &str = "media-page";
    pub const ALL: [&str; 6] = [HTTP, HTTPS, MAGNET, TORRENT, NZB, MEDIA_PAGE];
}

/// `release.score`: releases judged under a quality profile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReleaseScoreRequest {
    /// What they're releases of: whose profiles judge them.
    pub media_type: String,
    /// The profile's id or name (another manager's, the nearest); none,
    /// the media type's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// The profile when `profile` names none here (another manager's
    /// default, say); none, the media type's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    /// The quality on hand, as a name says it (`WEB-DL 1080p`): only a
    /// better release is accepted, and the answer says whether it meets
    /// the cutoff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub have: Option<String>,
    /// The name of the release on hand, when it's known: what the profile
    /// makes of it beyond its quality (custom formats) is read from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub have_release: Option<String>,
    pub releases: Vec<ReleaseToScore>,
}

/// One release to judge.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReleaseToScore {
    pub release: Release,
    /// For a title of parts (a season's episodes): what this release brings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<PartsFit>,
    /// For a file here already, with nothing left to fetch: its quality as
    /// read of it (`WEB-DL 1080p`, or `Unknown`), over what its name says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_quality: Option<String>,
}

/// What a release of parts brings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PartsFit {
    /// The wanted parts it has.
    pub covered: u32,
    /// How many are wanted.
    pub wanted: u32,
    /// Whether it's the whole (a season pack).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
}

/// The answer to `release.score`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReleaseScores {
    /// The profile they were judged by.
    pub profile: String,
    /// Whether what's on hand (`have`) meets its cutoff: a quality not known
    /// (none, or a name that says none) does, so it isn't fetched again on
    /// its own.
    #[serde(default)]
    pub cutoff_met: bool,
    /// One per release asked, in its order.
    pub scores: Vec<ReleaseScore>,
}

/// A release as a profile judges it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReleaseScore {
    /// Whether it may be taken; the highest score taken first.
    pub accepted: bool,
    #[serde(default)]
    pub score: i32,
    /// Its quality as a name says it (`WEB-DL 1080p`).
    #[serde(default)]
    pub quality: String,
    /// What made the score, or why it was refused.
    #[serde(default)]
    pub reasons: Vec<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::payloads::DownloadSubmitRequest;

    use super::*;

    #[test]
    fn a_release_needs_only_a_title() {
        let r: Release = serde_json::from_value(json!({ "title": "Some Film 2001 1080p" })).unwrap();
        assert_eq!(r.title, "Some Film 2001 1080p");
        assert_eq!(r.source(), None);
        assert_eq!(r.protocol_tag(), None);
        assert!(serde_json::from_value::<Release>(json!({ "guid": "x" })).is_err());
    }

    #[test]
    fn a_release_is_fetched_from_its_file_else_its_magnet() {
        let both: Release = serde_json::from_value(json!({
            "title": "t", "download_url": "https://idx.example/get/1", "magnet_url": "magnet:?xt=urn:btih:1"
        }))
        .unwrap();
        assert_eq!(both.source(), Some("https://idx.example/get/1"));
        let magnet: Release =
            serde_json::from_value(json!({ "title": "t", "download_url": " ", "magnet_url": "magnet:?xt=urn:btih:1" }))
                .unwrap();
        assert_eq!(magnet.source(), Some("magnet:?xt=urn:btih:1"));
    }

    #[test]
    fn fields_have_one_name() {
        let r: Release =
            serde_json::from_value(json!({ "title": "t", "published_at": "2026-10-26T12:00:00+00:00" })).unwrap();
        assert_eq!(r.publish_date, None);
        let d: DownloadSubmitRequest = serde_json::from_value(json!({ "url": "u", "title": "t" })).unwrap();
        assert_eq!(d.name, None);
    }

    #[test]
    fn a_search_answer_without_results_is_empty_and_a_wrong_one_is_an_error() {
        let empty: IndexerSearchResponse = serde_json::from_value(json!({})).unwrap();
        assert!(empty.results.is_empty());
        assert!(serde_json::from_value::<IndexerSearchResponse>(json!({ "results": {} })).is_err());
        assert!(serde_json::from_value::<IndexerSearchResponse>(json!({ "results": [{ "size_bytes": 1 }] })).is_err());
    }

    #[test]
    fn a_merged_search_keeps_every_release_and_reports_answers_it_cant_read() {
        let resp = crate::BrokerResponse {
            answers: vec![
                crate::BrokerAnswer {
                    plugin: "idx-a".into(),
                    payload: json!({ "results": [{ "title": "a", "magnet_url": "magnet:?xt=urn:btih:1" }] }),
                },
                crate::BrokerAnswer { plugin: "idx-b".into(), payload: json!({ "results": "nope" }) },
                crate::BrokerAnswer { plugin: "idx-c".into(), payload: json!({ "results": [{ "title": "c" }] }) },
            ],
            failures: vec![crate::Failure::new("idx-d", "timed out")],
        };
        let (releases, failures) = IndexerSearchResponse::merge(resp);
        assert_eq!(releases.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!(failures.iter().map(|f| f.plugin.as_str()).collect::<Vec<_>>(), ["idx-d", "idx-b"]);
        assert!(failures[1].error.starts_with("unreadable indexer.search answer"));
        assert_eq!(failures[0].to_string(), "idx-d: timed out");
    }

    #[test]
    fn a_search_gives_the_ids_asked_for_trimmed_in_their_order() {
        let req = IndexerSearchRequest {
            external_ids: BTreeMap::from([
                ("filmref".into(), " 42 ".into()),
                ("titleref".into(), "tt1".into()),
                ("showref".into(), " ".into()),
                ("bookref".into(), "978".into()),
            ]),
            ..Default::default()
        };
        assert_eq!(req.ids_among(&["titleref", "showref", "filmref"]), [("titleref", "tt1"), ("filmref", "42")]);
    }

    #[test]
    fn a_search_is_refused_without_terms_or_with_a_bad_category_or_limit() {
        let ids = ["titleref", "filmref"];
        let refused = |req: IndexerSearchRequest| req.check(&ids).unwrap_err();
        let query = |q: &str| IndexerSearchRequest { query: q.into(), ..Default::default() };
        assert!(query("a film").check(&ids).is_ok());
        // The feed: no query, no ids.
        assert!(query(" ").check(&ids).is_ok());
        let bookref = IndexerSearchRequest {
            external_ids: BTreeMap::from([("bookref".into(), "978".into())]),
            ..Default::default()
        };
        assert_eq!(refused(bookref), "query or external_ids (titleref, filmref) required");
        let filmref = IndexerSearchRequest {
            external_ids: BTreeMap::from([("filmref".into(), "42".into())]),
            ..Default::default()
        };
        assert!(filmref.check(&ids).is_ok());
        assert_eq!(
            refused(IndexerSearchRequest { categories: vec![2000, 0], ..query("a film") }),
            "invalid category 0: must be positive"
        );
        assert_eq!(
            refused(IndexerSearchRequest { categories: vec![-1], ..query("") }),
            "invalid category -1: must be positive"
        );
        assert_eq!(refused(IndexerSearchRequest { limit: Some(0), ..query("a film") }), "limit must be at least 1");
    }

    #[test]
    fn a_search_pages_by_its_limit_and_offset_the_limit_capped() {
        let unpaged = IndexerSearchRequest::default();
        assert!(unpaged.paging().is_empty());
        assert_eq!(unpaged.kept(), 100);
        let paged = IndexerSearchRequest { limit: Some(500), offset: Some(20), ..Default::default() };
        assert_eq!(paged.paging(), [("limit", "200".to_owned()), ("offset", "20".to_owned())]);
        assert_eq!(paged.kept(), 200);
        assert_eq!(IndexerSearchRequest { limit: Some(25), ..Default::default() }.kept(), 25);
    }

    #[test]
    fn a_search_request_leaves_out_what_it_doesnt_set() {
        let req = IndexerSearchRequest { query: "some film".into(), ..Default::default() };
        assert_eq!(serde_json::to_value(&req).unwrap(), json!({ "query": "some film" }));
    }
}
