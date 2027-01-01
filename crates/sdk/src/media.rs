//! Kinds of media ([`MediaType`]) and the fields their items carry.

use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};

use crate::{Manifest, UserTable};

#[cfg(doc)]
use crate::Item;

/// A named variant a [`MediaType`] supports (e.g. `4k`, `hd`, `ebook`, `audiobook`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Variant {
    pub id: String,
    pub label: String,
}

impl Variant {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Variant { id: id.into(), label: label.into() }
    }
}

/// A kind of media, e.g. films. Two plugins may offer the same id (an
/// integration with another app and a native films plugin); the UI groups them together, and
/// takes the icon and each field from the first plugin (by id) that has one, a field's
/// options from all of them. Where they declare a field differently is a
/// [`FieldConflict`] ([`field_conflicts`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MediaType {
    /// e.g. `movie`, `series`, `book`, `comic`.
    pub id: String,
    /// Plural, as shown in the UI, e.g. `Movies`.
    pub name: String,
    /// An icon the browser can show without reaching the plugin: a `data:`
    /// URL, usually a small SVG. The UI has a generic one for types without.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// What this type's [`Item`]s carry in [`Item::fields`], so the UI can
    /// show, filter, sort and group by them knowing nothing of the type.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    /// Named variants selectable on requests or carried on items (e.g. `4k`, `ebook`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<Variant>,
    /// The id of the one of its `fields` a library of it is browsed by
    /// (`genre`): one it offers to filter and group by, of a short, settled set
    /// of values, not one that grows with the library (`author`). The sidebar
    /// lists the field's values under the library, each opening it filtered to
    /// that value; each user can turn it off. It's the one most of the type's
    /// plugins name, of as many the first's (by id). None: it isn't split; a
    /// plugin offering a library names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browse_by: Option<String>,
    /// Tables of a user's own titles of this type, as another program
    /// imports them: in what they take away of theirs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<UserTable>,
}

impl MediaType {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        MediaType { id: id.into(), name: name.into(), ..Default::default() }
    }
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }
    pub fn field(mut self, field: Field) -> Self {
        self.fields.push(field);
        self
    }
    pub fn variant(mut self, variant: Variant) -> Self {
        self.variants.push(variant);
        self
    }
    /// Its user's titles as `table` too ([`MediaType::tables`]).
    pub fn table(mut self, table: UserTable) -> Self {
        self.tables.push(table);
        self
    }
    /// Browsed by its field `id` ([`MediaType::browse_by`]).
    pub fn browsed_by(mut self, id: impl Into<String>) -> Self {
        self.browse_by = Some(id.into());
        self
    }
}

/// One declared choice for a filterable [`Field`] (e.g. a platform, status, or
/// genre), optionally carrying a display label and a `data:image/` icon URL.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FieldOption {
    /// Raw field value matched against [`Item::fields`], e.g. `nes`, `snes`, `pc`.
    pub value: String,
    /// Optional human-readable label (defaults to `value` in the UI).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Optional icon as a `data:image/` URL (usually a small inline SVG).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl FieldOption {
    pub fn new(value: impl Into<String>) -> Self {
        FieldOption { value: value.into(), label: None, icon: None }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }
}

/// The field a user's own tags are in: [`Field::tag`].
pub const TAG: &str = "tag";

/// One piece of an item's metadata, e.g. a genre or a rating. Fields with
/// the same id are the same field, whichever plugin or media type they come
/// from: `year` on films and on books sorts together. A field several
/// plugins fill is declared with its constructor (`Field::year()`), so
/// they agree on its kind and values.
///
/// A field of kind [`FieldKind::Tags`] is a tag: its id the prefix, each
/// value a tag (`genre:horror`), and the library is filtered by them
/// across media types. Ids are singular (`genre`, `author`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Field {
    /// The key in [`Item::fields`], e.g. `year`, `genre`, `author`.
    pub id: String,
    /// As shown in the UI, e.g. `Year`.
    pub label: String,
    pub kind: FieldKind,
    /// Whether the UI offers to filter, sort and group by it.
    #[serde(default = "yes")]
    pub filter: bool,
    #[serde(default = "yes")]
    pub sort: bool,
    #[serde(default = "yes")]
    pub group: bool,
    /// Optional known values with display labels and icons (e.g. platforms).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<FieldOption>,
    /// Its value comes from what the plugin's one upstream account did (how
    /// often it played a title), so it's one user's: the server drops the
    /// field, and its values, for everyone but the user whose account an
    /// admin said that is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub personal: bool,
}

