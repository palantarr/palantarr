//! The indexers a manager searches (the plugins answering
//! `indexer.search`), as it stands with each: one that fails is backed
//! off, longer each time in a row; one asked [`SEARCHES_PER_HOUR`] times in
//! an hour waits for the next; and the newest release its feed gave for
//! each media type is kept, so an RSS sync reads that feed back to it and
//! no further.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use palantarr_sdk::{
    BrokerRequest, BrokerResponse, Failure, FailureKind, IndexerSearchRequest, IndexerSearchResponse, Release,
    runtime::{Host, HostError},
    service,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{Collection, Keyed};

/// The most an indexer is asked in an hour.
pub const SEARCHES_PER_HOUR: u32 = 100;
/// The releases an RSS sync asks of a feed at a time.
pub const RSS_PAGE: usize = 100;
/// The most pages an RSS sync reads of a feed.
pub const RSS_PAGES: usize = 10;
/// How long an indexer is held after its first failure in a row
/// ([`back_off`]).
const FIRST_BACKOFF_MINUTES: i64 = 5;
const LONGEST_BACKOFF_HOURS: i64 = 24;

/// How long to wait after `failures` in a row: five minutes after the
/// first, doubled for each after, a day at most.
pub(crate) fn back_off(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(20);
    Duration::minutes(FIRST_BACKOFF_MINUTES << doublings).min(Duration::hours(LONGEST_BACKOFF_HOURS))
}

/// How a manager stands with one indexer, by its plugin's id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
    pub id: String,
    /// Its failures in a row.
    #[serde(default)]
    pub failures: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// Not asked until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_until: Option<DateTime<Utc>>,
    /// When the hour its `searches` count in began.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<DateTime<Utc>>,
    #[serde(default)]
    pub searches: u32,
    /// The newest release its feed gave for each media type, by its key
    /// (its guid, else its name).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub last_seen: BTreeMap<String, String>,
}

impl Keyed for Standing {
    const COLLECTION: &'static str = "indexers";
    fn key(&self) -> &str {
        &self.id
    }
}

impl Standing {
    pub fn new(id: impl Into<String>) -> Self {
        Standing { id: id.into(), ..Default::default() }
    }

    /// Why it isn't asked at `now`, if it isn't: backed off after a
    /// failure, or asked its most this hour.
    pub fn held(&self, now: DateTime<Utc>) -> Option<String> {
        let until = self.asked_again(now)?;
        if self.held_until == Some(until) {
            let why = self.last_error.as_deref().unwrap_or("failed");
            return Some(format!("{why} (backing off until {})", until.to_rfc3339_opts(SecondsFormat::Secs, true)));
        }
        Some(format!("asked {} times this hour, the most it's asked", self.searches))
    }

    /// When it's asked again, if it's held at `now` ([`Self::held`]): its
    /// back-off's end, else the next hour's start.
    pub fn asked_again(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        if let Some(until) = self.held_until.filter(|u| *u > now) {
            return Some(until);
        }
        let hour_ends = self.window.map(|w| w + Duration::hours(1)).filter(|end| *end > now);
        hour_ends.filter(|_| self.searches >= SEARCHES_PER_HOUR)
    }

    /// Asked at `now`, and answered.
    pub fn answered(&mut self, now: DateTime<Utc>) {
        self.asked(now);
        self.failures = 0;
        self.last_error = None;
        self.held_until = None;
    }

    /// Asked at `now`, and failed with `error`: held for its [`back_off`].
    pub fn failed(&mut self, now: DateTime<Utc>, error: &str) {
        self.asked(now);
        self.failures += 1;
        self.held_until = Some(now + back_off(self.failures));
        self.last_error = Some(error.to_owned());
    }

    /// Answered with `answer`, or failed, at `now`: why not, as it's
    /// held for it (the same each time it's said while it's held). One not
    /// set up wasn't asked, so isn't held: it's asked once it is.
    fn heard<T>(&mut self, now: DateTime<Utc>, answer: &Result<T, Failure>) -> Option<Failure> {
        match answer {
            Ok(_) => {
                self.answered(now);
                None
            }
            Err(f) if f.why.kind == FailureKind::NotSetUp => Some(f.clone()),
            Err(f) => {
                self.failed(now, &f.error);
                Some(Failure { error: self.held(now).unwrap_or_else(|| f.error.clone()), ..f.clone() })
            }
        }
    }

