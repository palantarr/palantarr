//! The events plugins send one another: each kind's name and its payload.
//! A sender builds the payload type and a subscriber reads it, so the two
//! can't drift apart. A kind not here is a plugin's own: any name, any
//! payload.
//!
//! | Kind | Payload |
//! |---|---|
//! | `media.available` | [`MediaAvailable`] |
//! | `media.removed` | [`MediaRemoved`] |
//! | `request.updated` | [`RequestUpdated`] |
//! | `follow.available` | [`FollowAvailable`] |
//! | `follow.titled` | [`FollowTitled`] |
//! | `problem.reported`, `problem.updated` | [`ProblemUpdated`] |
//! | `removal.updated` | [`RemovalUpdated`] |
//! | `download.completed`, `download.failed`, `download.stalled` | [`Download`] |
//! | `own-copy.failed` | [`OwnCopyFailed`], from the server |
//! | `job.completed`, `job.failed` | from the server: the plugin and job |

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{Download, EmitEvent, Manifest, PluginEvent};

/// The most users a plugin asks about at once (`Host::hearers`).
pub const HEARERS_MAX: usize = 1_000;

/// Names the item's media type, as its manager knows it: one naming none
/// is no one's ([`PluginEvent::arrived`]).
pub const MEDIA_AVAILABLE: &str = "media.available";
pub const MEDIA_REMOVED: &str = "media.removed";
pub const REQUEST_UPDATED: &str = "request.updated";
pub const FOLLOW_AVAILABLE: &str = "follow.available";
/// A title new to a tag a user follows: about the catalogue's title.
pub const FOLLOW_TITLED: &str = "follow.titled";
pub const PROBLEM_REPORTED: &str = "problem.reported";
pub const PROBLEM_UPDATED: &str = "problem.updated";
pub const REMOVAL_UPDATED: &str = "removal.updated";
pub const DOWNLOAD_COMPLETED: &str = "download.completed";
pub const DOWNLOAD_FAILED: &str = "download.failed";
/// A download that stopped moving: its `error` says for how long.
pub const DOWNLOAD_STALLED: &str = "download.stalled";
/// A user's own storage has had no copy of what's theirs for a while.
pub const OWN_COPY_FAILED: &str = "own-copy.failed";
pub const JOB_COMPLETED: &str = "job.completed";
pub const JOB_FAILED: &str = "job.failed";

/// The capability a plugin offers to send `kind`, for a kind others act on
/// as said by one doing that job: a download's end only from a plugin
/// taking downloads. None: any plugin may send it.
pub fn sent_only_offering(kind: &str) -> Option<&'static str> {
    match kind {
        DOWNLOAD_COMPLETED | DOWNLOAD_FAILED | DOWNLOAD_STALLED => Some(crate::service::DOWNLOAD_SUBMIT),
        _ => None,
    }
}

/// Whether a `kind` is of a media type, so one sent naming none is
/// refused: a title available is no one's to hear without its type.
pub fn needs_media_type(kind: &str) -> bool {
    kind == MEDIA_AVAILABLE
}

/// A payload of one of these kinds.
pub trait Payload: Serialize + DeserializeOwned {}

impl Payload for Download {}

impl Download {
    /// `download.completed` or `download.failed` for it: about the item it's
    /// for, when its client knows.
    pub fn event(&self, kind: &str) -> EmitEvent {
        EmitEvent {
            kind: kind.into(),
            media_type: self.media_type.clone(),
            item_id: self.item_id.clone(),
            payload: serde_json::to_value(self).unwrap_or_default(),
            users: vec![],
        }
    }
}

impl EmitEvent {
    /// An event of `kind` about an item, carrying `payload`.
    pub fn of<P: Payload>(kind: &str, media_type: &str, item_id: &str, payload: &P) -> Self {
        EmitEvent {
            kind: kind.into(),
            media_type: Some(media_type.into()),
            item_id: Some(item_id.into()),
            payload: serde_json::to_value(payload).unwrap_or_default(),
            users: vec![],
        }
    }

    /// As the server publishes it: from `plugin`, numbered `id`, now.
    pub fn stamped(self, id: String, plugin: &str) -> PluginEvent {
        PluginEvent {
            id,
            kind: self.kind,
            plugin: plugin.into(),
            media_type: self.media_type,
            item_id: self.item_id,
            payload: self.payload,
            users: self.users,
            at: chrono::Utc::now(),
        }
    }
}

impl PluginEvent {
    /// Its payload, as `P`: `None` if it isn't one.
    pub fn payload_as<P: Payload>(&self) -> Option<P> {
        serde_json::from_value(self.payload.clone()).ok()
    }

