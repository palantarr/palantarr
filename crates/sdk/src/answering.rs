//! Touching a folder that may not answer. A share whose machine went away
//! neither gives a file nor fails to, for as long as it's gone, and what
//! touches it stays where it is. So it's touched on a thread of its own, for
//! so long and no longer; and while one touch is stuck, the next are told so
//! at once, instead of getting stuck too.
//!
//! In a component the host does the file calls, on threads of its own, and
//! ends the whole call at its deadline: there `work` runs in place.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::CheckOutcome;

/// How a folder being read for long is asked whether it answers.
#[derive(Clone, Copy, Debug)]
pub struct Patience {
    /// How long after the last answer it's asked again.
    pub every: Duration,
    /// How long it may take to answer: a slow one does.
    pub at_most: Duration,
    /// Asks it: any answer will do, an error too.
    pub ask: fn(&Path),
}

impl Default for Patience {
    fn default() -> Self {
        Self { every: Duration::from_secs(10), at_most: Duration::from_secs(60), ask: list }
    }
}

/// The least that has a folder's own machine answer.
fn list(folder: &Path) {
    // told: that it answered, a refusal too, is all that's asked.
    if let Ok(mut entries) = std::fs::read_dir(folder) {
        entries.next();
    }
}

/// A folder that isn't answering, and for how long.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotAnswering {
    folder: PathBuf,
    waited: Duration,
}

impl std::fmt::Display for NotAnswering {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} isn't answering (for {}s)", self.folder.display(), self.waited.as_secs().max(1))
    }
}

impl std::error::Error for NotAnswering {}

impl Patience {
    /// What `work`, which reads `folder` off the async threads, comes to;
    /// or that `folder` isn't answering: from the start, `work` then not
    /// begun, or meanwhile, `work` then dropped where it waits.
    pub async fn with<T>(&self, folder: &Path, work: impl Future<Output = T>) -> Result<T, NotAnswering> {
        #[cfg(feature = "plugin")]
        {
            use futures::future::{Either, select};
            self.asked(folder).await?;
            match select(std::pin::pin!(work), std::pin::pin!(self.unanswered(folder))).await {
                Either::Left((done, _)) => Ok(done),
                Either::Right((silent, _)) => Err(silent),
            }
        }
        #[cfg(not(feature = "plugin"))]
        {
            let _ = folder;
            Ok(work.await)
        }
    }

    #[cfg(feature = "plugin")]
    async fn asked(&self, folder: &Path) -> Result<(), NotAnswering> {
        let (ask, at) = (self.ask, folder.to_path_buf());
        within(folder, self.at_most, move || ask(&at)).await
    }

    /// Asks `folder` over and over, until it doesn't answer.
    #[cfg(feature = "plugin")]
    async fn unanswered(&self, folder: &Path) -> NotAnswering {
        loop {
            tokio::time::sleep(self.every).await;
            if let Err(silent) = self.asked(folder).await {
                return silent;
            }
        }
    }
}

/// What `work`, which touches `folder`, comes to within `at_most`; or that
/// `folder` isn't answering, `work` then left to end when it can: it may yet
/// do what it was to. While one is stuck so, others of `folder` aren't
/// begun, but for one now and then: a share that's back may have forgotten
/// the first. Whoever asked says so: nothing is logged here.
pub async fn within<T: Send + 'static>(
    folder: &Path,
    at_most: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, NotAnswering> {
    #[cfg(feature = "plugin")]
    {
        native::within(folder, at_most, work).await
    }
    #[cfg(not(feature = "plugin"))]
    {
        let _ = (folder, at_most);
        Ok(work())
    }
}

/// Whether `folder` answers within `at_most`.
pub async fn answers(folder: &Path, at_most: Duration) -> Result<(), NotAnswering> {
    let at = folder.to_path_buf();
    within(folder, at_most, move || list(&at)).await
}

/// A plugin's check of `folder`, as `look` finds it: failed when that
/// doesn't answer in a while.
pub async fn checked(folder: &Path, look: impl FnOnce() -> CheckOutcome + Send + 'static) -> CheckOutcome {
    const CHECKED_IN: Duration = Duration::from_secs(10);
    within(folder, CHECKED_IN, look).await.unwrap_or_else(|silent| CheckOutcome::failed(silent.to_string()))
}

