//! Besides media types, a plugin adds to the app in two ways: views (a
//! sidebar entry and the screen behind it) and fills (something in a slot,
//! a named place in a screen someone else owns). The shell owns some slots;
//! a plugin may offer slots in its own screens. A fill is declarative where
//! it can be (a stat or a list the shell draws from the plugin's data), and a
//! web component only where the shell can't draw it.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[cfg(doc)]
use crate::USER_PERMISSIONS_HEADER;
use crate::{Field, MediaType, yes};

/// The slots the shell owns, and the kinds of fill each takes.
pub const SHELL_SLOTS: &[(&str, &[FillKind])] = &[
    ("home.widget", &[FillKind::Stat, FillKind::Stats, FillKind::List, FillKind::Component]),
    ("settings.section", &[FillKind::Component]),
    ("item.panel", &[FillKind::List, FillKind::Component]),
    ("item.action", &[FillKind::Component]),
    ("item.row_action", &[FillKind::Component]),
    // An action on a tag a screen shows (`prefix:value`): its context
    // `{ prefix, value }`.
    ("tag.action", &[FillKind::Component]),
    ("plugins.badge", &[FillKind::Stat]),
    ("doctor.panel", &[FillKind::Component]),
    ("shell.theme", &[FillKind::Stylesheet]),
    ("shell.style", &[FillKind::Stylesheet]),
];

/// The slots shown for one item: `item.<name>`. A fill in one is for the
/// items of its [`Fill::media_types`].
pub const ITEM_SLOT_PREFIX: &str = "item.";

/// In a fill's [`Fill::media_types`]: items of every media type.
pub const ANY_MEDIA_TYPE: &str = "*";

/// A place a plugin adds to the app: a sidebar entry, and the UI it opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct View {
    /// Unique within the plugin; with the plugin's id, the view's address.
    pub id: String,
    /// The sidebar entry's text.
    pub label: String,
    /// Like a media type's: a `data:` image URL. The app has a generic one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Which part of the sidebar it goes in.
    #[serde(default)]
    pub section: Section,
    /// Where in its section: lower comes first; ties go by label.
    #[serde(default)]
    pub order: i32,
    pub ui: Ui,
    /// A permission the user must have to see it (e.g. `request`): see
    /// [`USER_PERMISSIONS_HEADER`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
    /// It takes a media type: the sidebar lists under it each media type
    /// whose services include one it `reads` (every type, if
    /// it names none), each opening it with `type=<id>` in its route. Under
    /// a type its plugin has browsed by a field (`browse_by`),
    /// its values open it with `filter.<field>=<value>` too, or
    /// `group=<field>`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_media_type: bool,
    /// No sidebar entry: it's reached by its route, or from elsewhere in
    /// the app.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unlisted: bool,
    /// It shows search results for `q` (and `type`) in its route: the
    /// app's search box opens it for "View all results".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub search_results: bool,
    /// It's the app's Plugins page: the sidebar's Plugins entry opens it.
    /// With no live view declaring it, the app shows its own plugin table.
    /// Opened with a `capability` in its route's parameters, it shows what offers that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plugins_page: bool,
    /// The server's merged endpoints its screen reads (`library`,
    /// `calendar`, `datasets`): a frontend showing it may reach them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<String>,
}

impl View {
    /// A link to whichever view takes a media type and `reads` this (a
    /// merged endpoint, e.g. `library`), opened for `media_type`: it names
    /// no plugin, so it works whichever one offers the view.
    #[must_use]
    pub fn link_reading(reads: &str, media_type: &str) -> String {
        format!("#view?reads={reads}&type={media_type}")
    }
}

/// The parts of the sidebar a view can go in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Section {
    /// With Home, Library and Calendar: what people use.
    #[default]
    Main,
    /// Operational and activity views, grouped in a collapsible "Activity"
    /// section between `main` and `admin`.
    Activity,
    /// With Plugins: running palantarr.
    Admin,
    /// A section from a newer contract: shown in `main`.
    #[serde(other)]
    Unknown,
}

