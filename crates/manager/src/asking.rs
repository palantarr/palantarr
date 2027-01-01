//! The catalogue as one scan asks it to identify the scan's files: each
//! question once, at most [`CALLS_PER_SCAN`] calls, and none after one it
//! didn't answer (its limit, an outage, a refused key). A file it couldn't
//! ask about waits for a later scan, kept by its name meanwhile: a large
//! library's first scan spreads over scans instead of one burst, and a
//! catalogue saying "not now" is heard once a scan, not once a file; one
//! saying "not until" isn't asked before then. What identifying leaves of
//! the calls looks up the details of titles identified
//! ([`Collection::look_up_details`](crate::Collection::look_up_details)),
//! the rest waiting alike.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

use chrono::{DateTime, Utc};
use palantarr_sdk::{CatalogueTitle, sync::Locked as _};
use serde::{Deserialize, Serialize};

use crate::{
    History,
    catalogue::{Heard, Unanswered},
};

/// The most catalogue calls one scan makes. A scan runs every 15 minutes
/// ([`jobs`](crate::jobs)): 250 calls take about a minute at the pace the
/// stricter catalogues allow (a few a second) and come to 1,000 an hour,
/// inside the hourly limits they set; a 10,000-title first scan is
/// identified over about 40 scans, every file kept by its name from the
/// first.
pub const CALLS_PER_SCAN: usize = 250;

/// How a scan's identifying went: the files it asked about (new, or kept
/// without catalogue ids), those identified, and those waiting for a later
/// scan; the titles whose details it looked up, and those waiting; and on
/// what they wait, or, when the catalogue refused palantarr's key, who
/// refused it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identifying {
    pub asked: usize,
    pub identified: usize,
    pub waiting: usize,
    #[serde(default)]
    pub looked_up: usize,
    #[serde(default)]
    pub lookups_waiting: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

impl Identifying {
    /// Said, when any wait: the files, then the titles' details.
    pub fn said(&self) -> Option<String> {
        let (looked_up, waiting) = (self.looked_up, self.lookups_waiting);
        let files = (self.waiting > 0).then(|| {
            (format!("Identified {} of {} file(s); {}", self.identified, self.asked, self.waiting), "not identified")
        });
        let details = (waiting > 0).then(|| {
            let asked = looked_up + waiting;
            (format!("Looked up the details of {looked_up} of {asked} title(s); {waiting}"), "not looked up")
        });
        let counted: Vec<_> = files.into_iter().chain(details).collect();
        let said: Vec<String> = match (&self.refused, &self.waiting_on) {
            (Some(who), _) => {
                let why = format!(
                    ": the catalogue refused palantarr's key ({who}): an admin sets a working one in its settings."
                );
                let last = counted.len().saturating_sub(1);
                let end = |n| if n == last { why.as_str() } else { "." };
                counted.iter().enumerate().map(|(n, (c, not))| format!("{c} {not}{}", end(n))).collect()
            }
            (None, Some(on)) => counted.iter().map(|(c, _)| format!("{c} waiting on {on}.")).collect(),
            (None, None) => vec![],
        };
        (!said.is_empty()).then(|| said.join(" "))
    }
}

/// When the catalogue said not to be asked before: a manager's, kept by
/// its [`History`] and shared by its scans, so a limit heard in one holds
/// the next.
#[derive(Clone, Debug, Default)]
pub(crate) struct Resting(Arc<Mutex<Option<DateTime<Utc>>>>);

impl Resting {
    /// When it may be asked again, if that's still to come.
    fn until(&self) -> Option<DateTime<Utc>> {
        self.0.locked().filter(|until| *until > Utc::now())
    }

    fn rest_until(&self, until: DateTime<Utc>) {
        *self.0.locked() = Some(until);
    }
}

/// The catalogue as one scan asks it ([`Asking::scan`]), or one `identify`
/// call (unbounded: [`Asking::default`]).
#[derive(Debug, Default)]
pub struct Asking {
    /// The calls it may make; none, unbounded.
    budget: Option<usize>,
    calls: usize,
    /// Why it stopped asking: how the catalogue didn't answer.
    stopped: Option<Stopped>,
    /// When a limit it hears ends, kept for the scans after it.
    resting: Resting,
    /// Its answers, by question.
    answers: HashMap<String, Option<CatalogueTitle>>,
    /// The questions no catalogue was set up to answer.
    unset: HashSet<String>,
    /// Whether `identify.hints` aren't asked again: nobody gives them, or
    /// they failed.
    pub(crate) hints_stopped: bool,
    asked: usize,
    waiting: usize,
    looked_up: usize,
    lookups_waiting: usize,
}

