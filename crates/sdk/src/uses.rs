//! What a plugin is for, as the Plugins page says it and filters by, and the
//! shared services in words.
//!
//! A plugin declares its [`Use`]s in its manifest; what it offers implies
//! more ([`Manifest::uses`]): anything taking downloads is a downloader.

use serde::{Deserialize, Serialize};

use crate::{Manifest, service::*};

/// What a plugin is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Use {
    Manager,
    Downloader,
    Indexer,
    MediaServer,
    Source,
    Metadata,
    Requests,
    Notifications,
    Access,
    Views,
    Tools,
    /// One a newer SDK names.
    #[serde(other)]
    Unknown,
}

impl Use {
    /// Every use, in the order the Plugins page lists them.
    pub const ALL: [Use; 11] = [
        Use::Manager,
        Use::Downloader,
        Use::Indexer,
        Use::MediaServer,
        Use::Source,
        Use::Metadata,
        Use::Requests,
        Use::Notifications,
        Use::Access,
        Use::Views,
        Use::Tools,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Use::Manager => "Library manager",
            Use::Downloader => "Downloader",
            Use::Indexer => "Indexer",
            Use::MediaServer => "Media server",
            Use::Source => "Source",
            Use::Metadata => "Metadata",
            Use::Requests => "Requests",
            Use::Notifications => "Notifications",
            Use::Access => "Access control",
            Use::Views => "Views",
            Use::Tools => "Tools",
            Use::Unknown => "Other",
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            Use::Manager => "Finds, fetches and organises a kind of media",
            Use::Downloader => "Downloads what managers and requests send it",
            Use::Indexer => "Searches for releases to download",
            Use::MediaServer => "Plays, reads or serves what you have",
            Use::Source => "A catalogue of media to add from",
            Use::Metadata => "Details, artwork and subtitles for titles",
            Use::Requests => "Lets people ask for titles",
            Use::Notifications => "Tells people when things happen",
            Use::Access => "Decides who sees what",
            Use::Views => "Pages and dashboards across plugins",
            Use::Tools => "Administration and extras",
            Use::Unknown => "A use this version doesn't know",
        }
    }

    /// The service a plugin must offer to be this: only a downloader, an
    /// indexer and access control are defined by one.
    fn requires(self) -> Option<&'static str> {
        match self {
            Use::Downloader => Some(DOWNLOAD_SUBMIT),
            Use::Indexer => Some(INDEXER_SEARCH),
            Use::Access => Some(POLICY),
            _ => None,
        }
    }
}

/// The services plugins share: name, in words, and the use offering it
/// implies.
const SERVICES: &[(&str, &str, Option<Use>)] = &[
    (CALENDAR, "calendar", None),
    (LIBRARY, "library", None),
    (SEARCH, "search", None),
    (REQUEST, "takes requests", None),
    (REQUEST_PARTS, "takes requests for part of a title", None),
    (REQUESTED, "knows what people asked for", None),
    (LOOKUP, "looks titles up", None),
    (POLICY, "decides who sees what", Some(Use::Access)),
    (ARTWORK, "artwork", None),
    (ASSETS, "files to download", None),
    (DOWNLOAD_SUBMIT, "takes downloads", Some(Use::Downloader)),
    (DOWNLOAD_REMOVE, "removes downloads", None),
    (INDEXER_SEARCH, "searches indexers", Some(Use::Indexer)),
    (MEDIA_REMOVE, "removes titles", Some(Use::Manager)),
    (LIBRARY_IMPORT, "imports a library", Some(Use::Manager)),
    (DOWNLOAD_IMPORT, "imports downloads", Some(Use::Manager)),
    (DOWNLOAD_REVIEW, "reviews doubtful imports", None),
    (IDENTIFY, "identifies files", Some(Use::Manager)),
    (IDENTIFY_HINTS, "knows what files are", Some(Use::Metadata)),
    (FILE_TAGS, "says what kind of file each is", Some(Use::Tools)),
    (PROGRESS, "how far people got", Some(Use::MediaServer)),
    (PROGRESS_WRITE, "record how far people got", Some(Use::MediaServer)),
    (CATALOGUE_SEARCH, "catalogue search", Some(Use::Metadata)),
    (CATALOGUE_LOOKUP, "catalogue lookup", None),
    (CATALOGUE_TAGGED, "titles by tag", None),
    (CATALOGUE_EXPORT, "hands its library over", None),
    (SIDECAR_WRITE, "writes files beside titles", None),
    (DASHBOARD_TILES, "dashboard tiles", Some(Use::Views)),
    (QUEUE, "what's being fetched", None),
    (HISTORY, "activity history", None),
    (DISCOVER, "discover lists", None),
    (DISCOVER_PERSONAL, "discover lists from one account's history", None),
    (PROBLEM_REPORT, "takes problem reports", None),
    (KEPT_FILES, "what's kept offline, files included", None),
    (crate::LLM, "answers with a model", Some(Use::Tools)),
    (RELEASE_SCORE, "judges releases' quality", Some(Use::Tools)),
];

/// A service in words; one the SDK doesn't share, by its name.
pub fn service_label(name: &str) -> &str {
    SERVICES.iter().find(|s| s.0 == name).map_or(name, |s| s.1)
}

impl Manifest {
    /// What it's for: what it declares, then what its offers imply, once
    /// each.
    pub fn uses(&self) -> Vec<Use> {
        let implied = self.offers.iter().filter_map(|o| SERVICES.iter().find(|s| s.0 == o.capability)?.2);
        let mut out = Vec::new();
        for u in self.uses.iter().copied().chain(implied) {
            if !out.contains(&u) {
                out.push(u);
            }
        }
        out
    }

    /// Its declared uses that what it offers contradicts.
    pub(crate) fn use_problems(&self) -> Vec<String> {
        self.uses
            .iter()
            .filter_map(|u| {
                let missing = u.requires().is_some_and(|s| !self.offers(s));
                missing.then(|| match u.requires() {
                    Some(s) => format!("uses {:?} but doesn't offer {s}", u.label()),
                    None => format!("uses {:?} but isn't a policy", u.label()),
                })
            })
            .collect()
    }
}
