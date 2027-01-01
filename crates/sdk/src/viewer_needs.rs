//! What a viewer needs beside an item's own files, for a device to keep
//! with the item (`POST /v1/viewers/{viewer}/needs`): some of the files
//! of the plugin's sets ([`crate::FileSet`]). Asked of a
//! plugin with such files, about each item kept that one of its viewers
//! opens, on the device it runs on.

use serde::{Deserialize, Serialize};

use crate::Viewer;

/// An item a viewer would open: its types, and its files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ViewedItem {
    /// The item's asset types, as a viewer's `accepts` names them.
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub files: Vec<ViewedFile>,
}

/// One of the item's files, as its asset says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ViewedFile {
    pub filename: String,
    #[serde(default)]
    pub content_type: String,
}

/// What a viewer needs to open an item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ViewerNeeds {
    /// Files of the plugin's own sets. One it doesn't declare isn't fetched.
    #[serde(default)]
    pub files: Vec<NeededFile>,
}

/// A file of one of the plugin's own sets.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NeededFile {
    /// The set's `name`.
    pub set: String,
    /// The file's `path` in it.
    pub path: String,
}

impl Viewer {
    /// Whether one of `types` is one this opens: the same, whatever its
    /// letters' case, or any of a kind (`video/*`, `*`).
    pub fn opens_any(&self, types: &[String]) -> bool {
        types.iter().any(|t| self.accepts.iter().any(|accepted| matches(t.trim(), accepted.trim())))
    }
}

fn matches(of: &str, accepted: &str) -> bool {
    if of.is_empty() || accepted.is_empty() {
        return false;
    }
    if matches!(accepted, "*" | "*/*") || of.eq_ignore_ascii_case(accepted) {
        return true;
    }
    let kind = accepted.strip_suffix('*').filter(|kind| kind.ends_with('/'));
    kind.is_some_and(|kind| of.get(..kind.len()).is_some_and(|start| start.eq_ignore_ascii_case(kind)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ViewerVerb;

    #[test]
    fn a_viewer_opens_a_type_it_names_or_any_of_a_kind() {
        let opens = |accepts: &[&str], t: &str| {
            Viewer::link("v", "V", ViewerVerb::Read, accepts.iter().copied()).opens_any(&[t.to_owned()])
        };
        assert!(opens(&["tag:a", "video/*"], "Video/MP4"));
        assert!(opens(&["tag:a"], "TAG:A"));
        assert!(opens(&["*"], "x/y") && opens(&["*/*"], "x/y"));
        assert!(!opens(&["video/*"], "audio/flac"));
        assert!(!opens(&["video/*"], "video"));
        assert!(!opens(&["tag:*"], "tag:a"), "only a kind before a slash");
        assert!(!opens(&["*"], ""));
    }
}
