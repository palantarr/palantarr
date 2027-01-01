//! What Movies asks the indexers for, and how it knows a film's release.

use palantarr_manager::GradedManager;
use palantarr_sdk::{IndexerSearchRequest, Release};
use palantarr_titles::film;

use crate::{MovieRecord, Movies, record::matches_movie_record};

impl GradedManager for Movies {
    const WANTED: &'static str = "wanted/cutoff-unmet movie(s)";

    fn names(movie: &MovieRecord, name: &str) -> bool {
        matches_movie_record(movie, &film::parse(name))
    }

    /// Its title and year, and the ids it's known by.
    fn search_request(movie: &MovieRecord) -> IndexerSearchRequest {
        let query = with_year(&movie.about.title, movie);
        IndexerSearchRequest { query, external_ids: movie.about.external_ids.clone(), ..Default::default() }
    }

    /// That name and its year: a film's releases go by its original title
    /// or its title abroad too. Not its ids, which its title was asked with.
    fn search_request_as(movie: &MovieRecord, name: &str) -> Option<IndexerSearchRequest> {
        Some(IndexerSearchRequest { query: with_year(name, movie), ..Default::default() })
    }

    fn picked_quality(release: &Release) -> Option<String> {
        Some(film::parse(&release.title).quality.label())
    }
}

/// `name`, then `movie`'s year where it's known.
fn with_year(name: &str, movie: &MovieRecord) -> String {
    match movie.about.year {
        Some(y) => format!("{name} {y}"),
        None => name.to_owned(),
    }
}
