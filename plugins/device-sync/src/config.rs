//! The folders the user set: each for the kept titles of one media type,
//! or for files of their own that every device of theirs has.

use palantarr_sdk::{Resolved, Setting, SettingKind};

use crate::shared::entry::Seen;

pub const FOLDERS: &str = "folders";
pub const SHARED: &str = "shared";
/// How a title's files are laid out, when nothing says.
pub const LAYOUT: &str = "{title}/{file}";

/// A folder kept titles of one media type are copied to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub media_type: String,
    /// As the user wrote it.
    pub folder: String,
    pub layout: String,
    /// The titles it's for, of those: `platform=ps1`, a field and its
    /// value. None: all.
    pub only: Option<String>,
}

/// A folder of the user's own files, in step on each of their devices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    /// What every device calls it: the same name, the same files.
    pub name: String,
    /// Where it is on this one, as the user wrote it.
    pub folder: String,
}

impl Shared {
    /// What's known of `path` in it before it's looked at.
    pub fn unseen(&self, path: &str) -> Seen {
        Seen { name: self.name.clone(), folder: self.folder.clone(), path: path.to_owned(), ..Seen::default() }
    }
}

pub fn settings() -> Vec<Setting> {
    vec![
        Setting::new(FOLDERS, "Folders", SettingKind::List)
            .describe("Where kept titles are copied, a folder for each media type.")
            .fields(vec![
                Setting::new("mediaType", "Media type", SettingKind::MediaType)
                    .required()
                    .example("book")
                    .describe("Its kept titles go to this folder."),
                Setting::new("folder", "Folder", SettingKind::Directory)
                    .required()
                    .example("/home/me/Books")
                    .describe("An existing folder on this device, by its whole path."),
                Setting::new("layout", "Layout", SettingKind::Text)
                    .default_value(LAYOUT)
                    .describe(
                        "Where each file goes in it: {title}, {file} (its name), {id}, any field of the title's by its id \
                         ({platform}, say), and / between folders.",
                    ),
                Setting::new("only", "Only titles where", SettingKind::Text).example("platform=ps1").describe(
                    "A field's id and its value, for a program that names its folders its own way. Of the entries for one \
                     folder, the first that takes a title places it. Empty: every title.",
                ),
            ]),
        Setting::new(SHARED, "Folders kept the same", SettingKind::List)
            .describe(
                "Folders of your own files, a game's saves say, that each of your devices has the same. Give one the same \
                 name on each device, and its whole path on this one.",
            )
            .fields(vec![
                Setting::new("name", "Name", SettingKind::Text)
                    .required()
                    .example("Saves")
                    .describe("The same name on each device: the files are matched by it."),
                Setting::new("folder", "Folder", SettingKind::Directory)
                    .required()
                    .example("/home/me/Saves")
                    .describe("An existing folder on this device, by its whole path."),
            ]),
    ]
}

/// The text `entry` has for `id`, if any.
fn text(entry: &serde_json::Value, id: &str) -> Option<String> {
    entry.get(id)?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// The shared folders `settings` has; an entry missing a part is left out.
pub fn shared(settings: &Resolved) -> Vec<Shared> {
    let entry = |e: &serde_json::Value| Some(Shared { name: text(e, "name")?, folder: text(e, "folder")? });
    settings.list(SHARED).unwrap_or_default().iter().filter_map(entry).collect()
}

/// The folders `settings` has; an entry missing a part is left out.
pub fn targets(settings: &Resolved) -> Vec<Target> {
    let entry = |e: &serde_json::Value| {
        let layout = text(e, "layout").unwrap_or_else(|| LAYOUT.to_owned());
        Some(Target { media_type: text(e, "mediaType")?, folder: text(e, "folder")?, layout, only: text(e, "only") })
    };
    settings.list(FOLDERS).unwrap_or_default().iter().filter_map(entry).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::*;

    #[test]
    fn a_folder_is_its_media_type_its_path_and_a_layout() {
        let of = |folders| {
            let stored = BTreeMap::from([(FOLDERS.to_owned(), folders)]);
            targets(&Resolved::resolve("device-sync", &settings(), &stored, |_| None))
        };
        let target = |t: &str, f: &str, l: &str, only: Option<&str>| Target {
            media_type: t.into(),
            folder: f.into(),
            layout: l.into(),
            only: only.map(str::to_owned),
        };
        assert_eq!(
            of(json!([
                { "mediaType": " book ", "folder": "/books" },
                { "mediaType": "film", "folder": "/films", "layout": "{file}", "only": "genre=noir" },
            ])),
            [target("book", "/books", LAYOUT, None), target("film", "/films", "{file}", Some("genre=noir"))]
        );
        assert_eq!(of(json!([{ "mediaType": "book" }])), [], "no folder");
        assert_eq!(targets(&Resolved::resolve("device-sync", &settings(), &BTreeMap::new(), |_| None)), []);
    }
}