impl Field {
    /// Filterable, sortable and groupable.
    pub fn new(id: impl Into<String>, label: impl Into<String>, kind: FieldKind) -> Self {
        Field {
            id: id.into(),
            label: label.into(),
            kind,
            filter: true,
            sort: true,
            group: true,
            options: vec![],
            personal: false,
        }
    }

    /// Valued by what the plugin's one upstream account did.
    pub fn personal(mut self) -> Self {
        self.personal = true;
        self
    }

    /// `year`: the year it came out.
    pub fn year() -> Self {
        Field::new("year", "Year", FieldKind::Number)
    }

    /// `genre`: what kinds it is, each a name.
    pub fn genre() -> Self {
        Field::new("genre", "Genres", FieldKind::Tags)
    }

    /// `subject`: what it's about, as its source's headings or uploader
    /// say, each as written. Not a `genre`: there's no end of them.
    pub fn subject() -> Self {
        Field::new("subject", "Subjects", FieldKind::Tags)
    }

    /// `rating`: from 0 to 10.
    pub fn rating() -> Self {
        Field::new("rating", "Rating", FieldKind::Rating)
    }

    /// `platform`: what it runs on, one of a small set.
    pub fn platform() -> Self {
        Field::new("platform", "Platform", FieldKind::Enum)
    }

    /// `status`: one of a small set, as its source says it. A title's is
    /// where its manager stands with it (owned, wanted); how far it's come
    /// out is [`Field::release_status`], whether it's looked out for
    /// [`Field::monitored`].
    pub fn status() -> Self {
        Field::new("status", "Status", FieldKind::Enum)
    }

    /// `release_status`: where it stands in coming out (announced,
    /// released, continuing, ended), as its source says it.
    pub fn release_status() -> Self {
        Field::new("release_status", "Release status", FieldKind::Enum)
    }

    /// `author`: who wrote it (a book's author, a comic's or film's
    /// writer), each a name.
    pub fn author() -> Self {
        Field::new("author", "Authors", FieldKind::Tags)
    }

    /// `director`: who directed it, each a name.
    pub fn director() -> Self {
        Field::new("director", "Directors", FieldKind::Tags)
    }

    /// `cast`: who is in it, each a name.
    pub fn cast() -> Self {
        Field::new("cast", "Cast", FieldKind::Tags)
    }

    /// `narrator`: who reads it aloud, each a name.
    pub fn narrator() -> Self {
        Field::new("narrator", "Narrators", FieldKind::Tags)
    }

    /// `artist`: who drew or performed it (a comic's artist, a book's
    /// illustrator, music's), each a name.
    pub fn artist() -> Self {
        Field::new("artist", "Artists", FieldKind::Tags)
    }

    /// `studio`: who made it (a film's production company, a game's
    /// developer), each a name.
    pub fn studio() -> Self {
        Field::new("studio", "Studios", FieldKind::Tags)
    }

    /// `publisher`: who published it, each a name.
    pub fn publisher() -> Self {
        Field::new("publisher", "Publishers", FieldKind::Tags)
    }

    /// `collection`: the catalogue's groupings it belongs to (a series, a
    /// franchise), each a name.
    pub fn collection() -> Self {
        Field::new("collection", "Collections", FieldKind::Tags)
    }

    /// `tag`: free labels, each a name. The server adds a user's own tags
    /// on an item to it (see [`TAG`]), so a library is filtered by them as
    /// by any tag. Not a sort.
    pub fn tag() -> Self {
        Field::new(TAG, "Tags", FieldKind::Tags).unsorted()
    }

    /// `runtime`: how long it plays, in whole minutes.
    pub fn runtime() -> Self {
        Field::new("runtime", "Runtime (min)", FieldKind::Number)
    }

    /// `monitored`: whether its manager looks out for it, as
    /// [`monitored_field`] says it.
    pub fn monitored() -> Self {
        Field::new("monitored", "Monitored", FieldKind::Enum)
    }

    /// `volume`: which volume of its series it is.
    pub fn volume() -> Self {
        Field::new("volume", "Volume", FieldKind::Number)
    }

    /// `pages`: how many pages it has.
    pub fn pages() -> Self {
        Field::new("pages", "Pages", FieldKind::Number)
    }

    /// `subtitle`: the languages of the subtitle tracks its file holds,
    /// each as the file names it (`eng`). Not a sort.
    pub fn subtitle() -> Self {
        Field::new("subtitle", "Subtitles", FieldKind::Tags).unsorted()
    }

    /// `size_bytes`: how much room it takes, in bytes. Not a grouping.
    pub fn size() -> Self {
        Field::new("size_bytes", "Size", FieldKind::Bytes).ungrouped()
    }

