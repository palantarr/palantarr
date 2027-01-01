//! What Games asks the indexers for, and how it knows a game's release.

use palantarr_manager::GradedManager;
use palantarr_sdk::IndexerSearchRequest;

use crate::names::names_game;
use crate::{GameRecord, Games};

impl GradedManager for Games {
    const WANTED: &'static str = "wanted/cutoff-unmet game(s)";

    fn names(game: &GameRecord, name: &str) -> bool {
        names_game(name, &game.about)
    }

    /// Its title.
    fn search_request(game: &GameRecord) -> IndexerSearchRequest {
        IndexerSearchRequest { query: game.about.title.clone(), ..Default::default() }
    }

    /// That name: a game's releases go by its catalogue's other names too,
    /// a ROM by its original or another region's title.
    fn search_request_as(_game: &GameRecord, name: &str) -> Option<IndexerSearchRequest> {
        Some(IndexerSearchRequest { query: name.to_owned(), ..Default::default() })
    }
}
