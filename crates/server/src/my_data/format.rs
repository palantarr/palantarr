//! The archive's format: what each file in it is called and holds. Said for
//! whoever reads one without palantarr in `docs/operating/my-data.md`; a
//! change that an older reader would misread is another [`VERSION`].

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use palantarr_api::my_data::LeftOut;
use palantarr_sdk::{ProgressItem, UserFile, UserItem, UserRecord};
use palantarr_store::{Settings, sync::Stamps};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What [`Contents::format`] says.
pub const FORMAT: &str = "palantarr-my-data";
pub const VERSION: u32 = 1;

/// Says what the archive is, for people.
pub const README: &str = "README.txt";
/// A [`Contents`].
pub const CONTENTS: &str = "palantarr.json";
/// A [`SettingsFile`].
pub const SETTINGS: &str = "settings.json";
/// A list of [`PlaceLine`]s.
pub const PLACES: &str = "places.json";
/// A list of [`TagLine`]s.
pub const TAGS: &str = "tags.json";
/// A list of [`TitleLine`]s: the items named in the rest.
pub const TITLES: &str = "titles.json";
/// A list of [`FileLine`]s.
pub const FILES: &str = "files.json";
/// `documents/<plugin>.jsonl`: a [`DocLine`] a line.
pub const DOCUMENTS: &str = "documents/";
/// `records/<plugin>.jsonl`: a [`UserRecord`] a line.
pub const RECORDS: &str = "records/";
/// `tables/<name>.csv`: the same for other programs, brought back from none.
pub const TABLES: &str = "tables/";
/// `files/<title>/<name>`: the bytes.
pub const FILES_DIR: &str = "files/";
pub const LINES: &str = ".jsonl";

/// The collection what waits for its title is kept in, a [`Waiting`] each:
/// the user's, under the plugin it's for, and no plugin's to name.
pub const UNMATCHED: &str = "@unmatched";

/// What the archive is, written last: what it says is in it is.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Contents {
    pub format: String,
    pub version: u32,
    pub made_at: DateTime<Utc>,
    /// The palantarr that made it, by its version.
    pub made_by: String,
    /// Whose it is, for people: nothing is taken from it by this.
    pub user: Person,
    pub counts: Counts,
    /// Said of them on that server and not in here, and why.
    pub left_out: Vec<LeftOut>,
    /// What should be in here and couldn't be read or asked for.
    pub missing: Vec<LeftOut>,
}

/// What's read of a [`Contents`]: the rest is for people.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct About {
    pub format: String,
    pub version: u32,
    pub made_at: DateTime<Utc>,
    #[serde(default)]
    pub counts: Counts,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Counts {
    pub places: u64,
    pub tags: u64,
    pub documents: u64,
    pub records: u64,
    pub files: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SettingsFile {
    pub settings: Settings,
    /// When each key was last written.
    #[serde(default)]
    pub written_at: Stamps,
}

/// Where they got to in a title.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlaceLine {
    #[serde(flatten)]
    pub item: UserItem,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub finished: bool,
    /// How far, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
    /// The same as what plays it says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reached_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
}

impl PlaceLine {
    pub fn new(plugin: String, place: ProgressItem) -> Self {
        let ProgressItem { item_id, media_type, title, finished, position, cursor, last_at, external_ids, .. } = place;
        let item = UserItem { plugin, media_type, item_id };
        PlaceLine { item, title, finished, position, cursor, reached_at: last_at, external_ids }
    }

    /// The title it's a place in.
    pub fn titled(&self) -> TitleLine {
        let (item, title, external_ids) = (self.item.clone(), self.title.clone(), self.external_ids.clone());
        TitleLine { item, title, external_ids, ..Default::default() }
    }
}

/// A tag of theirs on a title, by one of the title's external ids.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagLine {
    pub tag: String,
    pub media_type: String,
    pub scheme: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
}

/// An item as the server it was on had it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TitleLine {
    #[serde(flatten)]
    pub item: UserItem,
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// What a table has of it besides: only as it's found here.
    #[serde(skip)]
    pub fields: BTreeMap<String, Value>,
}

/// A document a plugin keeps for them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DocLine {
    pub collection: String,
    pub key: String,
    pub written_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What it's of, where its plugin says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<UserItem>,
    /// The fields taken out of it, a secret each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets_left_out: Vec<String>,
    /// As the plugin wrote it.
    pub value: Value,
}

/// A file documents name by its digest, and where in the archive it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileLine {
    #[serde(flatten)]
    pub file: UserFile,
    pub path: String,
}

/// Something brought back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Thing {
    Document(DocLine),
    Record(UserRecord),
    Place(PlaceLine),
}

impl Thing {
    pub fn item(&self) -> Option<&UserItem> {
        match self {
            Thing::Document(d) => d.item.as_ref(),
            Thing::Record(r) => r.item.as_ref(),
            Thing::Place(p) => Some(&p.item),
        }
    }

    pub fn title(&self) -> Option<&str> {
        match self {
            Thing::Document(d) => d.title.as_deref(),
            Thing::Record(r) => r.title.as_deref(),
            Thing::Place(p) => Some(p.title.as_str()),
        }
        .filter(|t| !t.is_empty())
    }

    /// What tells it from the user's other things of its plugin.
    pub fn named(&self) -> String {
        match self {
            Thing::Document(d) => format!("document\n{}\n{}", d.collection, d.key),
            Thing::Record(r) => format!("record\n{}\n{}", r.collection, r.key),
            Thing::Place(p) => format!("place\n{}\n{}", p.item.media_type, p.item.item_id),
        }
    }
}

/// A thing brought back that has no place here yet, kept as the user's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
    pub title: TitleLine,
    pub why: String,
    pub thing: Thing,
    /// The file it names: said here so that it's kept as long.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<UserFile>,
}
