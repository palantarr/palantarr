//! What stands beside a manager in a long run for real, where something
//! does: a download client, and a server reading its library. An ordinary
//! run has neither, its downloads written where they'd arrive and its
//! client's word for them the run's own.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use async_trait::async_trait;
use palantarr_sdk::Release;
use palantarr_stack_tests::Server;
use serde_json::Value;

/// Where a run's downloads are offered from, in its folder.
pub const OFFERED: &str = "offered";

/// A real download client, through its plugin.
#[async_trait]
pub trait Client: Send + Sync {
    /// Its plugin's id.
    fn id(&self) -> &'static str;
    /// A run begins in the folder `run`: its plugin run by `server`,
    /// nothing left of another run, what it's handed arriving in `downloads`.
    async fn begin(&self, server: &Server, run: &Path, downloads: &Path);
    /// The remote path mappings of a manager whose runs are in `root`.
    fn mappings(&self, root: &Path) -> Value;
    /// A release of the file or folder at `path`, in the run's
    /// [`OFFERED`].
    async fn offer(&self, path: &Path) -> Release;
}

/// A real server reading the library.
#[async_trait]
pub trait Reader: Send + Sync {
    /// A run begins in the folder `run`: its plugin run by `server`, the
    /// library at `library` its own.
    async fn begin(&self, server: &Server, run: &Path, library: &Path);
    /// Holds what it has to `files`, all the library's: why it isn't, once
    /// it's had time to look again.
    async fn reads(&self, library: &Path, files: &[PathBuf]) -> Result<(), String>;
}

/// What stands beside a manager in its runs.
#[derive(Clone, Default)]
pub struct Beside {
    /// The folder its runs' are in, where what's beside it sees it; none,
    /// each is a temporary one.
    pub root: Option<PathBuf>,
    pub client: Option<Arc<dyn Client>>,
    pub reader: Option<Arc<dyn Reader>>,
}
