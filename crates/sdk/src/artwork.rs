//! Images: plugin-served image references, and what the
//! [`service::ARTWORK`] service is asked and answers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[cfg(doc)]
use crate::{CalendarEntry, Item, Manifest, service};
use crate::{FromPlugin, ItemRef};

/// Prefix marking an [`Item::image`] or [`CalendarEntry::image`] as a
/// plugin-served reference (`GET /v1/images/{ref}`), rewritten by the server
/// to `/api/v1/plugins/{plugin_id}/images/{ref}`.
pub const PLUGIN_IMAGE_PREFIX: &str = "plugin-image:";

/// The most of an image the server passes on from a plugin's
/// `GET /v1/images/{ref}`, to a browser or to another plugin.
pub const IMAGE_MAX_BYTES: usize = 16 * 1024 * 1024;

/// The image types the server passes on from a plugin's
/// `GET /v1/images/{ref}`: raster images, a favicon's `.ico` among them.
/// Never SVG: a document, able to carry script.
pub const IMAGE_TYPES: &[&str] = &[
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/avif",
    "image/gif",
    "image/bmp",
    "image/x-icon",
    "image/vnd.microsoft.icon",
];

/// Semantic artwork role for [`service::ARTWORK`] resolution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ArtworkRole {
    #[default]
    Cover,
    Backdrop,
    Logo,
    Thumbnail,
    #[serde(other)]
    Unknown,
}

/// Requested image size hint on `GET /v1/images/{ref}?size=...`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ImageSize {
    Thumb,
    Full,
    /// A size from a newer contract is this one.
    #[default]
    #[serde(other)]
    Card,
}

impl ImageSize {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("thumb") => ImageSize::Thumb,
            Some("full") => ImageSize::Full,
            _ => ImageSize::Card,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ImageSize::Thumb => "thumb",
            ImageSize::Card => "card",
            ImageSize::Full => "full",
        }
    }
}

/// One item an artwork plugin is asked to resolve: by its `external_ids`,
/// or, naming the `item`, from its files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ArtworkLookup {
    pub media_type: String,
    #[serde(default)]
    pub external_ids: BTreeMap<String, String>,
    #[serde(default)]
    pub roles: Vec<ArtworkRole>,
    /// The title it is, as the plugin holding it lists it, where its files
    /// may be looked at for art of their own. Named by a plugin keeping art
    /// beside its media, never by a page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<FromPlugin<ItemRef>>,
    /// What the `item`'s files open as ([`Item::asset_types`]), for a
    /// source to tell whether it can take art from them: the plugin holding
    /// it is waiting on the answer, and can't be asked. None, not said.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asset_types: Vec<String>,
}

/// `POST /v1/artwork/resolve`: batched artwork lookup for one or more items.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ArtworkResolveRequest {
    pub items: Vec<ArtworkLookup>,
}

impl ArtworkLookup {
    /// Whether it asks for `role`: it names it, or names no role.
    pub fn wants(&self, role: ArtworkRole) -> bool {
        self.roles.is_empty() || self.roles.contains(&role)
    }
}

impl ArtworkResolveRequest {
    /// Each item's cover, `cover` made of its `scheme` id, where it wants
    /// one: none for an item without that id, or that `cover` refuses.
    pub fn covers(&self, scheme: &str, cover: impl Fn(&str) -> Option<String>) -> Vec<ArtworkMatch> {
        self.items
            .iter()
            .map(|l| {
                let found = l.external_ids.get(scheme).filter(|_| l.wants(ArtworkRole::Cover)).and_then(|id| cover(id));
                ArtworkMatch::from(found.map(|r| BTreeMap::from([(ArtworkRole::Cover, r)])).unwrap_or_default())
            })
            .collect()
    }
}

/// Resolved artwork references for one item, keyed by [`ArtworkRole`].
/// Values are plugin-relative references served at `GET /v1/images/{ref}`
/// (or full URLs / `plugin-image:` refs).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ArtworkMatch {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub roles: BTreeMap<ArtworkRole, String>,
    /// This item's lookup failed: reported, not taken for no art, so it's
    /// asked again; the batch's other items stand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Its art is taken from the title's own file (the lookup's `item`), not
    /// made for it: any other source's goes before it, whatever their order.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_file: bool,
}

