//! Plugins that failed to answer a merged view's call, not waited on again:
//! the next views answer from the failure at once, and the plugin is asked
//! again behind them, on a backoff, until it answers.

use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use palantarr_sdk::{FailureKind, sync::Locked as _, under_way::UnderWay};
use serde::{Serialize, de::DeserializeOwned};

use super::{
    Deadline, PLUGIN_TIMEOUT,
    calls::{Who, call, get},
};
use crate::{body::CallFailed, clock::Clock, registry::Plugin};

/// How long after failing a plugin is first asked again.
pub const RETRY_FIRST: Duration = Duration::from_secs(30);

/// The longest a failing plugin waits to be asked again: the wait doubles
/// with each retry that fails, up to this.
pub const RETRY_MAX: Duration = Duration::from_secs(300);

/// How long a view waits on the retry it sent: one that answers by then is
/// its answer, any other goes on behind.
const RETRY_GRACE: Duration = Duration::from_millis(250);

/// The plugins failing to answer, by plugin and service: one timed out,
/// unreachable or answering `5xx` (a `4xx` is it answering). While one
/// fails, a call to it fails at once, saying since when and why as it
/// last failed (timed out, its upstream refusing it ...), and the first
/// call past its wait sends a retry, one at a time, waited on for
/// [`RETRY_GRACE`] and then left behind; one that answers ends it, and the
/// plugin's other failures. Forgotten when the plugin changes, starts
/// again (it's issued another key), or answers from another URL or
/// version; and, for one that couldn't be reached, once it registers again.
/// One that failed otherwise stands through that: what's wrong isn't the
/// way to it.
#[derive(Clone, Default)]
pub struct Breaker {
    clock: Clock,
    failing: Arc<Mutex<HashMap<Key, Failing>>>,
}

impl Breaker {
    pub fn new(clock: Clock) -> Self {
        Breaker { clock, failing: Default::default() }
    }

    /// Asks `p` for `service` for `who`, as [`call`] does, unless it's failing.
    pub fn call<T, B>(
        &self,
        who: Who,
        p: &Plugin,
        service: &str,
        body: &B,
        deadline: Deadline,
    ) -> impl Future<Output = Result<T, CallFailed>> + use<'_, T, B>
    where
        T: DeserializeOwned + Send + 'static,
        B: Serialize + 'static,
    {
        self.ask(Asking::new(p, service), deadline, call(who, p, service, body))
    }

    /// Asks `p` for `path` (`GET`, with `query`) for `who`, as [`get`]
    /// does, unless it's failing: what a fill's data is read by.
    pub fn get<T, Q>(
        &self,
        who: Who,
        p: &Plugin,
        path: &str,
        query: &Q,
        deadline: Deadline,
    ) -> impl Future<Output = Result<T, CallFailed>> + use<'_, T, Q>
    where
        T: DeserializeOwned + Send + 'static,
        Q: Serialize + 'static,
    {
        self.ask(Asking::new(p, path), deadline, get(who, p, path, query))
    }

    /// `call`'s answer by `deadline`, its failure noted; or, while the
    /// plugin it asks fails, that failure at once.
    pub(super) async fn ask<T, F>(&self, asking: Asking, deadline: Deadline, call: F) -> Result<T, CallFailed>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, CallFailed>> + Send + 'static,
    {
        match self.turn(&asking) {
            Turn::Ask => {
                let answer = deadline.within(call).await;
                self.answered(&asking, answer.as_ref().err(), false);
                answer
            }
            Turn::Refuse(why) => Err(why),
            Turn::Retry(why) => {
                let breaker = self.clone();
                let retry = tokio::spawn(async move {
                    // Never answered, it would be refused for good.
                    let under_way = UnderWay::new(|_| breaker.stopped(&asking));
                    let answer = Deadline::after(PLUGIN_TIMEOUT).within(call).await;
                    breaker.answered(&asking, answer.as_ref().err(), true);
                    under_way.over();
                    answer
                });
                match tokio::time::timeout(RETRY_GRACE, retry).await {
                    Ok(Ok(Ok(answer))) => Ok(answer),
                    _ => Err(why),
                }
            }
        }
    }

    /// Forgets that `plugin` failed: it changed.
    pub fn forget(&self, plugin: &str) {
        self.failing.locked().retain(|(p, _), _| p != plugin);
    }

