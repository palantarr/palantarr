//! The server's plugin API (plugin port) on the deployment: the Doctor, who
//! a plugin is acting for, and the users.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::MediaAsset;

/// Someone palantarr has seen, as a plugin with `manage_users` acting for
/// an admin sees them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UserEntry {
    pub id: String,
    pub name: String,
    pub group: String,
}

/// A group users can be in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GroupEntry {
    pub id: String,
    pub label: String,
}

/// `GET /api/v1/users` (plugin port): everyone, and the groups there are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UserList {
    pub users: Vec<UserEntry>,
    pub groups: Vec<GroupEntry>,
}

/// One line of `GET /api/v1/doctor` (plugin port), which answers NDJSON:
/// each check as it finishes, then how they stand together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum DoctorLine {
    Check(DoctorCheck),
    /// The last line.
    Done {
        /// `green`, `amber`, `red`, or `unknown` with no checks.
        health: String,
        /// When the checks ran (RFC 3339).
        checked_at: String,
    },
}

/// The Doctor's report: its lines (see [`DoctorLine`]) collected.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DoctorReport {
    /// `green`, `amber` or `red`.
    #[serde(default)]
    pub health: String,
    #[serde(default)]
    pub checks: Vec<DoctorCheck>,
    /// When the checks last ran (RFC 3339).
    #[serde(default)]
    pub checked_at: String,
}

impl FromIterator<DoctorLine> for DoctorReport {
    fn from_iter<I: IntoIterator<Item = DoctorLine>>(lines: I) -> Self {
        let mut report = DoctorReport::default();
        for line in lines {
            match line {
                DoctorLine::Check(c) => report.checks.push(c),
                DoctorLine::Done { health, checked_at } => (report.health, report.checked_at) = (health, checked_at),
            }
        }
        report
    }
}

/// One of the Doctor's checks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DoctorCheck {
    pub id: String,
    pub label: String,
    pub ok: bool,
    /// `warning` or `critical`.
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub message: String,
}

/// Who a plugin is acting for, as `GET /api/v1/me` (plugin port) says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Me {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// Their group now.
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub permissions: Vec<String>,
}

/// What a device's server keeps offline (`GET /api/v1/kept`, plugin
/// port): for a plugin whose need of
/// `service::KEPT_FILES` is approved, acting
/// for a user who may download media, here and on the server followed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct KeptOffline {
    /// Whether this server keeps anything: it follows one, with a data
    /// folder. If not, `items` being empty says nothing of what was kept.
    pub keeping: bool,
    /// Every item kept, by title.
    pub items: Vec<OfflineItem>,
}

/// One item kept offline, as a plugin reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OfflineItem {
    /// The plugin that has it on the server followed.
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    pub title: String,
    /// Its values for its media type's fields, by field id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, Value>,
    /// When this copy of it was kept: another once it's kept again.
    pub kept_at: DateTime<Utc>,
    /// Whether its files can be read now. One that's kept and can't be (a
    /// file is gone, its plugin runs on this device itself) is still kept.
    pub ready: bool,
    /// Its files, each with its `size_bytes` as kept.
    pub files: Vec<MediaAsset>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_doctors_lines_collect_into_its_report() {
        let lines = [
            r#"{"id":"a","label":"A","ok":true,"severity":"warning","message":"fine","can_fix":false}"#,
            r#"{"id":"b","label":"B","ok":false,"severity":"critical","message":"down"}"#,
            r#"{"health":"red","checked_at":"2026-12-01T00:00:00Z"}"#,
        ];
        let report: DoctorReport =
            lines.iter().map(|l| serde_json::from_str::<DoctorLine>(l).expect("a line")).collect();
        assert_eq!((report.health.as_str(), report.checked_at.as_str()), ("red", "2026-12-01T00:00:00Z"));
        let ids: Vec<(&str, bool)> = report.checks.iter().map(|c| (c.id.as_str(), c.ok)).collect();
        assert_eq!(ids, [("a", true), ("b", false)]);
    }
}
