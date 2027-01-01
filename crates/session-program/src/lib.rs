//! For a plugin whose sessions show a program it runs
//! (`docs/developing/plugins/sessions.md`).
//!
//! The program is the plugin's own small one, in C, around the outside tool:
//! it says pictures, sound and words on its stdout ([`wire`]) and is told
//! commands on its stdin. Its half of that, with the encoders, is in `c/`,
//! which a plugin's Dockerfile builds beside its own.
//!
//! - [`stage`]: what it says, passed on to the user's stream, and back.
//! - [`process`]: the program as a process, with a folder of its own.
//! - [`kept`]: the sessions a plugin keeps, as the server asks after them.
//! - [`library`]: the file a title is, on a volume here.

pub mod kept;
pub mod library;
pub mod process;
pub mod stage;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod wire;

pub use stage::{Command, Stage, converse};
pub use wire::{End, Said};