    fn asked(&mut self, now: DateTime<Utc>) {
        if self.window.is_none_or(|w| now - w >= Duration::hours(1)) {
            self.window = Some(now);
            self.searches = 0;
        }
        self.searches += 1;
    }
}

/// Releases the indexers have for `media_type` (brokered `indexer.search`),
/// those held not asked ([`Standing::held`]): the releases, and the
/// indexers that failed or were held.
pub async fn search(
    host: &Host,
    media_type: &str,
    asked: IndexerSearchRequest,
) -> Result<(Vec<Release>, Vec<Failure>), HostError> {
    let now = Utc::now();
    let mut standings = standings().await;
    let asked = IndexerSearchRequest { media_type: Some(media_type.into()), ..asked };
    let got = ask(host, media_type, &asked, &standings, now).await?;
    let (mut releases, mut failures) = (vec![], got.held);
    for (id, answer) in got.answers {
        let (standing, why) = heard(&mut standings, &id, now, &answer);
        keep(standing).await;
        releases.extend(answer.unwrap_or_default());
        failures.extend(why);
    }
    Ok((releases, failures))
}

/// The indexers' releases for `media_type` newer than the newest each
/// gave the last time, read [`RSS_PAGE`] at a time back to it,
/// [`RSS_PAGES`] pages at most (the first time, one); and the indexers
/// that failed or were held.
pub async fn feed(host: &Host, media_type: &str) -> Result<(Vec<Release>, Vec<Failure>), HostError> {
    let now = Utc::now();
    let mut standings = standings().await;
    let got = ask(host, media_type, &page(media_type, 0), &standings, now).await?;
    let (mut releases, mut failures) = (vec![], got.held);
    for (id, answer) in got.answers {
        let (standing, why) = heard(&mut standings, &id, now, &answer);
        match answer {
            Ok(first) => {
                let newest = first.first().map(|r| key(r).to_owned());
                let (new, failed) = read_back(host, media_type, standing, first, now).await;
                releases.extend(new);
                failures.extend(failed);
                if let Some(newest) = newest {
                    standing.last_seen.insert(media_type.to_owned(), newest);
                }
            }
            Err(_) => failures.extend(why),
        }
        keep(standing).await;
    }
    Ok((releases, failures))
}

/// Indexer `id`'s standing (a new one, for an indexer first heard), having
/// heard `answer` at `now`; and why it failed, if it did.
fn heard<'a>(
    standings: &'a mut BTreeMap<String, Standing>,
    id: &str,
    now: DateTime<Utc>,
    answer: &Result<Vec<Release>, Failure>,
) -> (&'a mut Standing, Option<Failure>) {
    let standing = standings.entry(id.to_owned()).or_insert_with(|| Standing::new(id));
    let why = standing.heard(now, answer);
    for f in crate::catalogue::set_up(why.as_slice()) {
        palantarr_sdk::log::warn!(indexer = id, error = f.error; "an indexer's search failed");
    }
    (standing, why)
}

/// What a call came to: each indexer's answer by its plugin (its releases,
/// or why none), and those held, not asked.
struct Asked {
    answers: Vec<(String, Result<Vec<Release>, Failure>)>,
    held: Vec<Failure>,
}

/// Asks `asked` of the indexers for `media_type` not held at `now`: all at
/// once while none is, else each of the others `standings` knows, by name.
async fn ask(
    host: &Host,
    media_type: &str,
    asked: &IndexerSearchRequest,
    standings: &BTreeMap<String, Standing>,
    now: DateTime<Utc>,
) -> Result<Asked, HostError> {
    let held: Vec<Failure> = standings.values().filter_map(|s| Some(Failure::new(&s.id, s.held(now)?))).collect();
    if held.is_empty() {
        return Ok(Asked { answers: each(call(host, media_type, None, asked).await?), held });
    }
    let mut answers = vec![];
    for s in standings.values().filter(|s| s.held(now).is_none()) {
        match call(host, media_type, Some(&s.id), asked).await {
            Ok(resp) => answers.extend(each(resp).into_iter().filter(|(id, _)| *id == s.id)),
            Err(e) => answers.push((s.id.clone(), Err(Failure::new(&s.id, e.to_string())))),
        }
    }
    Ok(Asked { answers, held })
}