impl From<BTreeMap<ArtworkRole, String>> for ArtworkMatch {
    fn from(roles: BTreeMap<ArtworkRole, String>) -> Self {
        ArtworkMatch { roles, ..Default::default() }
    }
}

impl ArtworkMatch {
    /// An item whose lookup failed with `error`.
    pub fn failed(error: impl Into<String>) -> Self {
        ArtworkMatch { error: Some(error.into()), ..Default::default() }
    }
}

/// Builds a plugin-served image reference (`plugin-image:<reference>`) so the
/// server proxies the image through `/api/v1/plugins/{id}/images/{reference}`
/// without hardcoding the plugin's own id.
pub fn image_ref(reference: impl AsRef<str>) -> String {
    format!("{PLUGIN_IMAGE_PREFIX}{}", reference.as_ref().trim_start_matches('/'))
}

/// Extracts the plugin-relative image reference if `image` uses [`PLUGIN_IMAGE_PREFIX`].
pub fn parse_image_ref(image: &str) -> Option<&str> {
    image.strip_prefix(PLUGIN_IMAGE_PREFIX).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(ids: &[(&str, &str)], roles: Vec<ArtworkRole>) -> ArtworkLookup {
        ArtworkLookup {
            media_type: "a-type".into(),
            external_ids: ids.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
            roles,
            ..Default::default()
        }
    }

    #[test]
    fn a_lookup_and_a_match_are_as_they_were_but_for_what_they_add() {
        use serde_json::{from_value, json, to_value};
        let old = json!({ "media_type": "a-type", "external_ids": { "ref": "a" }, "roles": ["cover"] });
        let read: ArtworkLookup = from_value(old.clone()).unwrap();
        assert_eq!(read, lookup(&[("ref", "a")], vec![ArtworkRole::Cover]));
        assert_eq!(to_value(&read).unwrap(), old, "nothing said, nothing sent");
        let item = FromPlugin { plugin: "shelf".into(), item: ItemRef::new("a-type", "t1") };
        let named = ArtworkLookup { item: Some(item), asset_types: vec!["a/b".into()], ..read };
        let sent = to_value(&named).unwrap();
        assert_eq!(sent["item"], json!({ "plugin": "shelf", "media_type": "a-type", "item_id": "t1" }));
        assert_eq!(from_value::<ArtworkLookup>(sent).unwrap(), named);

        let old = json!({ "roles": { "cover": "plugin-image:a" } });
        let read: ArtworkMatch = from_value(old.clone()).unwrap();
        assert!(!read.from_file, "one that doesn't say was made for it");
        assert_eq!(to_value(&read).unwrap(), old);
        let taken = to_value(ArtworkMatch { from_file: true, ..read }).unwrap();
        assert_eq!(taken, json!({ "roles": { "cover": "plugin-image:a" }, "from_file": true }));
    }

    #[test]
    fn covers_are_made_of_one_schemes_ids_for_the_items_wanting_one() {
        let req = ArtworkResolveRequest {
            items: vec![
                lookup(&[("ref", "a"), ("other", "b")], vec![ArtworkRole::Cover]),
                lookup(&[("ref", "a")], vec![]),
                lookup(&[("other", "a")], vec![ArtworkRole::Cover]),
                lookup(&[("ref", "refused")], vec![ArtworkRole::Cover]),
                lookup(&[("ref", "a")], vec![ArtworkRole::Backdrop]),
            ],
        };
        let got = req.covers("ref", |id| (id != "refused").then(|| format!("cover/{id}")));
        let covers: Vec<Option<&str>> =
            got.iter().map(|m| m.roles.get(&ArtworkRole::Cover).map(String::as_str)).collect();
        assert_eq!(covers, [Some("cover/a"), Some("cover/a"), None, None, None]);
        assert!(got.iter().all(|m| m.error.is_none() && m.roles.len() <= 1));
    }
}
