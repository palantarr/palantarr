//! What Comics declares: its media type and fields, its dataset, reports,
//! jobs, and why it needs what it does; the rest is every manager's
//! ([`palantarr_manager::manifest`]).

use palantarr_manager::{Declared, Needs, bar_report, status_field};
use palantarr_sdk::{Field, FieldKind, Manifest};

use crate::{Comics, ID};

const COMIC_ICON: &str = "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'><rect x='3' y='3' width='18' height='18' rx='2'/><path d='M3 12h18M12 3v9'/><path d='M7 16h3M14 16h3'/></svg>";

impl Comics {
    pub fn manifest_for() -> Manifest {
        palantarr_manager::manifest::<Self>(Declared {
            name: "Palantarr Comics",
            version: env!("CARGO_PKG_VERSION"),
            media: ("Comics", COMIC_ICON, comic_fields()),
            browse_by: Field::publisher(),
            indexed: &["status", "release_date", "sha1"],
            summary: ("Comics library", 40),
            ui: "comics.js",
            dataset: (
                "Comics",
                "Owned, wanted and downloading comics with their series, issue and publisher.",
                dataset_fields(),
            ),
            reports: vec![bar_report(
                ID,
                "comics",
                ("comics-by-publisher", "Comics by publisher", "Comic counts grouped by publisher."),
                "publisher",
            )],
            docs: (
                "Comics",
                "Comics keeps your comic books and fetches the ones you want.",
                "Configure comic library paths, how comics are identified, and automated imports.",
            ),
            needs: Needs {
                catalogue: (
                    false,
                    "Hold identified comics to a comic catalogue, where one is installed",
                    "Resolve a requested comic's metadata, where a catalogue is installed",
                ),
                indexers: "Search configured indexers for wanted and cutoff-unmet comics",
                submit: "Hand off matched comic releases to a download client",
                assist: Some(""),
                art: None,
            },
            extensions: palantarr_titles::comic::COMIC_EXTENSIONS,
            jobs: (
                (
                    "Scan comic library",
                    "Scan libraryRoot for comic files, identify the new ones, and import completed downloads.",
                ),
                "Take the indexers' latest releases and grab those wanted comics take.",
                (
                    "Search wanted comics",
                    "Search indexers for monitored wanted and cutoff-unmet comics and grab the release preferred.",
                ),
            ),
        })
    }
}

/// A comic's fields.
fn comic_fields() -> Vec<Field> {
    vec![
        Field::collection(),
        Field::volume(),
        Field::new("number", "Issue", FieldKind::Text).unfiltered().ungrouped(),
        Field::year(),
        Field::publisher(),
        status_field(),
        Field::monitored(),
        Field::pages(),
        Field::size().unfiltered(),
        Field::new("file_path", "File path", FieldKind::Text).unfiltered().unsorted().ungrouped(),
    ]
}

/// The `comics` dataset's fields.
fn dataset_fields() -> Vec<Field> {
    vec![
        Field::new("id", "ID", FieldKind::Text).unfiltered().unsorted().ungrouped(),
        Field::new("title", "Title", FieldKind::Text).unfiltered().ungrouped(),
        Field::new("series", "Series", FieldKind::Text),
        Field::new("number", "Issue", FieldKind::Text).unfiltered().ungrouped(),
        Field::new("publisher", "Publisher", FieldKind::Text),
        Field::status(),
        Field::year().ungrouped(),
        Field::pages().unfiltered().ungrouped(),
        Field::size().unfiltered(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid_and_needs_no_catalogue() {
        let m = Comics::manifest_for();
        assert!(m.problems().is_empty(), "manifest problems: {:?}", m.problems());
        assert!(m.media_types.iter().any(|t| t.id == "comic"));
        for optional in ["catalogue.search", "catalogue.lookup", "identify.hints", "llm"] {
            let need = m.needs.iter().find(|n| n.capability == optional).expect(optional);
            assert!(!need.required, "{optional} is optional: keyless by default");
        }
        assert!(m.offers.iter().any(|o| o.capability == "identify"));
    }
}
