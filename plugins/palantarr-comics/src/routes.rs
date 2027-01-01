//! Comics' plugin surface: what every manager serves
//! ([`palantarr_manager::serves!`]), with its manifest.

use async_trait::async_trait;
use palantarr_sdk::{Manifest, runtime::Plugin};

use crate::Comics;

#[async_trait]
impl Plugin for Comics {
    fn manifest(&self) -> Manifest {
        Self::manifest_for()
    }

    palantarr_manager::serves!("comics.js");

    palantarr_sdk::guides!();
}