    /// Its media type, when it names one `manifest` declares: the events a
    /// plugin takes. One naming none is no one's.
    pub fn media_type_in(&self, manifest: &Manifest) -> Option<&str> {
        let named = self.media_type.as_deref()?;
        manifest.media_types.iter().any(|m| m.id == named).then_some(named)
    }

    /// A `media.available` of one of `manifest`'s media types: its payload
    /// and that type. `None` for anything else.
    pub fn arrived(&self, manifest: &Manifest) -> Option<(MediaAvailable, &str)> {
        let media_type = self.media_type_in(manifest).filter(|_| self.kind == MEDIA_AVAILABLE)?;
        Some((self.payload_as()?, media_type))
    }
}

/// Whether `folder` holds `path`: it, or anything under it.
pub fn folder_holds(folder: &str, path: &str) -> bool {
    let folder = folder.trim_end_matches('/');
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The libraries to rescan for a title that arrived in `dir` (as their
/// server sees it): those whose `folders` hold it, or every one when the
/// folder isn't known.
pub fn libraries_holding<'a, L, F>(dir: Option<&str>, libraries: &'a [L], folders: F) -> Vec<&'a L>
where
    F: Fn(&L) -> Vec<&str>,
{
    libraries.iter().filter(|l| dir.is_none_or(|d| folders(l).iter().any(|f| folder_holds(f, d)))).collect()
}

/// `media.available`: an item's files are in the library. Its paths are
/// relative to the media root, the folder each manager's library is a
/// folder of (`/media/library`): a manager's own folder comes first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MediaAvailable {
    pub title: String,
    /// The item's folder, relative to the media root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// The files that arrived, relative to the media root.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<ArrivedFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    /// IDs in other catalogues, by catalogue.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// A quality label, e.g. a resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// Its images, to keep beside it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artwork: Vec<crate::Artwork>,
}
impl Payload for MediaAvailable {}

/// A file that arrived with a title: an episode, a track, a volume.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ArrivedFile {
    /// Relative to the media root.
    pub path: String,
    /// Its own title, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What it is (`episode`, `track`, ...), when it has a title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

impl MediaAvailable {
    /// Its folder where the media root is `root` (as another service mounts
    /// it): `None` without a folder or a root.
    pub fn dir_under(&self, root: Option<&str>) -> Option<String> {
        let root = root.map(|r| r.trim_end_matches('/')).filter(|r| !r.is_empty())?;
        let dir = self.dir.as_deref().map(|d| d.trim_matches('/')).filter(|d| !d.is_empty())?;
        Some(format!("{root}/{dir}"))
    }
}

/// `media.removed`: a title, or a part of it, left the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MediaRemoved {
    pub title: String,
    /// The part removed: absent, all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// Whether its files were deleted (recycled), or only forgotten.
    #[serde(default)]
    pub delete_files: bool,
    /// Why, as the removal said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
impl Payload for MediaRemoved {}

/// `request.updated`: a user's request was made, or moved on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RequestUpdated {
    pub key: String,
    /// Whose request it is (a user id).
    pub owner: String,
    /// Who asked on their behalf, if someone did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_by: Option<String>,
    /// The item's plugin.
    pub plugin: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// `waiting`, `requested`, `approved`, `downloading`,
    /// `partially_available`, `declined`, `failed` or `available`.
    pub status: String,
    /// What it was: absent for a new request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}
impl Payload for RequestUpdated {}

/// `follow.available`: an item users follow is available.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FollowAvailable {
    pub plugin: String,
    pub title: String,
    /// The users (ids) who follow it.
    pub followers: Vec<String>,
}
impl Payload for FollowAvailable {}

/// `follow.titled`: a catalogue has a title new to a tag (`prefix:value`)
/// its `owner` follows, to be told of.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FollowTitled {
    /// The follower (a user id).
    pub owner: String,
    pub prefix: String,
    pub value: String,
    /// The catalogue that knows it.
    pub plugin: String,
    pub title: String,
    /// When it's out (a date), if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
}
impl Payload for FollowTitled {}

/// `problem.reported` and `problem.updated`: a user's report of a problem
/// with an item, and what became of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProblemUpdated {
    pub id: String,
    /// Who reported it (a user id).
    pub owner: String,
    pub plugin: String,
    pub title: String,
    /// What's wrong, e.g. `audio`.
    pub kind: String,
    /// `open`, `resolved`, ...
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    /// The plugins it was passed to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwarded_to: Vec<String>,
}
impl Payload for ProblemUpdated {}