/// What `task`, which touches folders as it goes, comes to, on a thread of
/// its own: a folder that hangs holds up nothing but it. Still this
/// plugin's ([`host`](crate::runtime::host)), but no user's call.
pub async fn apart<T: Send + 'static>(task: impl Future<Output = T> + Send + 'static) -> T {
    #[cfg(feature = "plugin")]
    {
        native::apart(task).await
    }
    #[cfg(not(feature = "plugin"))]
    {
        task.await
    }
}

#[cfg(feature = "plugin")]
mod native {
    use std::collections::BTreeMap;
    use std::sync::{Mutex, PoisonError};
    use std::time::Instant;

    use super::{Duration, NotAnswering, Path, PathBuf};

    /// How long after the last touch of a folder that isn't answering one
    /// more is let through.
    const AGAIN: Duration = Duration::from_secs(60);
    /// How many may be stuck on one folder.
    const STUCK: usize = 8;

    /// The touches under way, by the order they were begun in.
    static TOUCHES: Mutex<BTreeMap<u64, Touch>> = Mutex::new(BTreeMap::new());

    struct Touch {
        folder: PathBuf,
        begun: Instant,
        due: Instant,
    }

    /// A touch under way, over when dropped: its thread's.
    struct Under(u64);

    impl Drop for Under {
        fn drop(&mut self) {
            TOUCHES.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.0);
        }
    }

    /// `folder` touched from now, for `at_most`; unless one before is past
    /// its time.
    fn begin(folder: &Path, at_most: Duration) -> Result<Under, NotAnswering> {
        let mut touches = TOUCHES.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        let late: Vec<&Touch> = touches.values().filter(|t| t.folder == folder && t.due <= now).collect();
        if let (Some(first), Some(last)) = (late.first(), late.last())
            && (late.len() >= STUCK || now.duration_since(last.begun) < AGAIN)
        {
            return Err(NotAnswering { folder: folder.to_path_buf(), waited: now.duration_since(first.begun) });
        }
        let id = touches.last_key_value().map_or(0, |(id, _)| id + 1);
        touches.insert(id, Touch { folder: folder.to_path_buf(), begun: now, due: now + at_most });
        Ok(Under(id))
    }

    /// `work`'s own thread, not one of the runtime's: those are waited for
    /// as it ends. What it came to, sent as it did.
    fn begun<T: Send + 'static>(
        work: impl FnOnce() -> T + Send + 'static,
    ) -> std::io::Result<tokio::sync::oneshot::Receiver<std::thread::Result<T>>> {
        let (done, answer) = tokio::sync::oneshot::channel();
        std::thread::Builder::new().name("folder".into()).spawn(move || {
            let _ = done.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)));
        })?;
        Ok(answer)
    }

    pub(super) async fn apart<T: Send + 'static>(task: impl Future<Output = T> + Send + 'static) -> T {
        let runtime = tokio::runtime::Handle::current();
        let host = crate::runtime::host();
        let work = move || match host {
            Some(host) => runtime.block_on(crate::runtime::within(host, task)),
            None => runtime.block_on(task),
        };
        let answer = begun(work).expect("a thread can be begun");
        match answer.await.expect("a thread sends what it came to") {
            Ok(came) => came,
            Err(panicked) => std::panic::resume_unwind(panicked),
        }
    }

    pub(super) async fn within<T: Send + 'static>(
        folder: &Path,
        at_most: Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, NotAnswering> {
        let under = begin(folder, at_most)?;
        let silent = || NotAnswering { folder: folder.to_path_buf(), waited: at_most };
        let begun = begun(move || {
            let _under = under;
            work()
        });
        let answer = match begun {
            Ok(answer) => answer,
            Err(e) => {
                tracing::error!(folder = %folder.display(), error = %e, "no thread to touch a folder on");
                return Err(silent());
            }
        };
        match tokio::time::timeout(at_most, answer).await {
            Ok(Ok(Ok(came))) => Ok(came),
            Ok(Ok(Err(panicked))) => std::panic::resume_unwind(panicked),
            Ok(Err(_)) | Err(_) => Err(silent()),
        }
    }
}

