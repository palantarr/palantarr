//! What an *arr queue entry and history event mean, the same in each *arr.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use palantarr_sdk::{Download, HistoryEntry};
use serde::Deserialize;
use serde_json::Value;

/// A queue entry: what every *arr says of it the same way. Each *arr's
/// own entry adds what the download is of (`movie`, `series`, ...).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueRecord {
    pub id: i64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub tracked_download_status: Option<String>,
    #[serde(default)]
    pub tracked_download_state: Option<String>,
    #[serde(default)]
    pub status_messages: Vec<StatusMessage>,
    #[serde(default)]
    pub error_message: Option<String>,
    #[serde(default)]
    pub size: f64,
    #[serde(default)]
    pub sizeleft: f64,
    #[serde(default)]
    pub timeleft: Option<String>,
    #[serde(default)]
    pub protocol: Option<String>,
    #[serde(default)]
    pub download_client: Option<String>,
    /// The client's own id for it.
    #[serde(default)]
    pub download_id: Option<String>,
}

impl QueueRecord {
    /// As the `queue` capability tells it: a download of `media_type`,
    /// titled its own title, else the first of `of` (what it's of) given.
    pub fn download(&self, media_type: &str, of: &[Option<&str>]) -> Download {
        let error = queue_error(self.error_message.as_deref(), &self.status_messages);
        let status = queue_status(
            self.tracked_download_state.as_deref(),
            self.tracked_download_status.as_deref(),
            self.status.as_deref(),
            error.as_deref(),
        );
        let size = self.size.max(0.0);
        let left = self.sizeleft.max(0.0);
        let progress = if size > 0.0 {
            ((size - left).clamp(0.0, size) / size * 1000.0).round() / 10.0
        } else if matches!(status, "completed" | "importing") {
            100.0
        } else {
            0.0
        };
        let given = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
        Download {
            id: self.id.to_string(),
            title: std::iter::once(self.title.as_deref())
                .chain(of.iter().copied())
                .find_map(given)
                .unwrap_or_else(|| "Untitled".into()),
            media_type: Some(media_type.to_owned()),
            status: status.into(),
            progress,
            size_bytes: (size > 0.0).then_some(size.round() as u64),
            remaining_bytes: (size > 0.0).then_some(left.round() as u64),
            eta_secs: eta_secs(self.timeleft.as_deref()).and_then(|s| u64::try_from(s).ok()),
            protocol: given(self.protocol.as_deref()).map(|p| p.to_ascii_lowercase()),
            client: given(self.download_client.as_deref()),
            external_ids: Download::shared_ids(
                &self.protocol.as_deref().unwrap_or_default().trim().to_ascii_lowercase(),
                self.download_id.as_deref().unwrap_or_default(),
            ),
            error,
            ..Default::default()
        }
    }
}

/// One of a queue entry's `statusMessages`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct StatusMessage {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub messages: Vec<String>,
}

/// A history record: what every *arr says of it the same way. Each *arr's
/// own record adds what it's of (`movie`, `series`, ...).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRecord {
    pub id: i64,
    #[serde(default)]
    pub source_title: Option<String>,
    #[serde(default)]
    pub event_type: String,
    #[serde(default)]
    pub date: Option<DateTime<Utc>>,
    #[serde(default)]
    pub quality: Option<QualityOf>,
    #[serde(default)]
    pub data: BTreeMap<String, Value>,
}

/// A record's `quality`: `{ "quality": { "name": ... } }`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct QualityOf {
    #[serde(default)]
    pub quality: Option<QualityName>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct QualityName {
    #[serde(default)]
    pub name: String,
}

impl HistoryRecord {
    /// As the `history` capability tells it, if it's a kind it tells: of
    /// `media_type`, titled by its release, else the first of `of` given.
    pub fn entry(&self, media_type: &str, of: &[Option<&str>]) -> Option<HistoryEntry> {
        let event_type = history_event(&self.event_type)?;
        let given = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
        let details: Vec<&str> = ["message", "reason", "indexer", "downloadClient"]
            .iter()
            .filter_map(|k| self.data.get(*k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()))
            .collect();
        Some(HistoryEntry {
            id: self.id.to_string(),
            title: std::iter::once(self.source_title.as_deref())
                .chain(of.iter().copied())
                .find_map(given)
                .unwrap_or_else(|| "Untitled".into()),
            media_type: Some(media_type.to_owned()),
            event_type: event_type.into(),
            at: self.date?,
            quality: given(self.quality.as_ref().and_then(|q| q.quality.as_ref()).map(|q| q.name.as_str())),
            details: (!details.is_empty()).then(|| details.join(" · ")),
            disagrees: vec![],
        })
    }
}

/// A queue entry's errors in one line: its `errorMessage`, then each status
/// message's lines (or its title, if it has none new), each said once.
pub fn queue_error(error_message: Option<&str>, status_messages: &[StatusMessage]) -> Option<String> {
    let mut msgs: Vec<String> = Vec::new();
    if let Some(err) = error_message.map(str::trim).filter(|s| !s.is_empty()) {
        msgs.push(err.to_owned());
    }
    for sm in status_messages {
        let mut added = false;
        for m in &sm.messages {
            let t = m.trim();
            if !t.is_empty() && !msgs.iter().any(|x| x == t) {
                msgs.push(t.to_owned());
                added = true;
            }
        }
        if !added
            && let Some(title) = sm.title.as_deref().map(str::trim).filter(|s| !s.is_empty())
            && !msgs.iter().any(|x| x == title)
        {
            msgs.push(title.to_owned());
        }
    }
    (!msgs.is_empty()).then(|| msgs.join("; "))
}