/// The pages of `standing`'s feed after `first` (its first), at `now`,
/// back to the newest release it gave the last time: the releases before
/// it, and why the feed stopped short, if it did. Read no further than one
/// page the first time, a page not full, a page with nothing new (an
/// indexer that doesn't page), [`RSS_PAGES`], or the indexer held.
async fn read_back(
    host: &Host,
    media_type: &str,
    standing: &mut Standing,
    first: Vec<Release>,
    now: DateTime<Utc>,
) -> (Vec<Release>, Option<Failure>) {
    let marker = standing.last_seen.get(media_type).cloned();
    let (mut new, mut rows, mut offset) = (Vec::<Release>::new(), first, 0);
    loop {
        let full = rows.len() >= RSS_PAGE;
        let seen = rows.iter().position(|r| marker.as_deref() == Some(key(r)));
        let fresh: Vec<Release> = rows
            .into_iter()
            .take(seen.unwrap_or(usize::MAX))
            .filter(|r| !new.iter().any(|n| key(n) == key(r)))
            .collect();
        let nothing_new = fresh.is_empty();
        new.extend(fresh);
        offset += RSS_PAGE;
        let done = marker.is_none() || seen.is_some() || !full || nothing_new || offset >= RSS_PAGE * RSS_PAGES;
        if done || standing.held(now).is_some() {
            return (new, None);
        }
        let answer = match call(host, media_type, Some(&standing.id), &page(media_type, offset)).await {
            Ok(resp) => each(resp).into_iter().find(|(id, _)| *id == standing.id).map_or(Ok(vec![]), |(_, a)| a),
            Err(e) => Err(Failure::new(&standing.id, e.to_string())),
        };
        let why = standing.heard(now, &answer);
        match answer {
            Ok(next) => rows = next,
            Err(_) => return (new, why),
        }
    }
}

/// The feed's page at `offset`.
fn page(media_type: &str, offset: usize) -> IndexerSearchRequest {
    IndexerSearchRequest {
        media_type: Some(media_type.into()),
        limit: Some(RSS_PAGE),
        offset: Some(offset),
        ..Default::default()
    }
}

/// `asked` of the indexers for `media_type` (brokered `indexer.search`):
/// of `plugin` alone, or every one.
async fn call(
    host: &Host,
    media_type: &str,
    plugin: Option<&str>,
    asked: &IndexerSearchRequest,
) -> Result<BrokerResponse, HostError> {
    host.call_capability(
        &BrokerRequest::new(service::INDEXER_SEARCH).plugin(plugin).media_type(media_type).payload(json!(asked)),
    )
    .await
}

/// Each indexer's answer in `resp`: its releases, or why none.
fn each(resp: BrokerResponse) -> Vec<(String, Result<Vec<Release>, Failure>)> {
    let failed = resp.failures.into_iter().map(|f| (f.plugin.clone(), Err(f)));
    let answered = resp.answers.into_iter().map(|a| {
        let plugin = a.plugin.clone();
        let (found, unread) = IndexerSearchResponse::merge(BrokerResponse { answers: vec![a], failures: vec![] });
        (plugin, unread.into_iter().next().map_or(Ok(found), Err))
    });
    failed.chain(answered).collect()
}

/// A release's key in a feed: its indexer's id for it, else its name.
fn key(r: &Release) -> &str {
    if r.guid.trim().is_empty() { &r.title } else { &r.guid }
}

/// How the manager stands with each indexer it has heard from, by id;
/// none, said, when that can't be read (each is asked).
pub(crate) async fn standings() -> BTreeMap<String, Standing> {
    match Collection::<Standing>::default().list().await {
        Ok(all) => all.into_iter().map(|s| (s.id.clone(), s)).collect(),
        Err(e) => {
            tracing::warn!("indexers' standing unread, none held: {e}");
            BTreeMap::new()
        }
    }
}

/// Keeps `standing`; said if it can't be.
async fn keep(standing: &Standing) {
    if let Err(e) = Collection::<Standing>::default().put(standing).await {
        tracing::warn!("indexer {}'s standing not kept: {e}", standing.id);
    }
}