#[cfg(all(test, feature = "plugin"))]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    use super::*;

    const SOON: Duration = Duration::from_millis(50);
    /// For what does answer, on a machine however busy.
    const PLENTY: Duration = Duration::from_secs(60);

    /// Longer than any test waits: what waits it out is seen to.
    fn hang() {
        std::thread::sleep(PLENTY * 3);
    }

    /// On the runtime's one thread, which goes on.
    #[test]
    fn a_touch_that_hangs_is_given_up_and_the_next_are_told_at_once() {
        static BEGUN: AtomicUsize = AtomicUsize::new(0);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let share = Path::new("/a hung share");
            let since = Instant::now();
            let (hung, meanwhile) = futures::join!(within(share, SOON, hang), async {
                tokio::time::sleep(Duration::from_millis(5)).await;
                since.elapsed()
            });
            assert!(meanwhile < PLENTY, "something else was answered meanwhile: {meanwhile:?}");
            assert!(hung.unwrap_err().to_string().starts_with("/a hung share isn't answering"));

            let since = Instant::now();
            for _ in 0..100 {
                let next = within(share, Duration::from_secs(9), || BEGUN.fetch_add(1, Ordering::SeqCst)).await;
                assert!(next.is_err());
            }
            assert_eq!(BEGUN.load(Ordering::SeqCst), 0, "no thread is begun to get stuck too");
            assert!(since.elapsed() < PLENTY, "at once: {:?}", since.elapsed());
            assert_eq!(within(Path::new("/another"), PLENTY, || 7).await, Ok(7), "of that folder alone");
        });
        let since = Instant::now();
        drop(rt);
        assert!(since.elapsed() < PLENTY, "a plugin told to stop isn't held up by it");
    }

    #[tokio::test]
    async fn a_folder_that_answers_again_is_touched_again() {
        let share = Path::new("/a slow share");
        let slow = || std::thread::sleep(Duration::from_millis(300));
        assert!(within(share, SOON, slow).await.is_err());
        assert!(within(share, SOON, || ()).await.is_err());
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(within(share, PLENTY, || 7).await, Ok(7));
    }

    #[tokio::test]
    async fn long_work_ends_when_its_folder_stops_answering_and_isnt_begun_while_it_doesnt() {
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        let ask = |_: &Path| {
            if ASKED.fetch_add(1, Ordering::SeqCst) > 1 {
                hang();
            }
        };
        let patience = Patience { every: Duration::from_millis(5), at_most: Duration::from_millis(500), ask };
        let (share, since) = (Path::new("/a share that goes"), Instant::now());
        // Let go at the end: the runtime's own thread is waited for.
        let (_held, until) = std::sync::mpsc::channel::<()>();
        let read = patience.with(share, crate::plugin::blocking(move || until.recv().is_ok())).await;
        assert!(read.is_err() && since.elapsed() < PLENTY, "not waited out: {:?}", since.elapsed());
        assert_eq!(ASKED.load(Ordering::SeqCst), 3, "it answered twice");
        let begun = patience.with(share, async { panic!("begun") }).await;
        assert!(begun.is_err());
    }

    #[tokio::test]
    async fn a_task_apart_that_hangs_holds_up_nothing_else() {
        let (go, told) = std::sync::mpsc::channel();
        let task = apart(async move {
            crate::runtime::sleep(Duration::from_millis(10)).await;
            told.recv_timeout(PLENTY)
        });
        let (came, ()) = futures::join!(task, async {
            tokio::time::sleep(SOON).await;
            go.send(7).unwrap();
        });
        assert_eq!(came, Ok(7), "something else went on meanwhile, and let it go");
    }

    #[tokio::test]
    async fn slow_work_on_a_folder_that_answers_is_waited_for() {
        let patience = Patience { every: Duration::from_millis(5), at_most: PLENTY, ask: list };
        let slow = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            7
        };
        assert_eq!(patience.with(Path::new("/nowhere"), slow).await, Ok(7), "an error is an answer");
    }
}
