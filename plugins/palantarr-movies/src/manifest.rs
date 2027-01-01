//! What Movies declares: its media type and fields, its dataset, reports,
//! jobs, and why it needs what it does; the rest is every manager's
//! ([`palantarr_manager::manifest`]).

use palantarr_manager::{Declared, Needs, bar_report, status_field};
use palantarr_sdk::{Field, FieldKind, FieldOption, Manifest};

use crate::{ID, Movies};

const MOVIE_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='2' y='2' width='20' height='20' rx='2.2'/%3E%3Cpath d='M7 2v20M17 2v20M2 12h20M2 7h5M2 17h5M17 17h5M17 7h5'/%3E%3C/svg%3E";

impl Movies {
    pub fn manifest_for() -> Manifest {
        let report = |id, name, description, group_by| bar_report(ID, "movies", (id, name, description), group_by);
        palantarr_manager::manifest::<Self>(Declared {
            name: "Palantarr Movies",
            version: env!("CARGO_PKG_VERSION"),
            media: ("Movies", MOVIE_ICON, movie_fields()),
            browse_by: Field::genre(),
            indexed: &["status", "release_date"],
            summary: ("Movies library", 20),
            ui: "movies.js",
            dataset: (
                "Movies",
                "Owned, wanted, downloading, and cutoff-unmet movies with quality, year, and file size metadata.",
                dataset_fields(),
            ),
            reports: vec![
                report(
                    "movies-wanted-vs-owned",
                    "Movies: wanted vs owned",
                    "Movie counts broken down by library status.",
                    "status",
                ),
                report(
                    "movies-by-quality",
                    "Movies by quality",
                    "Owned and cutoff-unmet movies grouped by release quality.",
                    "quality",
                ),
                report(
                    "movies-by-year",
                    "Movies by release year",
                    "Movie library distribution by release year.",
                    "year",
                ),
            ],
            docs: (
                "Movies",
                "Movies keeps your film collection and fetches the ones you want.",
                "Configure movie library paths, quality profiles, automated grabs, and importing another manager's films.",
            ),
            needs: Needs {
                catalogue: (
                    true,
                    "Search movie metadata catalogues",
                    "Resolve full movie metadata, external IDs, and release dates",
                ),
                indexers: "Search configured indexers for wanted and cutoff-unmet movies",
                submit: "Send highest-scoring movie release to a download client",
                assist: Some(""),
                art: Some("Write a film's poster and fanart beside it when it's imported"),
            },
            extensions: palantarr_titles::VIDEO_EXTENSIONS,
            jobs: (
                (
                    "Scan movie library",
                    "Scan libraryRoot for video files, parse release tags/IDs, and import completed downloads.",
                ),
                "Take the indexers' latest releases and grab those wanted movies take.",
                (
                    "Search wanted movies",
                    "Search indexers for monitored wanted and cutoff-unmet movies and grab the highest-scoring release.",
                ),
            ),
        })
    }
}

/// A film's fields.
fn movie_fields() -> Vec<Field> {
    let resolution_options = vec![
        FieldOption::new("2160p").label("2160p (4K)"),
        FieldOption::new("1080p").label("1080p"),
        FieldOption::new("720p").label("720p"),
        FieldOption::new("480p").label("480p"),
    ];

    let fields = vec![
        status_field(),
        Field::new("quality", "Quality", FieldKind::Text),
        Field::new("resolution", "Resolution", FieldKind::Text).with_options(resolution_options),
        Field::year(),
        Field::genre(),
    ];
    // The catalogue's tags, kept when it's looked up.
    let tags = vec![Field::director(), Field::cast(), Field::author(), Field::studio(), Field::collection()];
    let files = vec![
        Field::tag(),
        Field::size().unfiltered(),
        Field::subtitle(),
        Field::new("file_path", "File path", FieldKind::Text).unfiltered().unsorted().ungrouped(),
    ];
    [fields, tags, kept_fields().to_vec(), files].concat()
}

/// The `movies` dataset's fields.
fn dataset_fields() -> Vec<Field> {
    let fields = vec![
        Field::new("id", "ID", FieldKind::Text).unfiltered().unsorted().ungrouped(),
        Field::new("title", "Title", FieldKind::Text).unfiltered().ungrouped(),
        Field::status(),
        Field::new("quality", "Quality", FieldKind::Text),
        Field::new("resolution", "Resolution", FieldKind::Text),
        Field::year(),
    ];
    let size = Field::size().unfiltered();
    [fields, kept_fields().to_vec(), vec![size]].concat()
}

/// What a film's record says of how it's kept, as its fields (and its
/// dataset's): its rating, edition, whether it's monitored and its
/// quality profile.
fn kept_fields() -> [Field; 4] {
    [
        Field::rating(),
        Field::new("edition", "Edition", FieldKind::Text).unsorted().ungrouped(),
        Field::monitored(),
        Field::new("quality_profile", "Quality profile", FieldKind::Text),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid_with_rich_movie_fields_and_reports() {
        let m = Movies::manifest_for();
        assert!(m.problems().is_empty(), "manifest problems: {:?}", m.problems());
        assert_eq!(m.name, "Palantarr Movies");
        let movie = m.media_types.iter().find(|t| t.id == "movie").expect("movie media type");
        for expected in
            ["status", "quality", "resolution", "year", "genre", "rating", "edition", "monitored", "size_bytes"]
        {
            assert!(movie.fields.iter().any(|f| f.id == expected), "missing field {expected}");
        }
        assert!(m.reports.len() >= 3);
        assert!(m.offers.iter().any(|o| o.capability == "media.remove"));
        assert!(m.offers.iter().any(|o| o.capability == "queue"));
        assert!(m.offers.iter().any(|o| o.capability == "history"));
        assert!(m.offers.iter().any(|o| o.capability == "problem.report"));
        assert!(m.needs.iter().any(|n| n.capability == "queue"), "its downloads");
        assert!(m.offers.iter().any(|o| o.capability == "library.import"), "one import, whatever the medium");
        let identify = m.offers.iter().find(|o| o.capability == "identify").unwrap();
        assert!(identify.tags.iter().any(|t| t == "mkv"), "asked of a film's file kinds: {identify:?}");
        assert!(m.subscriptions.iter().any(|s| s == "download.completed"));
        assert!(m.needs.iter().any(|n| n.capability == "artwork"), "its art, fetched on import");
        assert!(m.needs.iter().any(|n| n.capability == "artwork"), "its art, fetched on import");
    }
}
