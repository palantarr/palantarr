//! What someone sees as under way ends: as done, or as failed with why,
//! whatever stops the work.
//!
//! Work in a task of its own (a fetch, a copy, an install) is shown as
//! under way until the task says how it ended. One stopped before that, by
//! a panic or by being dropped, would be shown so for good, and most refuse
//! to begin again while they are: [`UnderWay`] says it failed instead. Where
//! only the end is wanted, [`to_its_end`] gives it.
//!
//! A process that's stopped runs neither: what's to outlive it is kept as
//! [`CUT_OFF`] before it begins, and again as it ends.

/// Why work failed that panicked.
pub const FAULT: &str = "it stopped on a fault of its own: the log says which";
/// Why work failed that was stopped midway, its process with it perhaps.
pub const CUT_OFF: &str = "it was cut off before it finished";

/// Work under way: `stopped` is told why it failed, unless it's
/// [`over`](UnderWay::over). Make it before the task, and move it in.
#[must_use = "dropped at once, it says the work failed"]
pub struct UnderWay<F: FnOnce(String)>(Option<F>);

impl<F: FnOnce(String)> UnderWay<F> {
    pub fn new(stopped: F) -> Self {
        UnderWay(Some(stopped))
    }

    /// It ended, and that's been said.
    pub fn over(mut self) {
        self.0 = None;
    }

    /// It failed, for `why`.
    pub fn failed(mut self, why: String) {
        if let Some(stopped) = self.0.take() {
            stopped(why);
        }
    }
}

impl<F: FnOnce(String)> Drop for UnderWay<F> {
    fn drop(&mut self) {
        let Some(stopped) = self.0.take() else { return };
        let why = if std::thread::panicking() { FAULT } else { CUT_OFF };
        // A second panic while one unwinds would end the process.
        let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| stopped(why.to_owned())));
        if said.is_err() {
            crate::log::warn!("work that stopped couldn't be said to have failed");
        }
    }
}

/// What `work` gives; [`FAULT`], if it panics.
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
pub async fn to_its_end<T>(work: impl Future<Output = T>) -> Result<T, String> {
    let ran = futures::FutureExt::catch_unwind(std::panic::AssertUnwindSafe(work)).await;
    ran.map_err(|_| FAULT.to_owned())
}

#[cfg(test)]
mod tests {
    use std::{
        panic::{AssertUnwindSafe, catch_unwind},
        sync::Mutex,
    };

    use super::*;

    /// What was said of work that did `what` with its guard.
    fn said(what: impl FnOnce(UnderWay<&dyn Fn(String)>)) -> Vec<String> {
        let said = Mutex::new(vec![]);
        let note = |why| said.lock().unwrap().push(why);
        let _ = catch_unwind(AssertUnwindSafe(|| what(UnderWay::new(&note))));
        said.into_inner().unwrap()
    }

    #[test]
    fn work_ends_said_once_however_it_ends() {
        assert_eq!(said(|w| w.over()), Vec::<String>::new());
        assert_eq!(said(|w| w.failed("no room".into())), ["no room"]);
        assert_eq!(said(|w| drop(w)), [CUT_OFF]);
        assert_eq!(
            said(|_w| panic!("a fault")),
            [FAULT],
            "a guard named for its scope is dropped as the panic unwinds"
        );
    }

    #[test]
    fn one_that_cant_be_said_ends_no_process() {
        let ran = catch_unwind(|| {
            let _w = UnderWay::new(|_| panic!("nor can this be said"));
            panic!("a fault");
        });
        assert!(ran.is_err());
    }

    #[cfg(feature = "plugin")]
    #[tokio::test]
    async fn work_that_panics_answers_why() {
        assert_eq!(to_its_end(async { 7 }).await, Ok(7));
        assert_eq!(to_its_end(async { panic!("a fault") }).await, Err::<(), _>(FAULT.to_owned()));
    }
}