    /// Whether to ask now, or answer from the failure (sending a retry if
    /// one is due).
    fn turn(&self, asking: &Asking) -> Turn {
        let mut failing = self.failing.locked();
        let Some(f) = failing.get_mut(&asking.key) else {
            return Turn::Ask;
        };
        if !f.same(asking) || f.reached_since(asking) {
            failing.remove(&asking.key);
            return Turn::Ask;
        }
        let why = f.why();
        if f.retrying || self.clock.now() < f.retry_at {
            return Turn::Refuse(why);
        }
        f.retrying = true;
        Turn::Retry(why)
    }

    /// Notes that a retry of `asking` stopped without an answer or an error:
    /// it's asked again after its wait.
    fn stopped(&self, asking: &Asking) {
        if let Some(f) = self.failing.locked().get_mut(&asking.key).filter(|f| f.same(asking)) {
            f.retry_at = self.clock.now() + f.wait;
            f.retrying = false;
        }
    }

    /// Notes how a call to `asking` ended: answered, or `error`.
    fn answered(&self, asking: &Asking, error: Option<&CallFailed>, retried: bool) {
        let mut failing = self.failing.locked();
        let Some(error) = error.filter(|e| unanswered(e)) else {
            if failing.get(&asking.key).is_some_and(|f| f.same(asking)) {
                failing.retain(|(p, _), _| *p != asking.key.0);
            }
            return;
        };
        let now = self.clock.now();
        match failing.get_mut(&asking.key).filter(|f| f.same(asking)) {
            Some(f) => {
                f.error.clone_from(error);
                f.failed_at = now;
                if retried {
                    f.wait = (f.wait * 2).min(RETRY_MAX);
                    f.retry_at = now + f.wait;
                    f.retrying = false;
                }
            }
            None => {
                let f = Failing {
                    url: asking.url.clone(),
                    version: asking.version.clone(),
                    issued: asking.issued.clone(),
                    failed_at: now,
                    since: Utc::now(),
                    error: error.clone(),
                    wait: RETRY_FIRST,
                    retry_at: now + RETRY_FIRST,
                    retrying: false,
                };
                failing.insert(asking.key.clone(), f);
            }
        }
    }
}

/// A call to a plugin for a service, as the breaker knows it: built while
/// the plugin is at hand.
pub(super) struct Asking {
    key: Key,
    url: String,
    version: String,
    /// The key it was issued: another for each process.
    issued: String,
    last_seen: Instant,
}

impl Asking {
    pub(super) fn new(p: &Plugin, service: &str) -> Self {
        Asking {
            key: (p.manifest.id.clone(), service.to_owned()),
            url: p.url.clone(),
            version: p.manifest.version.clone(),
            issued: p.key.clone(),
            last_seen: p.last_seen,
        }
    }
}

/// A plugin and the service asked of it.
type Key = (String, String);

struct Failing {
    url: String,
    version: String,
    issued: String,
    /// When it last failed.
    failed_at: Instant,
    since: DateTime<Utc>,
    error: CallFailed,
    /// How long after the last failure it's asked again.
    wait: Duration,
    retry_at: Instant,
    retrying: bool,
}

impl Failing {
    /// Whether it's the plugin `asking` asks: the same process, at the same
    /// URL and version.
    fn same(&self, asking: &Asking) -> bool {
        self.url == asking.url && self.version == asking.version && self.issued == asking.issued
    }

    /// Whether it couldn't be reached, and has registered since.
    fn reached_since(&self, asking: &Asking) -> bool {
        unreached(&self.error) && asking.last_seen > self.failed_at
    }

    /// Why a call fails at once: since when, and why it last failed.
    fn why(&self) -> CallFailed {
        let since = self.since.format("%Y-%m-%d %H:%M:%S UTC");
        CallFailed { error: format!("failing since {since}: {}", self.error.error), why: self.error.why.clone() }
    }
}

enum Turn {
    Ask,
    Refuse(CallFailed),
    Retry(CallFailed),
}

/// Whether `error` is a plugin not answering: anything but its refusal
/// (an HTTP status below 500) or an answer the server couldn't read.
fn unanswered(error: &CallFailed) -> bool {
    match error.error.strip_prefix("HTTP ") {
        Some(status) => status.starts_with('5'),
        None => !error.error.starts_with("unexpected answer"),
    }
}

