//! Movies' plugin surface: what every manager serves
//! ([`palantarr_manager::serves!`]), with its manifest.

use async_trait::async_trait;
use palantarr_sdk::{Manifest, runtime::Plugin};

use crate::Movies;

#[async_trait]
impl Plugin for Movies {
    fn manifest(&self) -> Manifest {
        Self::manifest_for()
    }

    palantarr_manager::serves!("movies.js");

    palantarr_sdk::guides!();
}
