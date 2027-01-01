//! A file a plugin serves: bytes in hand, or passed on from the host that
//! has it, which is asked again if it fails.

use std::time::{Duration, Instant};

use crate::{
    http::{HttpError, RequestBuilder, Response},
    plugin::PluginError,
};

/// How long a file read whole may take: a WebAssembly plugin can't stream.
const WHOLE_FILE_TIMEOUT: Duration = Duration::from_secs(60);

/// How much of a file is read at once where it's held, not passed on: a
/// WebAssembly plugin has 64 MiB for all it does. The server asks for the
/// rest.
const PART: u64 = 4 << 20;

/// The most held of a file whose host gives no part of one.
const WHOLE_MAX: u64 = 16 << 20;

/// How often a host is asked for a file before it's said to fail.
const TRIES: u32 = 3;

/// How long before a host that failed is asked again, longer each time.
const PAUSE: Duration = Duration::from_millis(500);

/// A host is asked again only this soon after it was first: whoever asked
/// for the file gets an answer while it still waits (the server, a minute).
const AGAIN_WITHIN: Duration = Duration::from_secs(15);

/// Bytes streamed by a plugin for a downloadable media asset (`GET /v1/asset/{asset_id}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetBytes {
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub filename: Option<String>,
    pub total_size: Option<u64>,
    pub content_range: Option<String>,
    pub etag: Option<String>,
}

impl AssetBytes {
    pub fn new(content_type: impl Into<String>, bytes: Vec<u8>) -> Self {
        let total_size = Some(bytes.len() as u64);
        AssetBytes {
            bytes,
            content_type: content_type.into(),
            filename: None,
            total_size,
            content_range: None,
            etag: None,
        }
    }
}

/// An asset's bytes as they come, for a file too big to hold: what
/// [`Plugin::asset_stream`] answers. The runtime sends each chunk on as it
/// arrives; an error ends the download.
#[cfg(feature = "plugin")]
pub struct AssetStream {
    pub content_type: String,
    pub filename: Option<String>,
    pub total_size: Option<u64>,
    pub content_range: Option<String>,
    pub etag: Option<String>,
    pub chunks: tokio::sync::mpsc::Receiver<Result<Vec<u8>, String>>,
}

#[cfg(feature = "plugin")]
impl AssetStream {
    /// Bytes already in hand, as one chunk.
    pub fn whole(a: AssetBytes) -> Self {
        let (tx, chunks) = tokio::sync::mpsc::channel(1);
        let _ = tx.try_send(Ok(a.bytes));
        AssetStream {
            content_type: a.content_type,
            filename: a.filename,
            total_size: a.total_size,
            content_range: a.content_range,
            etag: a.etag,
            chunks,
        }
    }
}

#[cfg(feature = "plugin")]
impl Default for AssetStream {
    /// Nothing to send.
    fn default() -> Self {
        let (_, chunks) = tokio::sync::mpsc::channel(1);
        AssetStream {
            content_type: "application/octet-stream".into(),
            filename: None,
            total_size: None,
            content_range: None,
            etag: None,
            chunks,
        }
    }
}

/// What a plugin serves for an asset: an answer it has in hand, or a
/// request that fetches it (from the service it fronts, say). It's then
/// read whole ([`AssetSource::bytes`]) or passed on as it comes
/// ([`AssetSource::stream`], native).
pub enum AssetSource {
    Ready(AssetBytes),
    /// The request, and the content type to say if the answer doesn't.
    Fetch {
        request: RequestBuilder,
        content_type: String,
    },
}

impl AssetSource {
    /// `request`, asking for only `range` when there is one; `content_type`
    /// unless the answer says.
    pub fn fetch(request: RequestBuilder, range: Option<&str>, content_type: &str) -> Self {
        let request = match range {
            Some(r) => request.header("Range", r),
            None => request,
        };
        AssetSource::Fetch { request, content_type: content_type.into() }
    }

    /// `value`, as a JSON document.
    pub fn json(value: &impl serde::Serialize) -> Result<Self, PluginError> {
        let bytes = serde_json::to_vec_pretty(value).map_err(PluginError::upstream)?;
        Ok(AssetSource::Ready(AssetBytes::new("application/json", bytes)))
    }

