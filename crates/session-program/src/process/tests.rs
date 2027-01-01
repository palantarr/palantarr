// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::testing::{saying, silent, words};

/// A program that's there, here or on another system.
fn there() -> String {
    std::env::current_exe().unwrap().to_string_lossy().into_owned()
}

#[tokio::test]
async fn a_programs_check_is_what_it_says_of_itself() {
    let says = async |bytes: Vec<u8>| check(&there(), "session-check", |folder| saying(&bytes, folder)).await;
    assert_eq!(says(words("ended Ready")).await, Ok(()));
    assert_eq!(says(words("failed No room")).await, Err("No room".into()));
    let unknown = [words("some news"), words("ended")].concat();
    assert_eq!(says(unknown).await, Ok(()), "words not known are left out");
    assert!(says(words("picture jpeg 720 576")).await.unwrap_err().contains("something else"));
    assert!(says(vec![]).await.unwrap_err().contains("stopped before it was done"));
    assert!(says(words("ended")[..9].to_vec()).await.unwrap_err().contains("stopped before it was done"));
}

#[tokio::test]
async fn a_program_that_isnt_here_or_doesnt_start_fails_its_check() {
    let missing = check("/no/such/player", "session-check", |_| panic!("not run")).await;
    assert!(missing.unwrap_err().contains("container image only"));
    let refused = check(&there(), "session-check", |folder| start(&mut bare("/no/such/player"), folder)).await;
    assert!(refused.unwrap_err().starts_with("The player didn't start: "));
}

#[tokio::test(start_paused = true)]
async fn a_program_that_says_nothing_is_not_waited_for_for_ever() {
    // By hand: the clock stands still while a pipe is read on Windows.
    let passing = async {
        loop {
            tokio::time::advance(Duration::from_secs(1)).await;
        }
    };
    let there = there();
    let slow = tokio::select! {
        said = check(&there, "session-check", silent) => said,
        () = passing => unreachable!("time goes on"),
    };
    assert!(slow.unwrap_err().contains("took too long"));
}

/// The plugin's keys are in its environment.
#[tokio::test]
async fn a_program_is_given_nothing_of_the_plugins_and_a_folder_that_goes_with_it() {
    assert!(std::env::var("CARGO_MANIFEST_DIR").is_ok(), "something of this process's to look for");
    let folder = Folder::new("session-env").unwrap();
    let at = folder.path().to_owned();
    assert!(at.is_dir());
    let mut program = if cfg!(windows) { bare("cmd") } else { bare("env") };
    let program = program.args(if cfg!(windows) { &["/c", "set"][..] } else { &[] }).env("ITS_OWN", "given");
    let said = start(program, &folder).unwrap().wait_with_output().await.unwrap();
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    assert!(said.contains("ITS_OWN=given"), "{said}");
    assert!(!said.contains("CARGO"), "{said}");
    drop(folder);
    assert!(!at.exists());
}
