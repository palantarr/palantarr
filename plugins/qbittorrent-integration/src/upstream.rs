//! qBittorrent's answers, as the plugin reads them.

use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub(crate) struct TransferInfo {
    #[serde(default)]
    pub(crate) dl_info_speed: i64,
    #[serde(default)]
    pub(crate) up_info_speed: i64,
    #[serde(default)]
    pub(crate) connection_status: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Torrent {
    pub(crate) hash: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) progress: f64,
    #[serde(default)]
    pub(crate) dlspeed: i64,
    #[serde(default)]
    pub(crate) upspeed: i64,
    #[serde(default)]
    pub(crate) eta: i64,
    #[serde(default)]
    pub(crate) state: String,
    #[serde(default)]
    pub(crate) size: i64,
    #[serde(default)]
    pub(crate) amount_left: i64,
    #[serde(default)]
    pub(crate) ratio: f64,
    /// The ratio it's seeded to, its own limit or the global one; -1, none.
    #[serde(default = "unlimited_ratio")]
    pub(crate) max_ratio: f64,
    /// Seconds it has seeded.
    #[serde(default)]
    pub(crate) seeding_time: i64,
    /// The minutes it's seeded for, its own limit or the global one; -1, none.
    #[serde(default = "unlimited")]
    pub(crate) max_seeding_time: i64,
    #[serde(default)]
    pub(crate) category: String,
    #[serde(default)]
    pub(crate) save_path: String,
    #[serde(default)]
    pub(crate) content_path: String,
    #[serde(default)]
    pub(crate) added_on: i64,
    #[serde(default)]
    pub(crate) last_activity: i64,
    #[serde(default)]
    pub(crate) completion_on: i64,
    /// Comma-separated.
    #[serde(default)]
    pub(crate) tags: String,
}

fn unlimited_ratio() -> f64 {
    -1.0
}

fn unlimited() -> i64 {
    -1
}
