#![cfg(feature = "testing")]

use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use palantarr_sdk::testing::{eventually, eventually_within};

#[tokio::test]
async fn it_asks_until_the_answer_will_do() {
    let asked = AtomicU32::new(0);
    let answer = eventually(|| async { asked.fetch_add(1, Ordering::SeqCst) + 1 }, |n| *n == 3).await;
    assert_eq!(answer, 3);
    assert_eq!(asked.load(Ordering::SeqCst), 3, "no more asks once it will do");
}

#[tokio::test]
async fn it_gives_up_with_the_last_answer() {
    // short: it's never what's asked for
    let answer =
        eventually_within(Duration::from_millis(50), Duration::from_millis(5), || async { "never" }, |_| false);
    assert_eq!(answer.await, "never", "the caller's assertion says what it was");
}

#[tokio::test]
async fn it_waits_as_long_and_as_often_as_asked() {
    use std::time::Instant;
    let asked = AtomicU32::new(0);
    let started = Instant::now();
    // short: it's never what's asked for
    let answer = eventually_within(
        Duration::from_millis(300),
        Duration::from_millis(100),
        || async { asked.fetch_add(1, Ordering::SeqCst) },
        |_| false,
    )
    .await;
    assert!(started.elapsed() < Duration::from_secs(60), "gave up when asked");
    assert!((1..=5).contains(&asked.load(Ordering::SeqCst)), "about every 100 ms for 300 ms");
    assert_eq!(answer + 1, asked.load(Ordering::SeqCst), "the last answer");
}

#[tokio::test]
#[should_panic(expected = "never: a word")]
async fn what_never_comes_is_named() {
    tokio::time::pause();
    palantarr_sdk::testing::comes("never: a word", std::future::pending::<()>()).await;
}

#[tokio::test]
async fn a_folder_hangs_until_its_back() {
    use palantarr_sdk::{
        answering::answers,
        testing::{COMES_IN, Hung, TempDir},
    };
    let dir = TempDir::new("hung");
    let hung = Hung::at(dir.path()).await;
    assert!(answers(dir.path(), COMES_IN).await.is_err());
    hung.back().await;
    assert!(answers(dir.path(), COMES_IN).await.is_ok());
}