    /// The asset, held: a file past [`PART`] is its first part, or the
    /// asked range's, its `content_range` saying which.
    pub async fn bytes(self) -> Result<AssetBytes, PluginError> {
        let (request, fallback) = match self {
            AssetSource::Ready(a) => return Ok(a),
            AssetSource::Fetch { request, content_type } => (request, content_type),
        };
        let request = request.timeout(WHOLE_FILE_TIMEOUT).max_bytes(WHOLE_MAX);
        let whole = request.header_value("range").is_none();
        let part = held_part(request.header_value("range"));
        let resp = asked(&request, |request| async {
            let Some(part) = &part else { return request.send().await };
            let first = request.clone().with_header("range", part).send().await?;
            // An empty file has no first part.
            if whole && first.status() == 416 { request.send().await } else { Ok(first) }
        })
        .await?;
        let content_type = resp.header("content-type").map(str::to_owned).unwrap_or(fallback);
        let content_range = resp.header("content-range").map(str::to_owned);
        let etag = resp.header("etag").map(str::to_owned);
        let bytes = resp.into_bytes();
        // Asked for whole, and all of it came in the first part.
        let all = format!("/{}", bytes.len());
        let content_range = content_range.filter(|r| !(whole && r.ends_with(&all)));
        let total_size = Some(bytes.len() as u64);
        Ok(AssetBytes { bytes, content_type, filename: None, total_size, content_range, etag })
    }

    /// The asset as it comes: the service's answer passed on chunk by chunk,
    /// however large, ended only by a stall.
    #[cfg(feature = "plugin")]
    pub async fn stream(self) -> Result<AssetStream, PluginError> {
        let (request, fallback) = match self {
            AssetSource::Ready(a) => return Ok(AssetStream::whole(a)),
            AssetSource::Fetch { request, content_type } => (request, content_type),
        };
        let resp = asked(&request, RequestBuilder::send_streaming).await?;
        let content_range = resp.header("content-range").map(str::to_owned);
        Ok(AssetStream {
            content_type: resp.header("content-type").map(str::to_owned).unwrap_or(fallback),
            filename: None,
            total_size: resp.header("content-length").and_then(|l| l.parse().ok()).filter(|_| content_range.is_none()),
            etag: resp.header("etag").map(str::to_owned),
            content_range,
            chunks: resp.into_chunks(),
        })
    }
}

/// The `Range` to ask for where only [`PART`] of `range` is held: none to
/// ask as it is, a file's end or a range not understood.
fn held_part(range: Option<&str>) -> Option<String> {
    let (first, last) = range.unwrap_or("bytes=0-").trim().strip_prefix("bytes=")?.split_once('-')?;
    let first: u64 = first.trim().parse().ok()?;
    let most = first.saturating_add(PART - 1);
    let last = if last.trim().is_empty() { most } else { last.trim().parse::<u64>().ok()?.min(most) };
    Some(format!("bytes={first}-{last}"))
}

/// What a host answered, whole or as it comes.
trait Answered: Sized {
    fn status(&self) -> u16;
    /// It, if it's a success; else the failure of `host`.
    fn answered(self, host: &str) -> Result<Self, PluginError>;
}

impl Answered for Response {
    fn status(&self) -> u16 {
        self.status()
    }

    fn answered(self, host: &str) -> Result<Self, PluginError> {
        self.answered(host)
    }
}

#[cfg(feature = "plugin")]
impl Answered for crate::http::StreamingResponse {
    fn status(&self) -> u16 {
        self.status()
    }

    fn answered(self, host: &str) -> Result<Self, PluginError> {
        self.answered(host)
    }
}

/// The answer to `request`, `send`ing it again when its host doesn't answer
/// or fails; the last failure names the host.
async fn asked<A: Answered, F: Future<Output = Result<A, HttpError>>>(
    request: &RequestBuilder,
    send: impl Fn(RequestBuilder) -> F,
) -> Result<A, PluginError> {
    let (host, started) = (request.host(), Instant::now());
    let mut tried = 1;
    loop {
        let sent = send(request.clone()).await;
        let passing = match &sent {
            Ok(answer) => matches!(answer.status(), 408 | 500 | 502..=504),
            Err(e) => !e.is_refused(),
        };
        let failed = match sent.map_err(|e| e.failed(&host)).and_then(|answer| answer.answered(&host)) {
            Ok(answer) => return Ok(answer),
            Err(failed) => failed,
        };
        if !passing || tried == TRIES || started.elapsed() > AGAIN_WITHIN {
            return Err(failed);
        }
        crate::log::warn!(host = host, error = failed; "a file's host failed, and is asked again");
        crate::runtime::sleep(PAUSE * tried).await;
        tried += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_json_asset_is_ready_and_says_so() {
        let AssetSource::Ready(a) = AssetSource::json(&serde_json::json!({ "id": 1 })).unwrap() else {
            panic!("built here");
        };
        assert_eq!(a.content_type, "application/json");
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&a.bytes).unwrap()["id"], 1);
    }
}
