//! A native manager's manifest: what every one declares, with what its
//! media type says ([`manifest`]).

use palantarr_sdk::{
    Dataset, DispatchMode, Doc, Field, Fill, FillContent, Manifest, MediaType, NeededCapability, PluginCheck,
    PluginReport, Ui, service,
};

use crate::{
    Config, Fetched, Importable, Keeper, Keyed, Manager, assist_need, downloads_need, hints_need, quality_need,
    review_need,
};

/// What a manager's manifest says of its own ([`manifest`]).
pub struct Declared<'a> {
    /// Its name (e.g. "Palantarr Movies").
    pub name: &'a str,
    /// Its crate's version.
    pub version: &'a str,
    /// Its media type's name and icon, and its titles' fields (with every
    /// manager's `variant`).
    pub media: (&'a str, &'a str, Vec<Field>),
    /// The one of them its library is browsed by ([`MediaType::browse_by`]).
    pub browse_by: Field,
    /// The fields of its titles' records it looks them up by.
    pub indexed: &'a [&'a str],
    /// Its home widget's label and order (its `<folder>-summary` fill).
    pub summary: (&'a str, i32),
    /// Its UI module, whose `palantarr-<media type>-releases` element is
    /// the item page's release picker, and its monitoring, and whose
    /// `palantarr-<media type>-file-tags` what its files are.
    pub ui: &'a str,
    /// Its dataset (named as its titles' collection): its label,
    /// description and fields.
    pub dataset: (&'a str, &'a str, Vec<Field>),
    pub reports: Vec<PluginReport>,
    /// Its guides' name, and what each says it's for: those using it,
    /// those running it.
    pub docs: (&'a str, &'a str, &'a str),
    /// What it needs of other plugins, besides what every manager does.
    pub needs: Needs<'a>,
    /// Its files' extensions, which `identify` is asked about.
    pub extensions: &'a [&'a str],
    /// Its jobs: its scan's label and description, its RSS sync's
    /// description, its search's label and description.
    pub jobs: ((&'a str, &'a str), &'a str, (&'a str, &'a str)),
}

/// Why a manager needs a catalogue, the indexers, a download client, the
/// assistant and the artwork sources.
#[derive(Clone, Copy, Debug)]
pub struct Needs<'a> {
    /// Whether it can't do without a catalogue; why it searches one, and
    /// why it looks a title up.
    pub catalogue: (bool, &'a str, &'a str),
    /// Why it searches the indexers.
    pub indexers: &'a str,
    /// Why it hands releases to a download client.
    pub submit: &'a str,
    /// Whether it asks the assistant, and what else the
    /// assistant does for it ([`assist_need`]).
    pub assist: Option<&'a str>,
    /// Why it fetches a title's art from the artwork sources
    /// ([`crate::art::fetch`]); none, it doesn't.
    pub art: Option<&'a str>,
}

/// `M`'s manifest: what every manager declares (its settings, the storage
/// check, its offers and subscriptions, its needs), with what `declared`
/// says of its own.
pub fn manifest<M: Manager>(declared: Declared<'_>) -> Manifest {
    let media_type = <M::Title as Fetched>::MEDIA_TYPE;
    let Declared {
        name,
        version,
        media,
        browse_by,
        indexed,
        summary,
        ui,
        dataset,
        reports,
        docs,
        needs,
        extensions,
        jobs,
    } = declared;
    let action = |id: &str, label: &str, order| Fill {
        id: format!("{media_type}-{id}"),
        slot: "item.action".into(),
        label: label.into(),
        order,
        content: FillContent::Component {
            ui: Ui { module: ui.into(), element: format!("palantarr-{media_type}-{id}") },
        },
        needs: Some("manage_plugins".into()),
        ..Default::default()
    };
    let releases = action("releases", "Releases", 10);
    let copies = M::LISTS_COPIES.then(|| action("copies", "Copies", 15));
    let file_tags = action("file-tags", "File types", 20);
    let home = Fill {
        id: format!("{}-summary", M::FOLDER),
        slot: "home.widget".into(),
        label: summary.0.into(),
        order: summary.1,
        content: FillContent::Stat,
        ..Default::default()
    };
    let ((scan, scans), rss, (search, searches)) = jobs;
    Manifest {
        media_volume: true,
        uses: vec![palantarr_sdk::uses::Use::Manager],
        store_indexes: crate::store_indexes(<M::Title as Keyed>::COLLECTION, indexed),
        id: <M as Keeper>::ID.into(),
        name: name.into(),
        version: version.into(),
        media_types: vec![palantarr_titles::table::logged(MediaType {
            id: media_type.into(),
            name: media.0.into(),
            icon: Some(media.1.into()),
            fields: [media.2, vec![crate::broken::field(), palantarr_sdk::variant::field()]].concat(),
            browse_by: Some(browse_by.id),
            ..Default::default()
        })],
        settings: Config::<M>::settings(),
        fills: [home, releases, file_tags].into_iter().chain(copies).collect(),
        datasets: vec![Dataset {
            id: <M::Title as Keyed>::COLLECTION.into(),
            label: dataset.0.into(),
            description: Some(dataset.1.into()),
            fields: dataset.2,
            ..Default::default()
        }],
        reports,
        checks: vec![
            PluginCheck { id: "storage".into(), label: "Storage & hardlink readiness".into() },
            PluginCheck::settings(),
            crate::broken::declared(),
        ],
        docs: vec![Doc::operating(docs.0, docs.1), Doc::administering(docs.0, docs.2)],
        needs: needed::<M>(needs),
        offers: [
            M::offers(),
            vec![
                crate::blind::identify_offer(media_type, extensions),
                palantarr_sdk::OfferedCapability::new(service::ASSETS),
            ],
        ]
        .concat(),
        subscriptions: crate::subscriptions(),
        jobs: crate::jobs((scan, scans), rss, (M::SEARCH_JOB, search, searches)),
        ..Default::default()
    }
}

