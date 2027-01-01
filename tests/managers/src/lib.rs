//! The native managers, downloaders and their helpers through a real server,
//! in one process: what their group takes with it to a repository of its own
//! (`tools/lift-groups.json`).
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

pub mod handled;
pub mod long_run;