    /// Not offered as a filter.
    pub fn unfiltered(mut self) -> Self {
        self.filter = false;
        self
    }

    /// Not offered as a sort.
    pub fn unsorted(mut self) -> Self {
        self.sort = false;
        self
    }

    /// Not offered as a grouping.
    pub fn ungrouped(mut self) -> Self {
        self.group = false;
        self
    }

    /// Declares known [`FieldOption`] choices (with optional labels and icons).
    pub fn with_options(mut self, options: Vec<FieldOption>) -> Self {
        self.options = options;
        self
    }
}

/// An item's `monitored` field ([`Field::monitored`]).
pub fn monitored_field(monitored: bool) -> serde_json::Value {
    if monitored { "monitored" } else { "unmonitored" }.into()
}

/// What a [`Field`]'s values are, and so how the UI treats them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    /// A string.
    Text,
    /// A JSON number.
    Number,
    /// A `YYYY-MM-DD` string.
    Date,
    /// A string from a small set (a status, a format).
    Enum,
    /// An array of strings (genres, tags).
    Tags,
    /// A number from 0 to 10.
    Rating,
    /// A JSON number of bytes: a size, shown in its largest whole unit.
    Bytes,
    /// A kind from a newer contract: shown as text.
    #[serde(other)]
    Unknown,
}

/// A field id declared two ways within a media type, in one `aspect`: its
/// kind, label, flags, or an option's label. Only one can be what the UI
/// shows; a field's options otherwise add up, each plugin knowing some.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldConflict {
    pub media_type: String,
    pub field: String,
    /// `kind`, `label`, `flags` or `option <value>`.
    pub aspect: String,
    /// Each way it's declared, and the plugins declaring it so, by id.
    pub declared: BTreeMap<String, Vec<String>>,
}

impl fmt::Display for FieldConflict {
    /// `thing score kind: number (three) or rating (one, two)`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let each: Vec<String> =
            self.declared.iter().map(|(way, plugins)| format!("{way} ({})", plugins.join(", "))).collect();
        write!(f, "{} {} {}: {}", self.media_type, self.field, self.aspect, each.join(" or "))
    }
}

/// Each field `manifests` declare two ways within a media type, by media
/// type, field id, then aspect (as [`FieldConflict`] has them).
pub fn field_conflicts<'a>(manifests: impl IntoIterator<Item = &'a Manifest>) -> Vec<FieldConflict> {
    type Ways = BTreeMap<String, Vec<String>>;
    let mut declared: BTreeMap<(&str, &str, usize, String), Ways> = BTreeMap::new();
    for m in manifests {
        for mt in &m.media_types {
            for f in &mt.fields {
                for (rank, aspect, way) in field_aspects(f) {
                    let plugins = declared.entry((&mt.id, &f.id, rank, aspect)).or_default().entry(way).or_default();
                    if !plugins.contains(&m.id) {
                        plugins.push(m.id.clone());
                    }
                }
            }
        }
    }
    declared
        .into_iter()
        .filter(|(_, ways)| ways.len() > 1)
        .map(|((media_type, field, _, aspect), mut declared)| {
            declared.values_mut().for_each(|plugins| plugins.sort());
            FieldConflict { media_type: media_type.into(), field: field.into(), aspect, declared }
        })
        .collect()
}

/// What of `f` must agree wherever it's declared, as (rank, aspect, how):
/// its kind, label and flags, then each labelled option's label.
fn field_aspects(f: &Field) -> Vec<(usize, String, String)> {
    let kind = serde_json::to_value(f.kind).ok().and_then(|k| k.as_str().map(str::to_owned));
    let flags: Vec<&str> = [(f.filter, "filter"), (f.sort, "sort"), (f.group, "group")]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect();
    let mut aspects = vec![
        (0, "kind".to_owned(), kind.unwrap_or_else(|| "unknown".into())),
        (1, "label".to_owned(), format!("{:?}", f.label)),
        (2, "flags".to_owned(), if flags.is_empty() { "none".into() } else { flags.join(" ") }),
    ];
    let labelled =
        f.options.iter().filter_map(|o| Some((3, format!("option {}", o.value), format!("{:?}", o.label.as_ref()?))));
    aspects.extend(labelled);
    aspects
}

