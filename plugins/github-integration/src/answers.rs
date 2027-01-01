//! What GitHub's REST API answers, as far as it's read here.

use chrono::{DateTime, Utc};
use palantarr_sdk::{http::Response, runtime::PluginError};
use serde::Deserialize;

/// A release of a repository.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Published {
    pub tag_name: String,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// A file of a release.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub browser_download_url: String,
}

/// `/rate_limit`: how many more requests it answers.
#[derive(Debug, Deserialize)]
pub struct Limits {
    pub rate: Rate,
}

#[derive(Debug, Deserialize)]
pub struct Rate {
    pub limit: u64,
    pub remaining: u64,
}

/// `resp`, if it's a success. A spent limit is one whatever its status
/// (GitHub answers 403 as often as 429), until when it says it's renewed.
pub fn answered(resp: Response) -> Result<Response, PluginError> {
    if matches!(resp.status(), 403 | 429) && resp.header("x-ratelimit-remaining") == Some("0") {
        let renewed = resp
            .header("x-ratelimit-reset")
            .and_then(|at| at.trim().parse().ok())
            .and_then(|at| DateTime::<Utc>::from_timestamp(at, 0));
        return Err(PluginError::limited("GitHub's request limit is spent (a token raises it)", renewed));
    }
    resp.answered("GitHub")
}