/// A named, optionally collapsible sidebar group declared by a plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SidebarGroup {
    /// Unique within the plugin: lower-case letters, digits and hyphens.
    pub id: String,
    /// Display label in the sidebar.
    pub label: String,
    /// Optional `data:` image URL icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Which part of the sidebar this group appears in.
    #[serde(default)]
    pub section: Section,
    /// Ordering within `section`: lower comes first; ties break by label.
    #[serde(default)]
    pub order: i32,
    /// Whether users can collapse/expand this group (default `true`).
    #[serde(default = "yes")]
    pub collapsible: bool,
    /// Whether other plugins may attach their views to this group via
    /// `"<plugin>:<id>"` in `Manifest::view_groups` (default `false`).
    #[serde(default)]
    pub shareable: bool,
    /// Optional list of this plugin's own `View::id`s placed in this group.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<String>,
}

impl Default for SidebarGroup {
    fn default() -> Self {
        SidebarGroup {
            id: String::new(),
            label: String::new(),
            icon: None,
            section: Section::Main,
            order: 0,
            collapsible: true,
            shareable: false,
            views: vec![],
        }
    }
}

/// A slot a plugin offers in its own screens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Slot {
    /// `<plugin id>.<name>`, e.g. `library.item-badge`.
    pub id: String,
    pub label: String,
    /// The kinds of fill it takes.
    pub accepts: Vec<FillKind>,
}

/// Preferred grid dimensions for a `home.widget` fill, on a 12-column grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WidgetSize {
    /// Default width in columns (`1..=12`).
    pub w: u8,
    /// Default height in grid rows (`>= 1`).
    pub h: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_w: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_h: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_w: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_h: Option<u8>,
}

impl WidgetSize {
    pub fn new(w: u8, h: u8) -> Self {
        WidgetSize { w, h, min_w: None, min_h: None, max_w: None, max_h: None }
    }
    pub fn min(mut self, w: u8, h: u8) -> Self {
        self.min_w = Some(w);
        self.min_h = Some(h);
        self
    }
    pub fn max(mut self, w: u8, h: u8) -> Self {
        self.max_w = Some(w);
        self.max_h = Some(h);
        self
    }
}

/// One choice of those a setting or a widget parameter has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ParamOption {
    pub value: String,
    pub label: String,
    /// The heading it's listed under, with the others of its group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

impl ParamOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        ParamOption { value: value.into(), label: label.into(), group: None }
    }
    pub fn group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }
}

/// What kind of value a [`WidgetParam`] accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ParamKind {
    Text,
    Number,
    Bool,
    Select,
    /// A kind from a newer contract: edited as text.
    #[serde(other)]
    Unknown,
}

/// A configurable parameter for a `home.widget` fill, so one widget can be
/// placed several times with different settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WidgetParam {
    /// Parameter key (sent as `param.<id>` on fill queries and in `host.params`).
    pub id: String,
    pub label: String,
    pub kind: ParamKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ParamOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Where its choices come from, when the plugin learns them as it runs:
    /// a path in its own app (`GET`), answering `[ParamOption]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options_from: Option<String>,
    /// The widget shows nothing until it's set: it isn't placed on a Home
    /// made for someone automatically.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

impl WidgetParam {
    fn of(id: impl Into<String>, label: impl Into<String>, kind: ParamKind, options: Vec<ParamOption>) -> Self {
        WidgetParam {
            id: id.into(),
            label: label.into(),
            kind,
            options,
            default: None,
            description: None,
            options_from: None,
            required: false,
        }
    }
    pub fn text(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::of(id, label, ParamKind::Text, vec![])
    }
    pub fn number(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::of(id, label, ParamKind::Number, vec![])
    }
    pub fn boolean(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::of(id, label, ParamKind::Bool, vec![])
    }
    pub fn select(id: impl Into<String>, label: impl Into<String>, options: Vec<ParamOption>) -> Self {
        Self::of(id, label, ParamKind::Select, options)
    }
    optional_setters!(default_value => default: Value, describe => description: String, options_from => options_from: String);
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }
}

/// Something a plugin puts in a slot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Fill {
    /// Unique within the plugin.
    pub id: String,
    /// The slot it goes in: one of [`SHELL_SLOTS`], or a plugin's.
    pub slot: String,
    /// Its title where the slot shows one.
    pub label: String,
    /// Where in the slot: lower comes first; ties go by label.
    #[serde(default)]
    pub order: i32,
    pub content: FillContent,
    /// A permission the user must have to see it, as for [`View::needs`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
    /// Preferred grid dimensions for `home.widget` fills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<WidgetSize>,
    /// Per-instance parameters for `home.widget` fills.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<WidgetParam>,
    /// Whether the widget responds to the dashboard's shared time range.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uses_time_range: bool,
    /// For an `item.*` slot only: the media types of the items it's shown
    /// for, or `"*"` ([`ANY_MEDIA_TYPE`]) for every one. None: its plugin's
    /// own; a plugin of none names them. The server lists it with these
    /// resolved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_types: Vec<String>,
}

