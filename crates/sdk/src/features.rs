//! What of the contract a plugin can't do without, by name
//! ([`Manifest::requires`]). A server drops what it doesn't know of a
//! manifest without a word: for a field that keeps something to one user,
//! that shows it to everyone. So a plugin says the names of what it uses,
//! and a server without one refuses it, saying which. The server's answer
//! to a registration says which it has ([`crate::Registered::features`]).
//!
//! [`FEATURES`] is the one list. The SDK names what a manifest declares
//! itself ([`Manifest::naming_features`]); `tests/features.rs` fails for a
//! new field or value of a manifest until it's put here, or among those an
//! older server may drop.

use crate::{Manifest, OnDevices, UserCollection, ViewerOpen};

/// What's of one account's, kept to its user.
pub const PERSONAL: &str = "personal";
/// Viewers that open as a session the plugin runs.
pub const SESSION_VIEWERS: &str = "session-viewers";
/// Plugins a device runs itself.
pub const DEVICES: &str = "devices";
/// Outside programs, approved and launched.
pub const PROGRAMS: &str = "programs";
/// Files fetched once approved, kept for the plugin.
pub const FILE_SETS: &str = "file-sets";
/// The version of what a plugin keeps: an older one is never run over it.
pub const DATA_VERSION: &str = "data-version";
/// How a per-user collection travels, or that it stays on its device.
pub const USER_COLLECTIONS: &str = "user-collections";

/// Something of the contract a plugin can't do without where it uses it.
pub struct Feature {
    pub name: &'static str,
    /// What of a manifest declares it: a type's field (`Field.personal`),
    /// or one of its values (`ViewerOpen:session`).
    pub declared_by: &'static [&'static str],
    used: fn(&Manifest) -> bool,
}

/// Every one there is, all of them this build's server's.
pub const FEATURES: &[Feature] = &[
    Feature {
        name: PERSONAL,
        declared_by: &["Field.personal", "OfferedCapability.personal", "PluginReport.personal"],
        used: |m| {
            let fields = m.media_types.iter().flat_map(|t| &t.fields).chain(m.datasets.iter().flat_map(|d| &d.fields));
            fields.into_iter().any(|f| f.personal)
                || m.offers.iter().any(|o| o.personal)
                || m.reports.iter().any(|r| r.personal)
        },
    },
    Feature {
        name: SESSION_VIEWERS,
        declared_by: &["ViewerOpen:session"],
        used: |m| m.viewers.iter().any(|v| v.open == ViewerOpen::Session),
    },
    Feature {
        name: DEVICES,
        declared_by: &[
            "Manifest.on_devices",
            "OnDevices:always",
            "OnDevices:on_request",
            "OnDevices:on_request_for_shared_folders",
        ],
        used: |m| m.on_devices != OnDevices::No,
    },
    Feature { name: PROGRAMS, declared_by: &["Manifest.programs"], used: |m| !m.programs.is_empty() },
    Feature { name: FILE_SETS, declared_by: &["Manifest.file_sets"], used: |m| !m.file_sets.is_empty() },
    Feature { name: DATA_VERSION, declared_by: &["Manifest.data_version"], used: |m| m.data_version > 0 },
    Feature {
        name: USER_COLLECTIONS,
        declared_by: &[
            "Manifest.user_collections",
            "UserCollection.files",
            "UserCollection.kept",
            "UserCollection.on_conflict",
        ],
        used: |m| m.user_collections.iter().any(|c| *c != UserCollection::new(&c.collection).labelled(&c.label)),
    },
];

/// Every feature's name: what this build's server has.
pub fn names() -> Vec<String> {
    FEATURES.iter().map(|f| f.name.to_owned()).collect()
}

/// Whether this build's server has the feature `name`.
pub fn known(name: &str) -> bool {
    FEATURES.iter().any(|f| f.name == name)
}

/// Which of `required` a server that `has` the others lacks.
pub fn lacking(required: &[String], has: impl Fn(&str) -> bool) -> Vec<String> {
    required.iter().filter(|name| !has(name)).cloned().collect()
}

/// Why a server lacking `lacks` doesn't take the plugin `what`.
pub fn refusal(what: &str, lacks: &[String]) -> String {
    format!("{what} can't do without {}, which this server doesn't have: update palantarr first", lacks.join(", "))
}

impl Manifest {
    /// The features it uses, by what it declares.
    pub fn features_used(&self) -> impl Iterator<Item = &'static str> + '_ {
        FEATURES.iter().filter(|f| (f.used)(self)).map(|f| f.name)
    }

    /// With each feature it uses among those it requires: as the SDK serves
    /// it, so an author can't forget one.
    pub fn naming_features(mut self) -> Self {
        let unnamed: Vec<String> =
            self.features_used().filter(|used| !self.requires.iter().any(|r| r == used)).map(str::to_owned).collect();
        self.requires.extend(unnamed);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Dataset, Field, FieldKind, MediaType, OfferedCapability, Program, Viewer, ViewerVerb};

    fn named(m: Manifest) -> Vec<String> {
        m.naming_features().requires
    }

    #[test]
    fn a_manifest_names_each_feature_it_uses_once_whatever_its_author_said() {
        assert!(named(Manifest::default()).is_empty());
        let played = Field { personal: true, ..Field::new("plays", "Plays", FieldKind::Number) };
        let of_type = MediaType { fields: vec![played.clone()], ..MediaType::new("song", "Songs") };
        let of_rows =
            Dataset { id: "rows".into(), label: "Rows".into(), description: None, fields: vec![played], needs: None };
        for personal in [
            Manifest { media_types: vec![of_type], ..Default::default() },
            Manifest { datasets: vec![of_rows], ..Default::default() },
            Manifest {
                offers: vec![OfferedCapability { personal: true, ..OfferedCapability::new("suggest") }],
                ..Default::default()
            },
        ] {
            assert_eq!(named(personal), [PERSONAL]);
        }
        let session = Viewer::new("play", "Play", ViewerVerb::Launch, ["*/*"], ViewerOpen::Session);
        let all = Manifest {
            requires: vec!["something-newer".into(), PROGRAMS.into()],
            viewers: vec![session],
            programs: vec![Program::new("tool", "Fetches")],
            on_devices: OnDevices::Always,
            user_collections: vec![UserCollection::new("here").device_only(), UserCollection::new("everywhere")],
            ..Default::default()
        };
        assert_eq!(named(all), ["something-newer", PROGRAMS, SESSION_VIEWERS, DEVICES, USER_COLLECTIONS]);
    }

    #[test]
    fn a_server_without_one_says_which() {
        let required = [PERSONAL.to_owned(), "something-newer".to_owned()];
        assert_eq!(lacking(&required, known), ["something-newer"]);
        assert!(lacking(&names(), known).is_empty());
        let why = refusal("Songs 2.0", &lacking(&required, known));
        assert!(why.contains("Songs 2.0 can't do without something-newer"), "{why}");
    }
}
