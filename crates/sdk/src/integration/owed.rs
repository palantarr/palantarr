//! Titles that arrived while the upstream didn't answer: each kept in the
//! plugin's store, and told again by a job until the upstream takes it. An
//! event is delivered once, so nothing else would tell it.

use async_trait::async_trait;
use chrono::{Duration, Utc};

use super::{Arrivals, Integration};
use crate::{
    JobOutcome, Manifest, PluginEvent, ScheduledJob, event_matches,
    events::MEDIA_AVAILABLE,
    plugin::PluginError,
    runtime::{self, Expect, Host},
};

const COLLECTION: &str = "arrivals";
const JOB: &str = "arrivals";
const EVERY_SECS: u64 = 60;
/// How long one is told again: an upstream that turns it down so long won't
/// take it, and scans of its own have found it if it's to be found.
const FOR: Duration = Duration::days(7);

/// The job that tells `m`'s upstream again, if it hears of arrivals.
pub(super) fn job(m: &Manifest) -> Option<ScheduledJob> {
    m.subscriptions.iter().any(|s| event_matches(s, MEDIA_AVAILABLE)).then(|| {
        ScheduledJob::every(JOB, "Pick up new titles", EVERY_SECS)
            .describe(format!("Tells {} again of the titles that arrived while it didn't answer.", m.name))
    })
}

/// Whether `id` is [`job`]'s, of `m`.
pub(super) fn is_job(m: &Manifest, id: &str) -> bool {
    job(m).is_some_and(|j| j.id == id)
}

#[async_trait]
pub(super) trait Owing: Integration + Arrivals {
    /// Has the upstream pick up what `event` says arrived; kept for the job
    /// when it fails.
    async fn hear(&self, event: PluginEvent) -> Result<(), PluginError> {
        let Err(e) = self.tell(&event).await else { return Ok(()) };
        let Some(host) = runtime::host().filter(|_| may_pass(&e)) else { return Err(e) };
        let kept = host.store().put(COLLECTION, &event.id, &event, Expect::Any).await;
        let _ = kept.map_err(|not| PluginError::Upstream(format!("{e}; and not kept to be told again: {not}")))?;
        crate::log::warn!(event = event.id; "a new title isn't picked up yet, and is told again: {e}");
        Ok(())
    }

    /// Tells the upstream again of each arrival kept.
    async fn tell_again(&self) -> Result<JobOutcome, PluginError> {
        let Some(host) = runtime::host() else { return Ok(JobOutcome::ok("nothing kept")) };
        let owed = host.store().list_all::<PluginEvent>(COLLECTION, "", None).await?;
        if owed.is_empty() {
            return Ok(JobOutcome::ok("no title waits"));
        }
        let up = self.check_upstream(&Self::config()?).await;
        if !up.ok {
            return Ok(JobOutcome::failed(format!("{} new title(s) wait: {}", owed.len(), up.message)));
        }
        let (mut told, mut waiting, mut given_up, mut why) = (0, 0, 0, None);
        for doc in &owed {
            match self.tell(&doc.value).await {
                Ok(()) => told += 1,
                Err(e) => {
                    crate::log::warn!(event = doc.value.id; "a new title isn't picked up: {e}");
                    why = Some(e.to_string());
                    if may_pass(&e) && Utc::now() - doc.value.at < FOR {
                        waiting += 1;
                        continue;
                    }
                    given_up += 1;
                }
            }
            forget(&host, &doc.value.id).await?;
        }
        let said = [(told, "picked up"), (waiting, "still wait"), (given_up, "given up on")];
        let said: Vec<_> =
            said.iter().filter(|(n, _)| *n > 0).map(|(n, what)| format!("{n} new title(s) {what}")).collect();
        let said = said.join(", ");
        Ok(match why {
            None => JobOutcome::ok(said),
            Some(e) => JobOutcome::failed(format!("{said}: {e}")),
        })
    }

    async fn tell(&self, event: &PluginEvent) -> Result<(), PluginError> {
        match event.arrived(&self.manifest()) {
            Some((arrived, media_type)) => self.arrived(&Self::config()?, &arrived, media_type).await,
            None => Ok(()),
        }
    }
}

impl<P: Integration + Arrivals> Owing for P {}

/// Whether what `e` says may pass: the upstream's failing, not the title.
fn may_pass(e: &PluginError) -> bool {
    matches!(e, PluginError::Upstream(_) | PluginError::Failed { .. })
}

async fn forget(host: &Host, id: &str) -> Result<(), PluginError> {
    let _ = host.store().delete(COLLECTION, id, Expect::Any).await?;
    Ok(())
}

