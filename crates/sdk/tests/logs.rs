//! `testing::Logs` captures what its thread logs, whatever other threads,
//! uncaptured, log at the same place at the same time.

#![allow(clippy::unwrap_used)]

use palantarr_sdk::testing::Logs;

/// One callsite, logged from every thread.
fn said(n: usize) {
    palantarr_sdk::log::warn!(n = n; "the same place");
}

#[test]
fn a_capture_sees_its_own_lines_while_other_threads_log_the_same_place_uncaptured() {
    for round in 0..200 {
        let others: Vec<_> = (0..4).map(|_| std::thread::spawn(move || said(round))).collect();
        let logs = Logs::capture();
        said(round);
        let text = logs.text();
        assert!(text.contains(&format!("n={round}")), "round {round}: captured {text:?}");
        drop(logs);
        for t in others {
            t.join().unwrap();
        }
    }
}

/// A database's own thread may let go of a query's span last. Closed there,
/// under a subscriber that never saw the span it's in, that thread panicked,
/// and the next to read waited on what it held, for good.
#[test]
fn a_captured_span_let_go_of_last_by_another_thread_harms_neither() {
    let logs = Logs::capture();
    let request = tracing::info_span!("request");
    let query = tracing::info_span!(parent: &request, "query");
    let database = std::thread::spawn(move || drop(query));
    assert!(database.join().is_ok(), "the other thread goes on");
    request.in_scope(|| palantarr_sdk::log::warn!("said after"));
    assert!(logs.text().contains("said after"));
}
