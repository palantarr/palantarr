#![cfg(feature = "testing")]

//! A test's own folder.

use palantarr_sdk::testing::TempDir;

#[test]
fn each_test_folder_is_new_and_empty_and_gone_when_dropped() {
    let (a, b) = (TempDir::new("x"), TempDir::new("x"));
    assert_ne!(a.path(), b.path());
    assert!(a.path().is_dir() && std::fs::read_dir(a.path()).unwrap().next().is_none());
    std::fs::write(a.path().join("f"), "1").unwrap();
    let kept = a.path().to_owned();
    drop(a);
    assert!(!kept.exists());
}
