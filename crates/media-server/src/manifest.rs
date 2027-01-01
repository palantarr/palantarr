//! What every media server's manifest says alike.

use palantarr_sdk::{
    Field, FieldKind, Manifest, MediaType, OfferedCapability, PluginCheck, PluginReport, Upstream, service, uses::Use,
};
use serde_json::json;

/// A media server's manifest: a local upstream, a server for its titles,
/// `id`, `name` and `version`. The rest is filled in over it.
pub fn manifest(id: &str, name: &str, version: &str) -> Manifest {
    Manifest { upstream: Some(Upstream::Local), uses: vec![Use::MediaServer], ..Manifest::new(id, name, version) }
}

/// Media types it serves, `(id, name, icon, group)`, each with `fields`,
/// and browsed by `group`, the one of them it says
/// ([`MediaType::browse_by`]).
pub fn media_types(types: &[(&str, &str, &str, Field)], fields: &[Field]) -> Vec<MediaType> {
    types
        .iter()
        .map(|(id, name, icon, group)| {
            let mut mt = MediaType::new(*id, *name).icon(*icon).browsed_by(group.id.as_str());
            mt.fields = fields.to_vec();
            palantarr_titles::table::logged(mt)
        })
        .collect()
}

/// `services` offered, and `discover` and `progress` for each of `watched`
/// (none, without).
pub fn offers(services: &[&str], watched: &[&str]) -> Vec<OfferedCapability> {
    let mut offers = OfferedCapability::each(services);
    if !watched.is_empty() {
        offers.extend(OfferedCapability::each_for(&[service::DISCOVER, service::PROGRESS], watched));
    }
    offers
}

/// `discover.personal` offered for `media_types`: what the server suggests
/// from what its account did (`watching::discover_recommended`).
pub fn suggests(media_types: &[&str]) -> OfferedCapability {
    OfferedCapability::new(service::DISCOVER_PERSONAL).media_types(media_types).personal()
}

/// A dataset's fields for a row per title: its title, media type and
/// library, then `more`.
pub fn title_fields(more: Vec<Field>) -> Vec<Field> {
    let mut fields = vec![
        Field::new("title", "Title", FieldKind::Text),
        Field::new("media_type", "Media type", FieldKind::Enum),
        Field::new("library", "Library", FieldKind::Enum),
    ];
    fields.extend(more);
    fields
}

/// The `upstream` check: whether `name` answers.
pub fn upstream_check(name: &str) -> PluginCheck {
    PluginCheck { id: "upstream".into(), label: format!("{name} reachable") }
}

/// How much of a title the account hasn't read: `unread`.
pub fn unread_field() -> Field {
    Field::new("unread", "Unread", FieldKind::Number).personal()
}

/// A bar report summing [`unread_field`] (> 0) by title from a media server
/// dataset.
pub fn unread_report(id: &str, name: &str, description: &str, label: &str, source: &str) -> PluginReport {
    PluginReport {
        id: id.into(),
        name: name.into(),
        description: Some(description.into()),
        spec: json!({
            "render": "bar",
            "series": [{
                "label": label,
                "source": source,
                "metric": { "kind": "sum", "field": "unread" },
                "group_by": "title",
                "filters": [{ "field": "unread", "op": "gt", "value": "0" }]
            }]
        }),
        personal: true,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::integration::recent_fill;

    use super::*;

    #[test]
    fn a_server_manifest_is_valid_with_its_parts() {
        let fields = [Field::year()];
        let m = Manifest {
            media_types: media_types(&[("movie", "Movies", palantarr_sdk::icon::FILM, Field::year())], &fields),
            offers: offers(&["library"], &["movie"]),
            fills: vec![recent_fill("Recently added (Shelf)", 20)],
            checks: vec![upstream_check("Shelf")],
            ..manifest("shelf", "Shelf", "0.1.0")
        };
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert_eq!(m.media_types[0].fields, fields);
        let offered: Vec<_> = m.offers.iter().map(|o| (o.capability.as_str(), o.media_types.len())).collect();
        assert_eq!(offered, [("library", 0), ("discover", 1), ("progress", 1)]);
        assert_eq!(title_fields(vec![]).len(), 3);
        assert_eq!(m.checks[0].label, "Shelf reachable");
    }
}