impl Default for Fill {
    fn default() -> Self {
        Fill {
            id: String::new(),
            slot: String::new(),
            label: String::new(),
            order: 0,
            content: FillContent::Stat,
            needs: None,
            size: None,
            parameters: vec![],
            uses_time_range: false,
            media_types: vec![],
        }
    }
}

impl Fill {
    /// A Home widget of a number or short text ([`FillContent::Stat`]) at
    /// `order`, for whoever may browse.
    pub fn stat(id: &str, label: &str, order: i32) -> Self {
        Fill {
            id: id.into(),
            slot: "home.widget".into(),
            label: label.into(),
            order,
            content: FillContent::Stat,
            needs: browse(),
            size: Some(WidgetSize::new(3, 2).min(2, 2)),
            ..Default::default()
        }
    }

    /// For the items of `media_types` only (an `item.*` fill), or
    /// [`ANY_MEDIA_TYPE`].
    pub fn for_media_types(mut self, media_types: &[&str]) -> Self {
        self.media_types = media_types.iter().map(|t| (*t).into()).collect();
        self
    }

    /// Whether it goes in a slot shown for one item.
    pub fn is_for_an_item(&self) -> bool {
        self.slot.starts_with(ITEM_SLOT_PREFIX)
    }

    /// The media types of the items it's shown for, its plugin's being
    /// `own`: its own list, or else `own`'s. Empty for a fill not in an
    /// `item.*` slot.
    pub fn media_types_for(&self, own: &[MediaType]) -> Vec<String> {
        match (self.is_for_an_item(), self.media_types.is_empty()) {
            (false, _) => vec![],
            (true, false) => self.media_types.clone(),
            (true, true) => own.iter().map(|t| t.id.clone()).collect(),
        }
    }
}

/// What a fill is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FillContent {
    /// A number or short text the shell draws, from the plugin's
    /// `GET /v1/fills/{id}` ([`FillData::Stat`]).
    Stat,
    /// A list the shell draws, from the same ([`FillData::List`]).
    List,
    /// Stats the shell draws, one tile each, as many as the plugin has
    /// now ([`FillData::Stats`]).
    Stats,
    /// A web component, for anything the shell can't draw.
    Component { ui: Ui },
    /// A CSS stylesheet, loaded by `<link rel="stylesheet">` (never inlined,
    /// preserving CSP): a file served under `/v1/ui/{stylesheet}`, or one
    /// made for the signed-in user, `app/<path>`, the plugin's app route
    /// `GET /v1/app/<path>` answering `{ "css": "…" }` (empty: none).
    Stylesheet { stylesheet: String },
    /// A kind from a newer contract: not shown.
    #[serde(other)]
    Unknown,
}

impl FillContent {
    pub fn kind(&self) -> FillKind {
        match self {
            FillContent::Stat => FillKind::Stat,
            FillContent::List => FillKind::List,
            FillContent::Stats => FillKind::Stats,
            FillContent::Component { .. } => FillKind::Component,
            FillContent::Stylesheet { .. } => FillKind::Stylesheet,
            FillContent::Unknown => FillKind::Unknown,
        }
    }
}

/// The kinds of fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FillKind {
    Stat,
    List,
    Stats,
    Component,
    Stylesheet,
    #[serde(other)]
    Unknown,
}

/// What a declarative fill shows, from `GET /v1/fills/{id}`. A fill in an
/// `item.*` slot is asked with `?plugin=&media_type=&item_id=`, naming the
/// item it's shown for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FillData {
    Stat {
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        /// An app route to open, e.g. `#requests`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link: Option<String>,
    },
    List {
        items: Vec<ListItem>,
    },
    Stats {
        items: Vec<StatItem>,
    },
    /// A kind from a newer contract: the shell shows nothing for it.
    #[serde(other)]
    Unknown,
}

/// One tile of a `stats` fill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StatItem {
    pub label: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
    /// An app route to open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// A `data:` image URL, like a media type's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// How a stat reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Ok,
    Warn,
    Err,
    #[serde(other)]
    Unknown,
}