/// A queue entry's status for the `queue` capability (`downloading`,
/// `queued`, `paused`, `stalled`, `importing`, `completed`, `failed`), from
/// its `trackedDownloadState`, `trackedDownloadStatus`, `status` and error.
pub fn queue_status(
    tracked_state: Option<&str>,
    tracked_status: Option<&str>,
    status: Option<&str>,
    error: Option<&str>,
) -> &'static str {
    let norm = |s: Option<&str>| s.unwrap_or("").trim().to_ascii_lowercase();
    let (state, tracked, status) = (norm(tracked_state), norm(tracked_status), norm(status));
    let mentions_stall = error.is_some_and(|e| e.to_ascii_lowercase().contains("stall"));

    match state.as_str() {
        "failed" | "failedpending" => return "failed",
        "importing" | "importpending" | "importblocked" => return "importing",
        "imported" => return "completed",
        _ => {}
    }
    match status.as_str() {
        "failed" => "failed",
        "paused" => "paused",
        "queued" | "delay" => "queued",
        "completed" => "completed",
        "warning" => {
            if tracked == "error" {
                "failed"
            } else {
                "stalled"
            }
        }
        "downloading" => {
            if mentions_stall {
                "stalled"
            } else if tracked == "error" {
                "failed"
            } else {
                "downloading"
            }
        }
        _ if tracked == "error" => "failed",
        _ if mentions_stall => "stalled",
        _ => "downloading",
    }
}

/// A queue entry's `timeleft` (`d.hh:mm:ss`, with optional fractions) in
/// seconds.
pub fn eta_secs(raw: Option<&str>) -> Option<i64> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    let (days, rest) = match s.split_once('.') {
        Some((d, r)) if !d.contains(':') => (d.parse::<i64>().ok()?, r),
        _ => (0, s),
    };
    let hms = rest.split('.').next()?;
    let mut parts = hms.split(':');
    let h = parts.next()?.parse::<i64>().ok()?;
    let m = parts.next()?.parse::<i64>().ok()?;
    let sec = parts.next()?.parse::<i64>().ok()?;
    if parts.next().is_some() || days < 0 || h < 0 || m < 0 || sec < 0 {
        return None;
    }
    Some(days * 86_400 + h * 3_600 + m * 60 + sec)
}

/// A history event's kind for the `history` capability (`grabbed`,
/// `imported`, `failed`, `deleted`), or none for the rest (renames and
/// the like).
pub fn history_event(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower == "grabbed" {
        Some("grabbed")
    } else if lower.ends_with("imported") {
        Some("imported")
    } else if lower.ends_with("failed") {
        Some("failed")
    } else if lower.ends_with("deleted") {
        Some("deleted")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queue_entry_is_a_download_titled_by_what_its_of_when_it_has_no_title() {
        let rec: QueueRecord = serde_json::from_value(serde_json::json!({
            "id": 7, "title": " ", "status": "downloading", "size": 1000.0, "sizeleft": 250.0,
            "timeleft": "00:01:05", "protocol": "Torrent", "downloadClient": "a-client",
            "downloadId": "0123456789ABCDEF0123456789ABCDEF01234567"
        }))
        .unwrap();
        let d = rec.download("film", &[None, Some("Orbit Line")]);
        assert_eq!((d.id.as_str(), d.title.as_str(), d.status.as_str()), ("7", "Orbit Line", "downloading"));
        assert_eq!((d.progress, d.size_bytes, d.remaining_bytes, d.eta_secs), (75.0, Some(1000), Some(250), Some(65)));
        assert_eq!((d.protocol.as_deref(), d.client.as_deref()), (Some("torrent"), Some("a-client")));
        assert_eq!(d.external_ids["btih"], "0123456789abcdef0123456789abcdef01234567", "as the client's own has it");
        assert!(!d.removable);
        assert_eq!(QueueRecord::default().download("film", &[]).title, "Untitled");
    }

    #[test]
    fn a_history_record_is_an_entry_if_its_a_kind_history_tells() {
        let rec: HistoryRecord = serde_json::from_value(serde_json::json!({
            "id": 3, "eventType": "downloadFolderImported", "date": "2026-12-02T09:00:00Z",
            "quality": { "quality": { "name": "Bluray-1080p" } },
            "data": { "indexer": "an-indexer", "downloadClient": "a-client", "other": "x" }
        }))
        .unwrap();
        let e = rec.entry("film", &[Some("Orbit Line")]).unwrap();
        assert_eq!((e.title.as_str(), e.event_type.as_str()), ("Orbit Line", "imported"));
        assert_eq!((e.quality.as_deref(), e.details.as_deref()), (Some("Bluray-1080p"), Some("an-indexer · a-client")));
        let renamed = HistoryRecord { event_type: "movieFileRenamed".into(), ..rec.clone() };
        assert!(renamed.entry("film", &[]).is_none());
        assert!(HistoryRecord { date: None, ..rec }.entry("film", &[]).is_none());
    }
}
