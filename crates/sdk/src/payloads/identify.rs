//! `identify`: which title a file is, with the evidence for each candidate.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `identify`: what these files or releases are. Pure: it names, it doesn't
/// place (that's an import). Many items per call.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IdentifyRequest {
    pub items: Vec<IdentifyItem>,
}

/// One thing to identify, with what's known of it. Only its name is needed;
/// everything else is evidence.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IdentifyItem {
    /// The caller's, to match the answer to.
    pub key: String,
    /// A file or release name.
    pub name: String,
    /// Where it is, if it's a file the identifier can read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The media type its history says (the request behind its grab, a
    /// category, a library folder): strong evidence, not absolute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// Catalogue ids already known (an indexer's attributes, a sidecar), by
    /// scheme.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// The file's hashes, by [`file_hash`] algorithm.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hashes: BTreeMap<String, String>,
}

/// The `hashes` keys of an [`IdentifyItem`]: which algorithm a file's hash is by.
pub mod file_hash {
    /// Its size plus its first and last 64 KiB as little-endian 64-bit
    /// words, wrapping: 16 lowercase hex digits. Services key releases by it.
    pub const SIZE_ENDS_64K: &str = "size-ends-64k";
}

/// The answer to `identify`: one per item asked about.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Identified {
    pub items: Vec<IdentifiedItem>,
}

/// What one item may be, best first; none if it isn't the identifier's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IdentifiedItem {
    pub key: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<Candidate>,
}

/// One thing an item may be.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Candidate {
    pub media_type: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// By scheme; none for a title known only from its name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// The title's parts it is, by `ItemPart` id (an
    /// episode's `s1e2`, a season pack's `s1`); none, the whole title.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
    /// 0 to 100: how sure, from its evidence.
    pub confidence: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
}

/// One signal behind a [`Candidate`]: what it said, and whether it agreed.
/// One that disagrees ("grabbed as a film, probes as an episode") is
/// reported, not dropped.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Evidence {
    /// Such as `name`, `media_type`, `nfo` or `duration`.
    pub signal: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    pub agrees: bool,
}

/// The answer to `identify.hints`: what an outside service (a release
/// database by name, say) knows of the items asked, an [`IdentifyRequest`].
/// A manager weighs each hint into its candidates; an item the service
/// doesn't know has none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IdentifyHints {
    pub items: Vec<IdentifyHint>,
}

/// What a service knows of one item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IdentifyHint {
    /// The item's, as asked.
    pub key: String,
    /// By scheme.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// What said so, such as the release it's listed as.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// A case in an identifier's corpus: these facts, this claim. A case with
/// no claim says the item isn't the identifier's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IdentifyCase {
    pub case: String,
    pub facts: IdentifyItem,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<IdentifyClaim>,
}

impl IdentifyCase {
    /// Whether `answer` holds to the claim, or what it got wrong.
    pub fn check(&self, answer: &IdentifiedItem) -> Result<(), String> {
        let best = answer.candidates.first();
        let (Some(claim), Some(best)) = (&self.claim, best) else {
            return match (&self.claim, best) {
                (None, None) => Ok(()),
                (None, Some(c)) => Err(format!("{}: claimed as {} {:?}, not its", self.case, c.media_type, c.title)),
                _ => Err(format!("{}: no candidate", self.case)),
            };
        };
        let mut wrong = Vec::new();
        if best.media_type != claim.media_type {
            wrong.push(format!("media type {:?}, not {:?}", best.media_type, claim.media_type));
        }
        if best.title != claim.title {
            wrong.push(format!("title {:?}, not {:?}", best.title, claim.title));
        }
        if best.year != claim.year {
            wrong.push(format!("year {:?}, not {:?}", best.year, claim.year));
        }
        for (scheme, id) in &claim.external_ids {
            if best.external_ids.get(scheme) != Some(id) {
                wrong.push(format!("{scheme} {:?}, not {id:?}", best.external_ids.get(scheme)));
            }
        }
        if best.parts != claim.parts {
            wrong.push(format!("parts {:?}, not {:?}", best.parts, claim.parts));
        }
        if best.confidence < claim.min_confidence {
            wrong.push(format!("confidence {}, under {}", best.confidence, claim.min_confidence));
        }
        if wrong.is_empty() { Ok(()) } else { Err(format!("{}: {}", self.case, wrong.join("; "))) }
    }
}

/// What a case's best candidate must say. Its ids must be among the
/// candidate's, which may know more.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IdentifyClaim {
    pub media_type: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
    #[serde(default)]
    pub min_confidence: u8,
}
