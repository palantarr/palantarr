//! What TV declares: its media type and fields, its dataset, reports,
//! jobs, and why it needs what it does; the rest is every manager's
//! ([`palantarr_manager::manifest`]).

use palantarr_manager::{Declared, Needs};
use palantarr_sdk::{Field, FieldKind, FieldOption, Manifest, PluginReport};
use palantarr_titles::episode::count_fields;
use serde_json::json;

use crate::Tv;

const TV_ICON: &str = "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'><rect x='2' y='7' width='20' height='14' rx='2'/><path d='m17 2-5 5-5-5'/></svg>";

impl Tv {
    pub fn manifest_for() -> Manifest {
        palantarr_manager::manifest::<Self>(Declared {
            name: "Palantarr TV",
            version: env!("CARGO_PKG_VERSION"),
            media: ("TV series", TV_ICON, series_fields()),
            browse_by: Field::genre(),
            indexed: &["monitored"],
            summary: ("TV library", 34),
            ui: "tv.js",
            dataset: (
                "TV series",
                "Tracked TV series with monitored status, episode counts, missing episodes, and disk usage.",
                dataset_fields(),
            ),
            reports: reports(),
            docs: (
                "TV",
                "TV keeps your series collection, tracks which episodes you have, and fetches the ones you're missing.",
                "Configure TV library paths, quality profiles, automated imports, and importing another manager's series.",
            ),
            needs: Needs {
                catalogue: (
                    true,
                    "Search TV metadata catalogues",
                    "Resolve full series metadata, external IDs, and season/episode trees",
                ),
                indexers: "Search configured indexers for missing episodes and season packs",
                submit: "Submit matched TV releases to a configured download client",
                assist: Some("; places episode files the parser can't, for a person to pick"),
                art: Some("Write a series' poster and fanart in its folder when it's imported"),
            },
            extensions: palantarr_titles::VIDEO_EXTENSIONS,
            jobs: (
                (
                    "Scan TV library",
                    "Scan TV series folders, parse episode filenames and folder IDs, and import completed downloads.",
                ),
                "Take the indexers' latest releases and grab those wanted episodes take.",
                (
                    "Search missing episodes",
                    "Query indexers for monitored missing aired episodes and submit best-scored season packs or episodes.",
                ),
            ),
        })
    }
}

/// A series' fields.
fn series_fields() -> Vec<Field> {
    let status_options = vec![
        FieldOption::new("continuing").label("Continuing"),
        FieldOption::new("ended").label("Ended"),
        FieldOption::new("upcoming").label("Upcoming"),
        FieldOption::new("wanted").label("Wanted"),
        FieldOption::new("downloading").label("Downloading"),
    ];
    let monitored_options =
        vec![FieldOption::new("monitored").label("Monitored"), FieldOption::new("unmonitored").label("Unmonitored")];

    let fields = vec![
        Field::status().with_options(status_options),
        Field::new("network", "Network", FieldKind::Text),
        Field::year(),
        Field::genre(),
        // The catalogue's tags, kept when it's looked up.
        Field::cast(),
        Field::author(),
        Field::studio(),
        Field::new("quality", "Quality profile", FieldKind::Enum),
        Field::monitored().with_options(monitored_options),
        Field::new("episode_progress", "Episode progress", FieldKind::Text).unfiltered().unsorted().ungrouped(),
    ];
    [fields, count_fields().to_vec(), vec![Field::rating()]].concat()
}

/// The `series` dataset's fields.
fn dataset_fields() -> Vec<Field> {
    let fields = vec![
        Field::new("id", "ID", FieldKind::Text),
        Field::new("title", "Title", FieldKind::Text),
        Field::status(),
        Field::new("network", "Network", FieldKind::Enum),
        Field::year(),
        Field::new("quality_profile", "Quality profile", FieldKind::Enum),
        Field::monitored(),
    ];
    let after = vec![
        Field::new("episode_progress", "Episode progress", FieldKind::Text),
        Field::size(),
        Field::rating(),
        Field::genre(),
        Field::tag(),
    ];
    [fields, count_fields().to_vec(), after].concat()
}

/// The reports TV offers on its `series` dataset.
fn reports() -> Vec<PluginReport> {
    vec![
        PluginReport {
            id: "tv-missing-episodes".into(),
            name: "Missing episodes by series".into(),
            description: Some("Monitored TV series with episodes not yet on disk.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "Missing episodes",
                    "source": "dataset:tv:series",
                    "metric": { "kind": "sum", "field": "missing_episodes" },
                    "group_by": "title",
                    "filters": [{ "field": "missing_episodes", "op": "gt", "value": "0" }]
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "tv-monitored-status".into(),
            name: "Series by monitored status".into(),
            description: Some("Breakdown of monitored vs unmonitored TV series.".into()),
            spec: json!({
                "render": "pie",
                "series": [{
                    "label": "Series",
                    "source": "dataset:tv:series",
                    "metric": { "kind": "count" },
                    "group_by": "monitored",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "tv-by-status".into(),
            name: "TV series by status".into(),
            description: Some("Continuing, ended, upcoming, and wanted series.".into()),
            spec: json!({
                "render": "pie",
                "series": [{
                    "label": "Series",
                    "source": "dataset:tv:series",
                    "metric": { "kind": "count" },
                    "group_by": "status",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid_and_declares_expected_contracts() {
        let m = Tv::manifest_for();
        assert!(m.problems().is_empty(), "manifest problems: {:?}", m.problems());
        assert_eq!(m.name, "Palantarr TV");
        let series = m.media_types.iter().find(|t| t.id == crate::MEDIA_TYPE).expect("series media type");
        assert!(series.fields.iter().any(|f| f.id == "status"));
        assert!(series.fields.iter().any(|f| f.id == "network"));
        assert!(series.fields.iter().any(|f| f.id == "quality"));
        assert!(series.fields.iter().any(|f| f.id == "monitored"));
        assert!(series.fields.iter().any(|f| f.id == "episode_progress"));
        assert!(m.offers.iter().any(|o| o.capability == "media.remove"));
        assert!(m.offers.iter().any(|o| o.capability == "queue"));
        assert!(m.needs.iter().any(|n| n.capability == "queue"), "its downloads");
        assert!(m.offers.iter().any(|o| o.capability == "history"));
        assert!(m.offers.iter().any(|o| o.capability == "problem.report"));
        assert!(m.offers.iter().any(|o| o.capability == "library.import"));
        assert!(m.subscriptions.contains(&"download.completed".to_owned()));
    }
}