/// What every manager needs of other plugins, and what `needs` says.
fn needed<M: Manager>(needs: Needs<'_>) -> Vec<NeededCapability> {
    let media_type = <M::Title as Fetched>::MEDIA_TYPE;
    let Needs { catalogue: (catalogue_required, searched, looked_up), indexers, submit, assist, art } = needs;
    let catalogue = |capability: &str, why: &str| {
        let need = NeededCapability::new(capability).media_type(media_type).reason(why);
        if catalogue_required { need.required() } else { need }
    };
    let art = art.map(|why| NeededCapability::new(service::ARTWORK).media_type(media_type).reason(why));
    [
        vec![downloads_need(media_type), quality_need(media_type)],
        assist.map(assist_need).into_iter().collect(),
        vec![hints_need(media_type)],
        art.into_iter().collect(),
        vec![
            review_need(),
            crate::file_tags::file_tags_need(),
            catalogue(service::CATALOGUE_SEARCH, searched),
            catalogue(service::CATALOGUE_LOOKUP, looked_up).mode(DispatchMode::One),
            NeededCapability::new(service::INDEXER_SEARCH).required().media_type(media_type).reason(indexers),
            NeededCapability::new(service::DOWNLOAD_SUBMIT)
                .required()
                .mode(DispatchMode::One)
                .media_type(media_type)
                .reason(submit),
            NeededCapability::new(service::DOWNLOAD_REMOVE)
                .mode(DispatchMode::One)
                .media_type(media_type)
                .reason("Remove a download from its client once it's imported and done seeding"),
            NeededCapability::new(service::CATALOGUE_EXPORT)
                .mode(DispatchMode::All)
                .media_type(media_type)
                .reason(format!("Import another manager's {}", <M::Title as Importable>::WHAT)),
        ],
    ]
    .concat()
}

/// A bar chart of plugin `plugin`'s dataset `dataset`, counted by
/// `group_by`.
pub fn bar_report(
    plugin: &str,
    dataset: &str,
    (id, name, description): (&str, &str, &str),
    group_by: &str,
) -> PluginReport {
    PluginReport {
        id: id.into(),
        name: name.into(),
        description: Some(description.into()),
        spec: serde_json::json!({
            "render": "bar",
            "series": [{
                "source": format!("dataset:{plugin}:{dataset}"),
                "metric": { "kind": "count" },
                "group_by": group_by,
                "filters": []
            }]
        }),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_bar_report_counts_its_dataset_by_a_field() {
        let r = bar_report("p", "films", ("by-year", "By year", "Films by year."), "year");
        let series = &r.spec["series"][0];
        assert_eq!((&series["source"], &series["metric"]["kind"]), (&json!("dataset:p:films"), &json!("count")));
        assert_eq!(series["group_by"], "year");
        assert_eq!(r.needs.as_deref(), Some("browse"));
    }
}