/// One line of a list fill.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ListItem {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// A URL a browser can load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// An app route, or a URL opened outside the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// When it happens, if it's dated: the shell shows it in the viewer's
    /// own terms ("Tomorrow", "Fri 28 Nov").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<DateTime<Utc>>,
    /// The title it's about, if it's one of the plugin's: the line is shown
    /// only to who the policies let see that. A line naming a title the
    /// plugin has without it is shown to everyone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ListedItem>,
}

/// The title a [`ListItem`] is about, as the policies are asked of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ListedItem {
    pub id: String,
    pub media_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_rating: Option<crate::ContentRating>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, serde_json::Value>,
}

impl From<crate::Item> for ListedItem {
    fn from(i: crate::Item) -> Self {
        ListedItem { id: i.id, media_type: i.media_type, content_rating: i.content_rating, fields: i.fields }
    }
}

/// A check a plugin declares for the Doctor: something only it can test,
/// such as whether the service it fronts answers. A failing one is always a
/// warning.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PluginCheck {
    /// Unique within the plugin: lower-case letters, digits and hyphens.
    pub id: String,
    pub label: String,
}

impl PluginCheck {
    /// The id of [`PluginCheck::settings`].
    pub const SETTINGS: &str = "settings";

    /// The check of what the plugin's settings name: it fails while one
    /// names what the plugin, which knows them all, doesn't know
    /// ([`CheckOutcome::known`]). For text that `options` can't hold.
    pub fn settings() -> Self {
        PluginCheck { id: Self::SETTINGS.into(), label: "Settings known".into() }
    }
}

/// Which section of the in-app Documentation viewer a plugin doc appears in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DocSection {
    /// Friendly end-user guide, listed under **Operating → Plugins**.
    Operating,
    /// Operator/admin setup and settings guide, listed under **Administering → Plugins**.
    /// A section from a newer contract is listed here too.
    #[default]
    #[serde(other)]
    Administering,
}

/// A documentation page a plugin contributes to the app's docs viewer,
/// served under its `/v1/docs/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Doc {
    /// Unique within the plugin: lower-case letters, digits and hyphens.
    pub id: String,
    /// Shown in the docs viewer under Plugins (typically the plugin's name, or
    /// a page title when a plugin ships more than one page).
    pub label: String,
    /// The markdown file, as a relative `.md` path under `/v1/docs/` (e.g.
    /// `README.md` or `operating.md`), with no `..`.
    pub path: String,
    /// Which section of the docs viewer this page belongs in (`operating` for
    /// friendly end-user guides; `administering` for setup and settings).
    #[serde(default)]
    pub section: DocSection,
    /// A short line describing the page, shown in the docs index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blurb: Option<String>,
    /// A permission the user must have to see it, as for [`View::needs`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
}

impl Doc {
    /// Friendly end-user guide, served at `operating.md` under `/v1/docs/` and
    /// shown under **Operating → Plugins**.
    pub fn operating(label: impl Into<String>, blurb: impl Into<String>) -> Self {
        Doc {
            id: "operating".into(),
            label: label.into(),
            path: "operating.md".into(),
            section: DocSection::Operating,
            blurb: Some(blurb.into()),
            needs: None,
        }
    }

    /// Admin/operator setup and settings guide, served at `README.md` under
    /// `/v1/docs/` and shown under **Administering → Plugins** for admins.
    pub fn administering(label: impl Into<String>, blurb: impl Into<String>) -> Self {
        Doc {
            id: "administering".into(),
            label: label.into(),
            path: "README.md".into(),
            section: DocSection::Administering,
            blurb: Some(blurb.into()),
            needs: Some("manage_plugins".into()),
        }
    }

    /// Require a specific permission to see and read this doc.
    pub fn with_needs(mut self, permission: impl Into<String>) -> Self {
        self.needs = Some(permission.into());
        self
    }
}

/// A structured tabular dataset (metrics, inventory, status rows) a plugin
/// exposes at `GET /v1/datasets/{id}` for Reports and self-service queries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Dataset {
    /// Unique within the plugin: lower-case letters, digits and hyphens.
    pub id: String,
    /// Human label shown in the Reports source picker (e.g. "Nodes").
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Columns/metrics present on each row returned by `GET /v1/datasets/{id}`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    /// Optional permission required to query this dataset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
}

impl Default for Dataset {
    /// None yet, for whoever may browse.
    fn default() -> Self {
        Dataset { id: String::new(), label: String::new(), description: None, fields: vec![], needs: browse() }
    }
}

