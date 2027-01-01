//! Shared media file operations for palantarr manager, downloader, and
//! sidecar plugins.
//!
//! `palantarr-server` never depends on this crate: media files live on shared
//! volumes mounted by plugins, while the core stays media- and storage-agnostic.
//!
//! Capabilities provided:
//! - [`same_filesystem`] / [`check_same_filesystem`]: detect whether two paths
//!   live on the same mount/device so hardlinks and atomic renames work.
//! - [`hardlink_or_copy`], [`atomic_move`], and [`atomic_write`]: crash-safe
//!   imports that stage in the destination directory and rename into place so
//!   partial files never appear at the final path; the first two never
//!   replace a file.
//! - [`import_into`]: a file brought into a library, what's at its place in
//!   the recycle folder before it's replaced; [`import_folder`]: a folder,
//!   whole.
//! - [`recycle_file`] and [`safe_join`]: path-traversal-guarded moves into a
//!   recycle directory preserving relative layout.
//! - [`render_template`] and [`sanitize_segment`]: cross-platform path and
//!   filename rendering stripping illegal characters, Windows reserved names,
//!   and `..` traversal.
//! - [`folder`], [`look`] and [`steps`]: a folder of the user's kept in step
//!   with what's stored elsewhere, nothing in it lost.

pub mod error;
pub mod folder;
pub mod fs;
pub mod import;
pub mod look;
pub mod recycle;
pub mod steps;
pub mod template;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod transfer;

pub use error::{FileOpsError, Result};
pub use fs::{
    Listed, SameFilesystemReport, as_listed, check_same_filesystem, files_under, listed_under, same_entry,
    same_filesystem,
};
pub use import::{Imported, import_folder, import_into};
pub use recycle::{recycle_file, recycle_folder, recycle_replaced, safe_join};
pub use template::{TemplateContext, check_template, render_template, sanitize_segment};
pub use transfer::{
    ImportMethod, atomic_move, atomic_write, finish_staged, hardlink_or_copy, probe_writable, staging_for,
};