/// `removal.updated`: a user's request to remove an item, made or decided.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RemovalUpdated {
    pub id: String,
    /// Who asked (a user id).
    pub owner: String,
    pub plugin: String,
    pub title: String,
    /// `waiting`, `removed`, `declined`, ...
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwarded_to: Vec<String>,
}
impl Payload for RemovalUpdated {}

/// `own-copy.failed`: copies of what's a user's to their own storage have
/// failed for a while. Said once, until one is made.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OwnCopyFailed {
    /// Whose (a user id).
    pub owner: String,
    /// The kind of storage, as it's called.
    pub storage: String,
    /// When the first of them failed. Why is said to them alone, in the app.
    pub since: chrono::DateTime<chrono::Utc>,
}
impl Payload for OwnCopyFailed {}

#[cfg(test)]
mod media_available {
    use super::MediaAvailable;

    #[test]
    fn its_folder_is_found_under_another_services_root() {
        let m = MediaAvailable { dir: Some("Films/Driftmoor (2021)/".into()), ..Default::default() };
        assert_eq!(m.dir_under(Some("/data/media/")).as_deref(), Some("/data/media/Films/Driftmoor (2021)"));
        assert_eq!(m.dir_under(None), None);
        assert_eq!(m.dir_under(Some("")), None);
        assert_eq!(MediaAvailable::default().dir_under(Some("/m")), None);
    }
}

#[cfg(test)]
mod arrivals {
    use super::{MEDIA_AVAILABLE, MEDIA_REMOVED, MediaAvailable, folder_holds, libraries_holding, needs_media_type};
    use crate::{EmitEvent, Manifest, MediaType, PluginEvent};

    fn event(kind: &str, media_type: Option<&str>) -> PluginEvent {
        let arrived = MediaAvailable { title: "Inkwell Harbour".into(), ..Default::default() };
        let mut e = EmitEvent::of(kind, media_type.unwrap_or_default(), "1", &arrived);
        e.media_type = media_type.map(str::to_owned);
        e.stamped("1".into(), "a-manager")
    }

    #[test]
    fn an_arrival_is_heard_by_the_plugins_whose_manifest_declares_its_media_type() {
        let serves = Manifest {
            media_types: ["comic", "manga"].map(|t| MediaType { id: t.into(), ..Default::default() }).to_vec(),
            ..Default::default()
        };
        let comic = event(MEDIA_AVAILABLE, Some("comic"));
        let (arrived, media_type) = comic.arrived(&serves).unwrap();
        assert_eq!((arrived.title.as_str(), media_type), ("Inkwell Harbour", "comic"));
        assert!(event(MEDIA_AVAILABLE, Some("music")).arrived(&serves).is_none(), "not one it serves");
        assert!(event(MEDIA_AVAILABLE, None).arrived(&serves).is_none(), "naming no type, it's no one's");
        assert!(event(MEDIA_REMOVED, Some("comic")).arrived(&serves).is_none(), "another kind");
        assert_eq!(event(MEDIA_REMOVED, Some("manga")).media_type_in(&serves), Some("manga"));
        assert_eq!(event(MEDIA_REMOVED, None).media_type_in(&serves), None);
    }

    #[test]
    fn an_arrival_needs_its_media_type_and_other_kinds_do_not() {
        assert!(needs_media_type(MEDIA_AVAILABLE));
        assert!(!needs_media_type(MEDIA_REMOVED));
        assert!(!needs_media_type("a-plugins.own-kind"));
    }

    #[test]
    fn a_folder_holds_what_is_under_it_and_nothing_beside_it() {
        assert!(folder_holds("/data/comics", "/data/comics/Inkwell Harbour"));
        assert!(folder_holds("/data/comics/", "/data/comics"));
        assert!(!folder_holds("/data/comics", "/data/comics-old/Inkwell Harbour"));
        assert!(!folder_holds("/data/manga", "/data/comics/Inkwell Harbour"));
    }

    #[test]
    fn the_libraries_to_rescan_are_those_holding_the_folder_or_all_without_one() {
        type Library = (&'static str, Vec<&'static str>);
        fn folders(l: &Library) -> Vec<&str> {
            l.1.clone()
        }
        fn names(picked: Vec<&Library>) -> Vec<&str> {
            picked.into_iter().map(|l| l.0).collect()
        }
        let libs: [Library; 2] = [("Comics", vec!["/data/comics"]), ("Manga", vec!["/data/manga", "/more/manga"])];
        assert_eq!(names(libraries_holding(Some("/more/manga/Norakuro"), &libs, folders)), ["Manga"]);
        assert_eq!(names(libraries_holding(None, &libs, folders)), ["Comics", "Manga"]);
        assert!(libraries_holding(Some("/elsewhere/Norakuro"), &libs, folders).is_empty(), "not this server's");
    }
}