pub(crate) fn yes() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_media_type_from_before_icons_and_fields_still_reads() {
        let t: MediaType = serde_json::from_value(json!({"id": "movie", "name": "Movies"})).unwrap();
        assert_eq!(t, MediaType::new("movie", "Movies"));
        // And one without them is written as before.
        assert_eq!(serde_json::to_value(&t).unwrap(), json!({"id": "movie", "name": "Movies"}));
    }

    /// A manifest `id` whose `media_type` has `field`.
    fn declaring(id: &str, media_type: &str, field: Field) -> crate::Manifest {
        crate::Manifest {
            id: id.into(),
            media_types: vec![MediaType::new(media_type, media_type).field(field)],
            ..Default::default()
        }
    }

    fn said(found: &[FieldConflict]) -> Vec<String> {
        found.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_field_of_two_kinds_in_one_media_type_conflicts() {
        let score = |kind| Field::new("score", "Score", kind);
        let one = declaring("one", "thing", score(FieldKind::Rating));
        let two = declaring("two", "thing", score(FieldKind::Rating));
        let elsewhere = declaring("elsewhere", "other", score(FieldKind::Number));
        assert!(field_conflicts([&one, &two, &elsewhere]).is_empty(), "a kind per media type");

        let three = declaring("three", "thing", score(FieldKind::Number));
        let found = field_conflicts([&two, &three, &one, &elsewhere, &one]);
        assert_eq!(said(&found), ["thing score kind: number (three) or rating (one, two)"]);
    }

    #[test]
    fn a_field_labelled_or_flagged_differently_conflicts() {
        let one = declaring("one", "thing", Field::genre());
        let two = declaring("two", "thing", Field::new("genre", "Subjects", FieldKind::Tags).unsorted().ungrouped());
        assert_eq!(
            said(&field_conflicts([&two, &one])),
            [
                "thing genre label: \"Genres\" (one) or \"Subjects\" (two)",
                "thing genre flags: filter (two) or filter sort group (one)"
            ]
        );
    }

    #[test]
    fn options_add_up_and_conflict_only_on_a_label() {
        let nes = |label: Option<&str>| {
            let o = FieldOption::new("nes");
            Field::platform().with_options(vec![match label {
                Some(l) => o.label(l),
                None => o,
            }])
        };
        let bare = declaring("bare", "game", Field::platform());
        let unlabelled = declaring("unlabelled", "game", nes(None));
        let one = declaring("one", "game", nes(Some("NES")));
        assert!(field_conflicts([&bare, &unlabelled, &one]).is_empty(), "each knows some of the values");

        let two = declaring("two", "game", nes(Some("Famicom")));
        assert_eq!(
            said(&field_conflicts([&one, &two, &bare])),
            ["game platform option nes: \"Famicom\" (two) or \"NES\" (one)"]
        );
    }

    #[test]
    fn a_size_is_a_number_of_bytes_never_grouped() {
        let f = Field::size();
        assert_eq!(
            (f.id.as_str(), f.kind, f.filter, f.sort, f.group),
            ("size_bytes", FieldKind::Bytes, true, true, false)
        );
        assert_eq!(serde_json::to_value(f.kind).unwrap(), json!("bytes"));
    }

    #[test]
    fn tags_are_declared_by_singular_prefixes() {
        let tags = [
            Field::genre(),
            Field::subject(),
            Field::author(),
            Field::director(),
            Field::cast(),
            Field::narrator(),
            Field::artist(),
            Field::studio(),
            Field::publisher(),
            Field::collection(),
            Field::subtitle(),
            Field::tag(),
        ];
        let ids: Vec<&str> = tags.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "genre",
                "subject",
                "author",
                "director",
                "cast",
                "narrator",
                "artist",
                "studio",
                "publisher",
                "collection",
                "subtitle",
                TAG
            ]
        );
        assert!(tags.iter().all(|f| f.kind == FieldKind::Tags && f.filter));
        assert_eq!(
            serde_json::to_value(Field::tag()).unwrap(),
            json!({"id": "tag", "label": "Tags", "kind": "tags", "filter": true, "sort": false, "group": true})
        );
        let read: Field = serde_json::from_value(json!({"id": "genre", "label": "Genres", "kind": "tags"})).unwrap();
        assert_eq!(read, Field::genre());
    }

    #[test]
    fn fields_default_to_everything_and_unknown_kinds_are_tolerated() {
        let f: Field = serde_json::from_value(json!({"id": "x", "label": "X", "kind": "hologram"})).unwrap();
        assert_eq!(f.kind, FieldKind::Unknown);
        assert!(f.filter && f.sort && f.group);
        let f: Field =
            serde_json::from_value(json!({"id": "x", "label": "X", "kind": "tags", "group": false})).unwrap();
        assert!(f.filter && f.sort && !f.group);
    }
}
