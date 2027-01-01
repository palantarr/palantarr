//! The player program (`player/`) as a process, one a session.

use std::ffi::OsStr;

use palantarr_sdk::CheckOutcome;
use palantarr_session_program::process::{self, Folder};
use tokio::process::{Child, Command};

/// Where the image has it, VLC's module of its own, and its Java.
const PLAYER: &str = "/usr/local/lib/disc-player/disc-player";
const MODULES: &str = "/usr/local/lib/disc-player/modules";
const JAVA: &str = "/usr/local/lib/disc-player/java";
/// The cover it writes (`player/still.h`).
pub const STILL: &str = "still.jpg";

pub fn folder() -> std::io::Result<Folder> {
    Folder::new("disc")
}

/// Runs it on `what` (a disc, or `check`), from a place in it
/// ([`crate::place::from`]) or its start, in `folder`.
pub fn run(what: &OsStr, place: Option<&[String; 4]>, folder: &Folder) -> std::io::Result<Child> {
    process::start(program().arg(what).arg(folder.path()).args(place.into_iter().flatten()), folder)
}

fn program() -> Command {
    let mut program = process::bare(PLAYER);
    program.env("JAVA_HOME", JAVA).env("VLC_PLUGIN_PATH", MODULES);
    program
}

/// Writes a cover of `what`, a disc or a video file, as [`STILL`] in `folder`.
pub fn still(what: &OsStr, folder: &Folder) -> std::io::Result<Child> {
    process::start(program().arg("still").arg(what).arg(folder.path()), folder)
}

/// Whether it could play a disc here.
pub async fn check() -> CheckOutcome {
    let checked = process::check(PLAYER, "disc", |folder| run(OsStr::new("check"), None, folder)).await;
    CheckOutcome::of(checked, |()| "The player runs, closed off from the network and other files")
}
