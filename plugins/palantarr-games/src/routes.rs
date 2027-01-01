//! Games' plugin surface: what every manager serves
//! ([`palantarr_manager::serves!`]), with its manifest (its platforms the
//! configured ones).

use async_trait::async_trait;
use palantarr_sdk::{Manifest, runtime::Plugin};

use crate::{Games, GamesConfig};

#[async_trait]
impl Plugin for Games {
    fn manifest(&self) -> Manifest {
        Self::manifest_for(&GamesConfig::now())
    }

    palantarr_manager::serves!("games.js");

    palantarr_sdk::guides!();
}
