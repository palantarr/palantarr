//! What Comics asks the indexers for, and how it knows a comic's release.

use palantarr_manager::GradedManager;
use palantarr_sdk::IndexerSearchRequest;

use crate::record::names_comic;
use crate::{ComicRecord, Comics};

impl GradedManager for Comics {
    const WANTED: &'static str = "wanted/cutoff-unmet comic(s)";

    fn names(comic: &ComicRecord, name: &str) -> bool {
        names_comic(name)(comic)
    }

    /// Its series and number as release names write it (`Saga 013`).
    fn search_request(comic: &ComicRecord) -> IndexerSearchRequest {
        let number = comic.number.as_deref().map(|n| match n.parse::<u32>() {
            Ok(whole) => format!(" {whole:03}"),
            Err(_) => format!(" {n}"),
        });
        IndexerSearchRequest { query: format!("{}{}", comic.series, number.unwrap_or_default()), ..Default::default() }
    }
}