/// How the catalogue stopped a scan's asking.
#[derive(Debug)]
enum Stopped {
    /// It didn't answer: why.
    Waiting(String),
    /// It refused palantarr's key: who.
    Refused(String),
    /// It's limiting palantarr until then.
    Limited(DateTime<Utc>),
}

impl Asking {
    /// A scan's by the manager with `history`: at most [`CALLS_PER_SCAN`]
    /// calls, and none while the catalogue limits it (a limit an earlier
    /// scan heard).
    pub fn scan(history: &History) -> Self {
        let resting = history.resting.clone();
        let stopped = resting.until().map(Stopped::Limited);
        Asking { budget: Some(CALLS_PER_SCAN), stopped, resting, ..Default::default() }
    }

    /// How its files' identifying went.
    pub fn identifying(&self) -> Identifying {
        let waiting_on = match (&self.stopped, self.budget) {
            (Some(Stopped::Waiting(why)), _) => Some(format!("the catalogue ({why})")),
            (Some(Stopped::Limited(until)), _) => {
                Some(format!("the catalogue, limiting requests until {}", until.format("%Y-%m-%d %H:%M:%S UTC")))
            }
            (Some(Stopped::Refused(_)), _) => None,
            (None, Some(budget)) if self.waiting + self.lookups_waiting > 0 => {
                Some(format!("this scan's {budget} catalogue calls"))
            }
            _ => None,
        };
        let refused = match &self.stopped {
            Some(Stopped::Refused(who)) => Some(who.clone()),
            _ => None,
        };
        let (asked, waiting) = (self.asked, self.waiting);
        let (looked_up, lookups_waiting) = (self.looked_up, self.lookups_waiting);
        Identifying { asked, identified: asked - waiting, waiting, looked_up, lookups_waiting, waiting_on, refused }
    }

    /// Whether it asks no more: its calls are spent, or the catalogue
    /// didn't answer one.
    pub(crate) fn stopped(&self) -> bool {
        self.stopped.is_some() || self.budget.is_some_and(|b| self.calls >= b)
    }

    /// The catalogue's answer to `question`, asked (`ask`) only the first
    /// time; none when it can't be asked ([`Self::stopped`]), or wasn't
    /// answered, which stops it. Asked only for want of setting up, it's
    /// no answer ([`Self::set_up`] says so), and asking goes on.
    pub(crate) async fn answer(
        &mut self,
        question: String,
        ask: impl Future<Output = Result<Option<CatalogueTitle>, Unanswered>>,
    ) -> Option<Option<CatalogueTitle>> {
        if let Some(answer) = self.answers.get(&question) {
            return Some(answer.clone());
        }
        if self.stopped() {
            return None;
        }
        self.calls += 1;
        let answer = match ask.await {
            Ok(answer) => answer,
            Err(e) if e.heard() == Heard::NotSetUp => {
                self.unset.insert(question.clone());
                None
            }
            Err(e) => {
                self.stop(&e);
                return None;
            }
        };
        self.answers.insert(question, answer.clone());
        Some(answer)
    }

    /// Whether a catalogue was set up to answer `question`, as far as it was
    /// asked ([`Self::answer`]).
    pub(crate) fn set_up(&self, question: &str) -> bool {
        !self.unset.contains(question)
    }

    /// Stops asking: `e`, how the catalogue didn't answer. A limit saying
    /// until when is kept for the scans after.
    fn stop(&mut self, e: &Unanswered) {
        let heard = e.heard();
        tracing::warn!(error = %e, ?heard, "scan: the catalogue didn't answer; the rest wait for a later scan");
        self.stopped = Some(match heard {
            Heard::Refused => Stopped::Refused(e.to_string()),
            Heard::Limited(Some(until)) => {
                self.resting.rest_until(until);
                Stopped::Limited(until)
            }
            _ => Stopped::Waiting(e.to_string()),
        });
    }

    /// Counts `asked` files asked about, of which `waiting` wait.
    pub(crate) fn count(&mut self, asked: usize, waiting: usize) {
        self.asked += asked;
        self.waiting += waiting;
    }

    /// Counts `looked_up` titles' details looked up, and `waiting` titles
    /// waiting for theirs.
    pub(crate) fn count_lookups(&mut self, looked_up: usize, waiting: usize) {
        self.looked_up += looked_up;
        self.lookups_waiting += waiting;
    }
}