/// Whether `error` is a call that didn't reach the plugin, rather than one
/// it answered or ran out of time in.
fn unreached(error: &CallFailed) -> bool {
    !error.error.starts_with("HTTP ") && error.why.kind != FailureKind::TimedOut
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn plugin(url: &str) -> Plugin {
        Plugin {
            url: url.into(),
            manifest: palantarr_sdk::Manifest { id: "p".into(), version: "0".into(), ..Default::default() },
            last_seen: Instant::now(),
            key: String::new(),
            settings: Default::default(),
            install: None,
        }
    }

    /// A breaker, a plugin, and how often it's been asked.
    fn asking_none() -> (Breaker, Plugin, Arc<AtomicUsize>) {
        (Breaker::new(Clock::default()), plugin("http://p.example"), Default::default())
    }

    /// Asks `breaker` for `p`'s answer, `answer`, counting what's asked.
    async fn ask(
        breaker: &Breaker,
        p: &Plugin,
        asked: &Arc<AtomicUsize>,
        answer: Result<(), &str>,
    ) -> Result<(), String> {
        let asked = asked.clone();
        let answer = answer.map_err(|e| CallFailed::from(e.to_owned()));
        let call = async move {
            asked.fetch_add(1, Ordering::SeqCst);
            answer
        };
        breaker.ask(Asking::new(p, "calendar"), Deadline::after(PLUGIN_TIMEOUT), call).await.map_err(|e| e.error)
    }

    /// Lets a retry sent behind run.
    async fn settle() {
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

    #[test]
    fn a_refusal_or_an_unreadable_answer_is_the_plugin_answering() {
        for answered in ["HTTP 404 Not Found: no such item", "HTTP 401 Unauthorized", "unexpected answer: EOF"] {
            assert!(!unanswered(&answered.to_owned().into()), "{answered}");
        }
        let failed = ["HTTP 502 Bad Gateway: down", "timed out: the call's deadline passed", "error sending request"];
        for unanswered_ in failed {
            assert!(unanswered(&unanswered_.to_owned().into()), "{unanswered_}");
        }
    }

    #[tokio::test]
    async fn a_failing_plugin_is_retried_behind_on_a_doubling_wait_until_it_answers() {
        let (breaker, p, asked) = asking_none();
        assert!(ask(&breaker, &p, &asked, Err("HTTP 503 Service Unavailable")).await.is_err());

        let why = ask(&breaker, &p, &asked, Ok(())).await.unwrap_err();
        assert!(why.starts_with("failing since ") && why.ends_with(": HTTP 503 Service Unavailable"), "{why}");
        assert_eq!(asked.load(Ordering::SeqCst), 1, "not asked while it waits");

        // Past the wait: retried behind, failing again, so twice as long.
        breaker.clock.advance(RETRY_FIRST);
        assert!(ask(&breaker, &p, &asked, Err("timed out")).await.is_err(), "the retry failed");
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        breaker.clock.advance(RETRY_FIRST);
        assert!(ask(&breaker, &p, &asked, Ok(())).await.unwrap_err().ends_with(": timed out"));
        assert_eq!(asked.load(Ordering::SeqCst), 2, "the wait doubled");

        breaker.clock.advance(RETRY_FIRST);
        assert_eq!(ask(&breaker, &p, &asked, Ok(())).await, Ok(()), "the retry's own answer");
        assert_eq!(ask(&breaker, &p, &asked, Ok(())).await, Ok(()), "it answered: asked again");
        assert_eq!(asked.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn a_retry_that_takes_long_goes_on_behind() {
        let (breaker, p, asked) = asking_none();
        assert!(ask(&breaker, &p, &asked, Err("HTTP 503 Service Unavailable")).await.is_err());
        breaker.clock.advance(RETRY_FIRST);
        let (let_go, held) = tokio::sync::oneshot::channel::<()>();
        let slow = async move {
            let _ = held.await;
            Ok(())
        };
        let behind = breaker.ask(Asking::new(&p, "calendar"), Deadline::after(PLUGIN_TIMEOUT), slow).await;
        assert!(behind.unwrap_err().error.starts_with("failing since "));
        let_go.send(()).unwrap();
        settle().await;
        assert_eq!(ask(&breaker, &p, &asked, Ok(())).await, Ok(()), "it answered behind");
    }

    #[tokio::test]
    async fn a_retry_that_never_ends_well_leaves_the_plugin_to_be_asked_again() {
        let (breaker, p, asked) = asking_none();
        assert!(ask(&breaker, &p, &asked, Err("HTTP 503 Service Unavailable")).await.is_err());
        breaker.clock.advance(RETRY_FIRST);
        let fault = async { panic!("a fault while it's read") };
        let refused: Result<(), _> =
            breaker.ask(Asking::new(&p, "calendar"), Deadline::after(PLUGIN_TIMEOUT), fault).await;
        assert!(refused.unwrap_err().error.starts_with("failing since "));
        settle().await;
        assert!(ask(&breaker, &p, &asked, Ok(())).await.is_err(), "not at once");
        breaker.clock.advance(RETRY_FIRST * 2);
        assert_eq!(ask(&breaker, &p, &asked, Ok(())).await, Ok(()), "asked again after its wait");
    }

    #[tokio::test]
    async fn a_plugin_reached_again_is_asked_at_once_and_one_started_again_for_everything() {
        let (breaker, mut p, asked) = asking_none();
        let registers = |p: &mut Plugin| {
            breaker.clock.advance(Duration::from_secs(1));
            p.last_seen = breaker.clock.now();
        };
        assert!(ask(&breaker, &p, &asked, Err("error sending request")).await.is_err());
        assert!(ask(&breaker, &p, &asked, Ok(())).await.is_err(), "not back yet");
        registers(&mut p);
        assert_eq!(ask(&breaker, &p, &asked, Ok(())).await, Ok(()), "reached again");

        assert!(ask(&breaker, &p, &asked, Err("HTTP 503 Service Unavailable")).await.is_err());
        registers(&mut p);
        assert!(ask(&breaker, &p, &asked, Ok(())).await.is_err(), "it was reached all along");
        p.key = "another".into();
        assert_eq!(ask(&breaker, &p, &asked, Ok(())).await, Ok(()), "started again");
    }

    #[tokio::test]
    async fn an_answer_ends_the_plugins_other_failures() {
        let breaker = Breaker::new(Clock::default());
        let p = plugin("http://p.example");
        let asked = |service: &str, answer: Result<(), &str>| {
            let answer = answer.map_err(|e| CallFailed::from(e.to_owned()));
            breaker.ask(Asking::new(&p, service), Deadline::after(PLUGIN_TIMEOUT), async move { answer })
        };
        assert!(asked("calendar", Err("HTTP 503 Service Unavailable")).await.is_err());
        breaker.clock.advance(RETRY_FIRST);
        assert!(asked("search", Err("HTTP 503 Service Unavailable")).await.is_err());
        assert!(asked("progress", Ok(())).await.is_ok(), "one that never failed says nothing of the others");
        assert!(asked("search", Ok(())).await.is_err());
        assert!(asked("calendar", Ok(())).await.is_ok(), "its retry answered");
        assert!(asked("search", Ok(())).await.is_ok(), "so this is asked again");
    }

    #[tokio::test]
    async fn why_it_failed_is_said_again_while_it_fails() {
        let breaker = Breaker::new(Clock::default());
        let p = plugin("http://p.example");
        let asked = |answer: Result<(), CallFailed>| {
            breaker.ask(Asking::new(&p, "calendar"), Deadline::after(PLUGIN_TIMEOUT), async move { answer })
        };
        let limited =
            CallFailed { error: "HTTP 503 Service Unavailable".into(), why: palantarr_sdk::Why::limited(None) };
        assert_eq!(asked(Err(limited.clone())).await, Err(limited.clone()));
        let again = asked(Ok(())).await.unwrap_err();
        assert!(again.error.starts_with("failing since ") && again.error.ends_with(&limited.error), "{again}");
        assert_eq!(again.why, limited.why);

        let timed_out = Deadline::after(Duration::ZERO).within(std::future::pending::<Result<(), CallFailed>>()).await;
        assert_eq!(timed_out.unwrap_err().why, palantarr_sdk::Why::timed_out(), "the server's own time running out");
    }

    #[tokio::test]
    async fn a_refusal_another_url_or_a_change_is_asked_at_once() {
        let (breaker, p, asked) = asking_none();
        assert!(ask(&breaker, &p, &asked, Err("HTTP 404 Not Found")).await.is_err());
        assert!(ask(&breaker, &p, &asked, Err("error sending request")).await.is_err());
        assert_eq!(asked.load(Ordering::SeqCst), 2, "a refusal is an answer");

        let moved = plugin("http://elsewhere.example");
        assert_eq!(ask(&breaker, &moved, &asked, Ok(())).await, Ok(()), "redeployed");
        assert!(ask(&breaker, &p, &asked, Err("error sending request")).await.is_err());
        breaker.forget("p");
        assert_eq!(ask(&breaker, &p, &asked, Ok(())).await, Ok(()), "forgotten");
        assert_eq!(asked.load(Ordering::SeqCst), 5);
    }
}
