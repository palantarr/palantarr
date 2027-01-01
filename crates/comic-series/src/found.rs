//! What a manager's searches found lately. A manager says what a series it
//! has is, but not what one it could add is: asked about one (`lookup`,
//! which a request is checked by), its plugin says what the search showed.

use std::time::Duration;

use palantarr_sdk::{Item, SearchResult, TtlCache};

/// How long after a search what it found can still be asked for.
const KEPT_FOR: Duration = Duration::from_secs(60 * 60);
/// How many: those of the last searches, a page or so each.
const KEPT: usize = 1_000;

/// The series searches found, by id. Clones share them.
#[derive(Clone, Debug)]
pub struct Found(TtlCache<String, Item>);

impl Default for Found {
    fn default() -> Self {
        Found(TtlCache::new(KEPT_FOR, KEPT))
    }
}

impl Found {
    /// `results`, each kept to be asked about.
    pub fn keep(&self, results: Vec<SearchResult>) -> Vec<SearchResult> {
        for r in &results {
            self.0.insert(r.item.id.clone(), r.item.clone());
        }
        results
    }

    /// What a search found lately as `media_type`'s `id`.
    pub fn get(&self, media_type: &str, id: &str) -> Option<Item> {
        self.0.get(&id.to_owned()).filter(|i| i.media_type == media_type)
    }
}

/// A ComicVine volume's id, however it's written (`4050-18166`).
pub fn volume_id(id: &str) -> &str {
    id.trim().trim_start_matches("4050-")
}
