//! A process told to stop, by Ctrl-C or as a container's is, ends when it's
//! told and not before. Told by a signal, so where there are any.

#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::{
    io::{BufRead as _, BufReader},
    process::{Command, Stdio},
};

/// This test binary again, running [`told_to_stop`] till it's sent `signal`:
/// what it said before, and after.
fn stopped_by(signal: &str) -> (String, String) {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "--nocapture", "told_to_stop"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let lines = BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap);
    let mut said = lines.filter_map(|l| l.split_once("it says: ").map(|(_, said)| said.to_owned()));
    let before = said.next().unwrap();
    assert!(child.try_wait().unwrap().is_none(), "not over by itself");
    assert!(Command::new("kill").args(["-s", signal, &child.id().to_string()]).status().unwrap().success());
    let after = said.next().unwrap_or_default();
    assert!(child.wait().unwrap().success(), "it ended of its own, not killed by {signal}");
    (before, after)
}

#[test]
fn ctrl_c_and_a_containers_stop_are_waited_for_and_end_it() {
    for signal in ["INT", "TERM"] {
        assert_eq!(stopped_by(signal), ("listening".into(), "stopping".into()), "{signal}");
    }
}

#[tokio::test]
#[ignore = "run by ctrl_c_and_a_containers_stop_are_waited_for_and_end_it"]
async fn told_to_stop() {
    let mut stop = std::pin::pin!(palantarr_sdk::runtime::shutdown());
    assert!(futures::poll!(&mut stop).is_pending(), "nothing told it to");
    println!("it says: listening");
    stop.await;
    println!("it says: stopping");
}
