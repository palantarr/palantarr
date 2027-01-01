//! The binary as its image runs it.

use std::process::Command;

#[test]
fn it_answers_its_images_healthcheck() {
    // Nothing listens on the port: unhealthy, not a usage error.
    let out = Command::new(env!("CARGO_BIN_EXE_palantarr-plugin-registry"))
        .arg("--healthcheck")
        .env("PORT", "9")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!said.contains("usage"), "{said}");
}