#[cfg(all(test, feature = "plugin"))]
mod tests {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    };

    use super::super::{Configured, Integrated};
    use super::*;
    use crate::{
        CheckOutcome, EmitEvent, MediaType,
        events::MediaAvailable,
        plugin::{Plugin, UiFile},
        testing::FakeServer,
    };

    /// An upstream that's `up` or not, and the titles it was told of.
    #[derive(Clone, Default)]
    struct Shelf {
        up: Arc<AtomicBool>,
        told: Arc<Mutex<Vec<String>>>,
    }

    impl Configured for Shelf {
        type Config = ();

        fn config() -> Result<(), PluginError> {
            Ok(())
        }
    }

    #[async_trait]
    impl Integration for Shelf {
        fn manifest(&self) -> Manifest {
            Manifest {
                subscriptions: vec![MEDIA_AVAILABLE.into()],
                media_types: vec![MediaType::new("zine", "Zines")],
                ..Manifest::new("shelf", "Shelf", "0.1.0")
            }
        }

        fn doc_file(&self, _path: &str) -> Option<UiFile> {
            None
        }

        async fn check_upstream(&self, (): &()) -> CheckOutcome {
            if self.up.load(Relaxed) { CheckOutcome::ok("up") } else { CheckOutcome::failed("no answer") }
        }
    }

    #[async_trait]
    impl Arrivals for Shelf {
        async fn arrived(&self, (): &(), arrived: &MediaAvailable, _: &str) -> Result<(), PluginError> {
            if arrived.title == "Refused" {
                return Err(PluginError::BadRequest("not one it takes".into()));
            }
            if !self.up.load(Relaxed) || arrived.title == "Stuck" {
                return Err(PluginError::Upstream("no answer".into()));
            }
            self.told.lock().expect("no test panics holding it").push(arrived.title.clone());
            Ok(())
        }
    }
    crate::lacks!(Shelf: Views, Datasets, Artwork, Watching, Brokered, Assets, Requests, Jobs);

    fn arrival(id: &str, title: &str) -> PluginEvent {
        let arrived = MediaAvailable { title: title.into(), ..Default::default() };
        EmitEvent::of(MEDIA_AVAILABLE, "zine", id, &arrived).stamped(id.into(), "a-manager")
    }

    #[tokio::test]
    async fn a_title_that_arrives_while_the_upstream_is_down_is_told_once_it_is_up() {
        let shelf = Shelf::default();
        let p = Integrated(shelf.clone());
        let server = FakeServer::start().await;
        server
            .within(async {
                p.on_event(arrival("e1", "Inkwell")).await.unwrap();
                p.on_event(arrival("e2", "Harbour")).await.unwrap();
                let waits = p.run_job(JOB).await.unwrap();
                assert_eq!(waits, JobOutcome::failed("2 new title(s) wait: no answer"), "the job says so");

                shelf.up.store(true, Relaxed);
                // Its process a new one meanwhile: what's kept is the server's.
                let p = Integrated(shelf.clone());
                assert_eq!(p.run_job(JOB).await.unwrap(), JobOutcome::ok("2 new title(s) picked up"));
                assert_eq!(*shelf.told.lock().unwrap(), ["Inkwell", "Harbour"]);
                assert_eq!(p.run_job(JOB).await.unwrap(), JobOutcome::ok("no title waits"), "each told once");
            })
            .await;
    }

    #[tokio::test]
    async fn one_the_upstream_will_never_take_is_not_kept() {
        let p = Integrated(Shelf::default());
        FakeServer::serving(async {
            assert!(p.on_event(arrival("e1", "Refused")).await.is_err());
            assert_eq!(p.run_job(JOB).await.unwrap(), JobOutcome::ok("no title waits"));

            p.0.up.store(true, Relaxed);
            p.on_event(arrival("e2", "Stuck")).await.unwrap();
            let waits = JobOutcome::failed("1 new title(s) still wait: upstream: no answer");
            assert_eq!([p.run_job(JOB).await.unwrap(), p.run_job(JOB).await.unwrap()], [waits.clone(), waits]);
        })
        .await;
    }

    #[tokio::test]
    async fn one_the_upstream_turns_down_for_a_week_is_given_up_on() {
        let p = Integrated(Shelf { up: Arc::new(true.into()), ..Default::default() });
        FakeServer::serving(async {
            let long_ago = PluginEvent { at: Utc::now() - FOR - Duration::hours(1), ..arrival("e1", "Stuck") };
            p.on_event(long_ago).await.unwrap();
            assert_eq!(
                p.run_job(JOB).await.unwrap(),
                JobOutcome::failed("1 new title(s) given up on: upstream: no answer")
            );
            assert_eq!(p.run_job(JOB).await.unwrap(), JobOutcome::ok("no title waits"));
        })
        .await;
    }

    #[test]
    fn only_a_plugin_that_hears_of_arrivals_has_the_job() {
        let jobs = |m: Manifest| job(&m).map(|j| j.id);
        assert_eq!(jobs(Shelf::default().manifest()).as_deref(), Some(JOB));
        assert_eq!(jobs(Manifest::new("deaf", "Deaf", "0.1.0")), None);
        assert_eq!(Integrated(Shelf::default()).manifest().jobs.len(), 1);
    }
}