/// Rows returned by `GET /v1/datasets/{id}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DatasetRows {
    #[serde(default)]
    pub rows: Vec<BTreeMap<String, Value>>,
}

/// A canned report template contributed by a plugin, shown in the Reports UI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PluginReport {
    /// Unique within the plugin: lower-case letters, digits and hyphens.
    pub id: String,
    /// Report display name.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Declarative report definition (`render`, `series`, optional `media_type`
    /// or `time_range`) executed by the Reports plugin over library, calendar,
    /// or plugin datasets.
    pub spec: Value,
    /// Optional permission required to see this report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
    /// It's of what the plugin's one upstream account did (its dataset's
    /// `personal` fields): shown only to the user whose account an admin
    /// said that is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub personal: bool,
}

impl Default for PluginReport {
    /// None yet, for whoever may browse.
    fn default() -> Self {
        PluginReport {
            id: String::new(),
            name: String::new(),
            description: None,
            spec: Value::Null,
            needs: browse(),
            personal: false,
        }
    }
}

/// What a dataset, a report or a Home stat needs unless it says
/// otherwise: `browse`.
fn browse() -> Option<String> {
    Some("browse".into())
}

/// A declared check's answer, from `GET /v1/checks/{id}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CheckOutcome {
    pub ok: bool,
    pub message: String,
}

impl CheckOutcome {
    pub fn ok(message: impl Into<String>) -> Self {
        CheckOutcome { ok: true, message: message.into() }
    }
    pub fn failed(message: impl Into<String>) -> Self {
        CheckOutcome { ok: false, message: message.into() }
    }
    /// What [`PluginCheck::settings`] says: each of `unknown` is a setting's
    /// label, what it names, and what's known (`Layout: {x} isn't …`).
    pub fn known(unknown: &[String]) -> Self {
        match unknown {
            [] => CheckOutcome::ok("Everything the settings name is known"),
            some => CheckOutcome::failed(some.join("; ")),
        }
    }
    /// Passed, described by `message`, when the upstream answered; failed
    /// with its error when it didn't.
    pub fn of<T, E: std::fmt::Display, M: Into<String>>(answer: Result<T, E>, message: impl FnOnce(T) -> M) -> Self {
        match answer {
            Ok(v) => CheckOutcome::ok(message(v)),
            Err(e) => CheckOutcome::failed(e.to_string()),
        }
    }
}

/// A call from a plugin's own UI to its own backend, passed on by the server
/// as `GET` or `POST /v1/app/{path}`, for the user (see `runtime::caller`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AppRequest {
    /// `GET` or `POST`.
    pub method: String,
    /// The path after `/v1/app/`.
    pub path: String,
    #[serde(default)]
    pub query: BTreeMap<String, String>,
    /// A `POST`'s JSON body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
}

/// Where an `item.*` or `home.widget` fill is shown: the item it's shown for,
/// plus any shared dashboard context (`time_range`) and per-instance widget
/// parameters (`param.<id>` query keys).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FillContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// A URL a browser can load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// It's in a library already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_library: Option<bool>,
    /// Shared dashboard time range (e.g. `7d`, `14d`, `30d`, `90d`), if set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_range: Option<String>,
    /// Per-instance widget parameter values (`param.<id>` query keys).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
}

impl FillContext {
    /// Decodes a flat query map from `GET /v1/fills/{id}` into a [`FillContext`].
    pub fn from_query(query: &BTreeMap<String, String>) -> Self {
        let get = |k: &str| query.get(k).cloned().filter(|v| !v.is_empty());
        let mut params = BTreeMap::new();
        for (k, v) in query {
            if let Some(name) = k.strip_prefix("param.")
                && !name.is_empty()
                && !v.is_empty()
            {
                params.insert(name.to_owned(), v.clone());
            }
        }
        FillContext {
            plugin: get("plugin"),
            media_type: get("media_type"),
            item_id: get("item_id"),
            title: get("title"),
            image: get("image"),
            in_library: query.get("in_library").and_then(|v| v.parse().ok()),
            time_range: get("time_range"),
            params,
        }
    }

    /// Reads one per-instance widget parameter by id, if present and non-empty.
    pub fn param(&self, id: &str) -> Option<&str> {
        self.params.get(id).map(String::as_str).filter(|s| !s.is_empty())
    }
}

/// A view's or fill's UI: a web component the plugin serves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Ui {
    /// The ES module that defines the element, as a path under the plugin's
    /// `/v1/ui/`, e.g. `calendar.js`. Relative, with no `..`.
    pub module: String,
    /// The custom element the module defines, e.g. `palantarr-calendar`:
    /// lower case, starting with a letter, with a hyphen.
    pub element: String,
}

/// The action verb shown on an item's primary viewer button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ViewerVerb {
    Read,
    Play,
    Launch,
    /// A verb from a newer SDK.
    #[serde(other)]
    Unknown,
}

/// Whose the keys and gamepad are while a [`Viewer`] is open full.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ViewerInput {
    /// The app's too: they move around it, and Esc closes the viewer.
    #[default]
    Shared,
    /// The viewer's alone (a game): the app's navigation stands aside, and
    /// the viewer is closed by holding Esc, or a pad's Select and Start
    /// together.
    Captured,
    /// From a newer SDK: shared.
    #[serde(other)]
    Unknown,
}

impl ViewerInput {
    /// Whether it's the default, left out when written.
    pub fn is_shared(&self) -> bool {
        *self == ViewerInput::Shared
    }
}

/// How a [`Viewer`] opens an item: an in-app/framed web component, an
/// external URL answered by `GET /v1/open/{viewer}?item=…`, or a session
/// the plugin runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewerOpen {
    /// A web component served from `GET /v1/ui/{module}`.
    Component { module: String, element: String },
    /// A URL resolved on demand by `GET /v1/open/{viewer}?item=…`.
    Link,
    /// A session: a program the plugin runs, shown in the app's own player,
    /// which sends its input back (see [`crate::SessionRequest`]).
    Session,
    /// A way of opening from a newer SDK: offered by no server that reads it.
    #[serde(other)]
    Unknown,
}

/// A media viewer contributed by a plugin, matched against [`Item::asset_types`]
/// as opaque content-type strings (exact match or `type/*` wildcard).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Viewer {
    /// Unique within the plugin.
    pub id: String,
    /// Display name when picking among multiple matching viewers.
    pub label: String,
    /// Verb for the item's single primary button (`read`, `play`, `launch`).
    pub verb: ViewerVerb,
    /// Opaque content types this viewer handles (e.g. `application/epub+zip`, `video/*`).
    #[serde(default)]
    pub accepts: Vec<String>,
    /// How it opens.
    pub open: ViewerOpen,
    /// Optional permission required to use this viewer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
    /// Whose the keys and gamepad are while it's open full.
    #[serde(default, skip_serializing_if = "ViewerInput::is_shared")]
    pub input: ViewerInput,
    /// One of the plugin's declared [`PluginCheck`]s whose answer says
    /// whether this viewer can open items now: failing, it's skipped for the
    /// user's next, its message shown as what's missing. None: always.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
    /// Its component shares memory between workers. An admin approves it
    /// first (`threads.<viewer>`): shared memory is also a precise clock. It's
    /// always framed, and passed over where the browser can't give its frame
    /// a process of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub threads: bool,
    /// How well it opens what it `accepts`, by the entry there: viewers the
    /// user hasn't put in order are tried the best first. One with no entry
    /// is untried; none is ever hidden for it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fits: BTreeMap<String, ViewerFit>,
}

/// How well a viewer opens a type.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ViewerFit {
    #[serde(default)]
    pub is: Fit,
    /// What the user should know, in a few words, shown where they choose:
    /// for `partly`, what's missing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

/// The same for every plugin, so that theirs can be compared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Every one tried opened, with nothing known to be missing.
    Well,
    /// Some did, or something is missing.
    Partly,
    /// Not known: it should. Also a word from a newer SDK.
    #[default]
    #[serde(other)]
    Untried,
}

impl Viewer {
    /// A viewer opening as `open` says, everything else as by default.
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        verb: ViewerVerb,
        accepts: impl IntoIterator<Item = impl Into<String>>,
        open: ViewerOpen,
    ) -> Self {
        Viewer {
            id: id.into(),
            label: label.into(),
            verb,
            accepts: accepts.into_iter().map(Into::into).collect(),
            open,
            needs: None,
            input: ViewerInput::Shared,
            check: None,
            threads: false,
            fits: BTreeMap::new(),
        }
    }

    /// Constructs a [`ViewerOpen::Link`] viewer resolved by `GET /v1/open/{id}?item=…`.
    pub fn link(
        id: impl Into<String>,
        label: impl Into<String>,
        verb: ViewerVerb,
        accepts: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Viewer::new(id, label, verb, accepts, ViewerOpen::Link)
    }
}

/// Answer to `GET /v1/open/{viewer}?item=…` for a [`ViewerOpen::Link`] viewer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ViewerOpenResponse {
    /// `http:` or `https:` URL to open for the user.
    pub url: String,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{ImageSize, Manifest};

    use super::*;

    #[test]
    fn a_dataset_and_a_report_are_for_whoever_may_browse_unless_they_say() {
        assert_eq!(Dataset::default().needs.as_deref(), Some("browse"));
        assert_eq!(PluginReport::default().needs.as_deref(), Some("browse"));
    }

    #[test]
    fn a_check_is_its_answer_described_or_its_error() {
        let answered: Result<usize, String> = Ok(3);
        assert_eq!(CheckOutcome::of(answered, |n| format!("{n} shelves")), CheckOutcome::ok("3 shelves"));
        let failed: Result<usize, String> = Err("refused".into());
        assert_eq!(CheckOutcome::of(failed, |_| "unused"), CheckOutcome::failed("refused"));
    }

    #[test]
    fn activity_section_round_trips_and_unknown_falls_back() {
        let v: View = serde_json::from_value(json!({
            "id": "act", "label": "Activity", "section": "activity",
            "ui": {"module": "act.js", "element": "x-act"}
        }))
        .unwrap();
        assert_eq!(v.section, Section::Activity);
        assert_eq!(serde_json::to_value(Section::Activity).unwrap(), json!("activity"));
        let u: View = serde_json::from_value(json!({
            "id": "fut", "label": "Future", "section": "future_section",
            "ui": {"module": "fut.js", "element": "x-fut"}
        }))
        .unwrap();
        assert_eq!(u.section, Section::Unknown);
    }

    #[test]
    fn a_viewer_from_a_newer_sdk_falls_back_instead_of_failing_its_manifest() {
        let v: Viewer = serde_json::from_value(json!({
            "id": "v", "label": "V", "verb": "listen", "accepts": ["x/y"],
            "open": {"kind": "hologram", "beam": "on"}
        }))
        .unwrap();
        assert_eq!(v.verb, ViewerVerb::Unknown);
        assert_eq!(v.open, ViewerOpen::Unknown);
    }

    #[test]
    fn a_viewer_opens_as_a_session() {
        let open: ViewerOpen = serde_json::from_value(json!({"kind": "session"})).unwrap();
        assert_eq!(open, ViewerOpen::Session);
        assert_eq!(serde_json::to_value(open).unwrap(), json!({"kind": "session"}));
    }

    #[test]
    fn a_viewer_shares_the_input_unless_it_captures_it() {
        let base = json!({"id": "v", "label": "V", "verb": "launch", "accepts": [], "open": {"kind": "link"}});
        let v: Viewer = serde_json::from_value(base.clone()).unwrap();
        assert_eq!(v.input, ViewerInput::Shared);
        assert!(serde_json::to_value(&v).unwrap().get("input").is_none(), "the default isn't written");
        let mut captured = base.clone();
        captured["input"] = json!("captured");
        let v: Viewer = serde_json::from_value(captured.clone()).unwrap();
        assert_eq!(v.input, ViewerInput::Captured);
        assert_eq!(serde_json::to_value(&v).unwrap(), captured);
        let mut future = base;
        future["input"] = json!("telepathic");
        let v: Viewer = serde_json::from_value(future).unwrap();
        assert_eq!(v.input, ViewerInput::Unknown);
    }

    #[test]
    fn a_viewer_names_the_check_that_says_whether_it_can_open() {
        let base = json!({"id": "v", "label": "V", "verb": "launch", "accepts": [], "open": {"kind": "link"}});
        let v: Viewer = serde_json::from_value(base.clone()).unwrap();
        assert_eq!(v.check, None, "one from an older SDK has none: it's always available");
        assert!(serde_json::to_value(&v).unwrap().get("check").is_none(), "none isn't written");
        let mut checked = base;
        checked["check"] = json!("installed");
        let v: Viewer = serde_json::from_value(checked.clone()).unwrap();
        assert_eq!(v.check.as_deref(), Some("installed"));
        assert_eq!(serde_json::to_value(&v).unwrap(), checked);
    }

    #[test]
    fn contributions_default_and_tolerate_the_future() {
        let v: View = serde_json::from_value(json!({
            "id": "cal", "label": "Calendar", "section": "sidebar-of-the-future",
            "ui": {"module": "cal.js", "element": "x-cal"}
        }))
        .unwrap();
        assert_eq!((v.section, v.order), (Section::Unknown, 0));
        let f: Fill = serde_json::from_value(
            json!({"id": "f", "slot": "home.widget", "label": "F", "content": {"kind": "stat"}}),
        )
        .unwrap();
        assert_eq!((f.order, f.content.kind()), (0, FillKind::Stat));
        let f: Fill = serde_json::from_value(json!({"id": "f", "slot": "home.widget", "label": "F",
            "content": {"kind": "hologram", "beam": 3}}))
        .unwrap();
        assert_eq!(f.content, FillContent::Unknown);
    }

    #[test]
    fn a_newer_plugins_values_are_tolerated() {
        // A doc for a section this server doesn't know is still listed, in the
        // default one.
        let d: Doc =
            serde_json::from_value(json!({"id": "d", "label": "D", "path": "d.md", "section": "reference"})).unwrap();
        assert_eq!(d.section, DocSection::Administering);
        // An image size it doesn't know is the default size.
        let s: ImageSize = serde_json::from_value(json!("poster-wall")).unwrap();
        assert_eq!(s, ImageSize::Card);
        // A fill answer of a kind it doesn't know is Unknown, not an error.
        let f: FillData = serde_json::from_value(json!({"kind": "gauge", "value": 0.4})).unwrap();
        assert_eq!(f, FillData::Unknown);
    }

    #[test]
    fn fill_data_reads_as_the_shell_expects() {
        let d: FillData = serde_json::from_value(json!({"kind": "stat", "value": "3", "tone": "warn"})).unwrap();
        assert_eq!(d, FillData::Stat { value: "3".into(), caption: None, tone: Some(Tone::Warn), link: None });
        let d: FillData =
            serde_json::from_value(json!({"kind": "list", "items": [{"title": "A", "link": "#requests"}]})).unwrap();
        let FillData::List { items } = d else { panic!("a list") };
        assert_eq!(items[0].link.as_deref(), Some("#requests"));
        let d: FillData =
            serde_json::from_value(json!({"kind": "stats", "items": [{"label": "Books", "value": "4"}]})).unwrap();
        let FillData::Stats { items } = d else { panic!("stats") };
        assert_eq!((items[0].label.as_str(), items[0].value.as_str(), items[0].icon.as_ref()), ("Books", "4", None));
        // Only Home takes stats.
        let m = Manifest {
            id: "x".into(),
            name: "X".into(),
            version: "1".into(),
            fills: vec![Fill {
                id: "s".into(),
                slot: "item.panel".into(),
                label: "S".into(),
                order: 0,
                content: FillContent::Stats,
                needs: None,
                media_types: vec![ANY_MEDIA_TYPE.into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(m.problems().len(), 1);
    }

    #[test]
    fn widget_size_parameters_and_fill_context_query_round_trip() {
        let f = Fill {
            id: "coming-up".into(),
            slot: "home.widget".into(),
            label: "Coming up".into(),
            order: 0,
            content: FillContent::List,
            needs: None,
            size: Some(WidgetSize::new(6, 4).min(4, 2).max(12, 8)),
            parameters: vec![
                WidgetParam::select(
                    "range",
                    "Range",
                    vec![ParamOption::new("7d", "This week"), ParamOption::new("30d", "Next month")],
                )
                .default_value("7d"),
                WidgetParam::number("limit", "Limit").default_value(10),
            ],
            uses_time_range: true,
            ..Default::default()
        };
        let v = serde_json::to_value(&f).unwrap();
        let back: Fill = serde_json::from_value(v).unwrap();
        assert_eq!(back, f);

        let q = BTreeMap::from([
            ("item_id".into(), "42".into()),
            ("in_library".into(), "true".into()),
            ("time_range".into(), "30d".into()),
            ("param.range".into(), "14d".into()),
            ("param.media_type".into(), "movie".into()),
            ("param.empty".into(), "".into()),
        ]);
        let ctx = FillContext::from_query(&q);
        assert_eq!(ctx.item_id.as_deref(), Some("42"));
        assert_eq!(ctx.in_library, Some(true));
        assert_eq!(ctx.time_range.as_deref(), Some("30d"));
        assert_eq!(ctx.param("range"), Some("14d"));
        assert_eq!(ctx.param("media_type"), Some("movie"));
        assert_eq!(ctx.param("empty"), None);
    }
}
