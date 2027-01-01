//! A file as its plugin serves it, read to its end: a plugin that holds no
//! more than a part of one at once (a WebAssembly one) answers a request
//! for the whole of it with the first part, and is asked for the rest.

use std::{io, sync::Arc, time::Duration};

use axum::{
    body::Bytes,
    http::{HeaderMap, HeaderValue, StatusCode, header},
};
use futures::{Stream, stream};
use palantarr_sdk::API_VERSION;

use super::{encode_path_segments, next_chunk};
use crate::{auth::User, body::CallFailed, grants::Grants, media::Who, registry::Plugin};

/// How long a plugin has to start answering for a file.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);

/// Whose file it is, and for whom it's asked.
pub(super) struct Source {
    pub http: reqwest::Client,
    pub grants: Grants,
    pub user: User,
    pub plugin: Arc<Plugin>,
    pub asset_id: String,
}

impl Source {
    /// Asks for the file (`range` of it), failing if the plugin doesn't
    /// answer within `RESPONSE_TIMEOUT`. Each request has a grant of its
    /// own: a long file's last part may come after its first's has ended.
    async fn ask(&self, range: Option<&HeaderValue>) -> Result<reqwest::Response, String> {
        let url = encode_path_segments(&self.plugin.url, &[API_VERSION, "asset", &self.asset_id])?;
        let who = Who { http: &self.http, user: &self.user, grants: &self.grants };
        let mut req = who.stream_to(reqwest::Method::GET, &self.plugin, &url);
        if let Some(range) = range {
            req = req.header(header::RANGE, range);
        }
        match tokio::time::timeout(RESPONSE_TIMEOUT, req.send()).await {
            Ok(r) => r.map_err(crate::body::unanswered),
            Err(_) => Err(format!("no answer in {}s", RESPONSE_TIMEOUT.as_secs())),
        }
    }
}

/// The bytes a part is, of how many: `bytes 0-9/36`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Part {
    start: u64,
    end: u64,
    total: u64,
}

impl Part {
    fn of(r: &reqwest::Response) -> Option<Self> {
        if r.status() != StatusCode::PARTIAL_CONTENT {
            return None;
        }
        Self::parse(r.headers().get(header::CONTENT_RANGE)?.to_str().ok()?)
    }

    fn parse(content_range: &str) -> Option<Self> {
        let (bytes, total) = content_range.trim().strip_prefix("bytes ")?.split_once('/')?;
        let (start, end) = bytes.split_once('-')?;
        let part = Part { start: start.parse().ok()?, end: end.parse().ok()?, total: total.parse().ok()? };
        (part.start <= part.end && part.end < part.total).then_some(part)
    }
}

/// A plugin's answer for a file, its bytes to come.
pub(super) struct PluginFile {
    source: Source,
    answer: reqwest::Response,
    /// The part being read, when the whole file was asked for and it's
    /// coming in parts.
    part: Option<Part>,
}

impl PluginFile {
    /// `source`'s file, or `range` of it: that's answered as the plugin
    /// does, a shorter one than asked included.
    pub async fn open(source: Source, range: Option<&HeaderValue>) -> Result<Self, String> {
        let answer = source.ask(range).await?;
        let part = if range.is_none() { Part::of(&answer).filter(|p| p.start == 0) } else { None };
        Ok(PluginFile { source, answer, part })
    }

    /// The answer's status: a whole file's, however it comes.
    pub fn status(&self) -> StatusCode {
        if self.part.is_some() { StatusCode::OK } else { self.answer.status() }
    }

    /// Why the plugin gave no file, when its answer isn't a success.
    pub async fn refusal(self) -> CallFailed {
        crate::body::refusal(self.answer).await
    }

    /// What the plugin said of the file: its type and tag, and its length
    /// and range, a whole file's when it comes in parts.
    pub fn headers(&self) -> HeaderMap {
        let mut headers = self.answer.headers().clone();
        if let Some(part) = self.part {
            headers.remove(header::CONTENT_RANGE);
            headers.insert(header::CONTENT_LENGTH, part.total.into());
        }
        headers
    }

    /// The file's bytes as they come, to its end or the first failure.
    pub fn into_stream(self) -> impl Stream<Item = io::Result<Bytes>> + Send {
        stream::unfold(Some(self), |file| async move {
            let mut file = file?;
            match file.next_chunk().await {
                Ok(Some(chunk)) => Some((Ok(chunk), Some(file))),
                Ok(None) => None,
                Err(e) => Some((Err(io::Error::other(e)), None)),
            }
        })
    }

    /// The file's next bytes, none at its end.
    pub async fn next_chunk(&mut self) -> Result<Option<Bytes>, String> {
        loop {
            if let Some(chunk) = next_chunk(&mut self.answer).await? {
                return Ok(Some(chunk));
            }
            match self.part {
                Some(part) if part.end + 1 < part.total => self.go_on(part).await?,
                _ => return Ok(None),
            }
        }
    }

    /// Asks for what comes after `read`, of the same file.
    async fn go_on(&mut self, read: Part) -> Result<(), String> {
        let from = read.end + 1;
        let range = HeaderValue::try_from(format!("bytes={from}-")).map_err(|e| e.to_string())?;
        let answer = self.source.ask(Some(&range)).await?;
        let Some(next) = Part::of(&answer).filter(|p| p.start == from) else {
            let said = if answer.status().is_success() {
                format!("HTTP {}", answer.status())
            } else {
                crate::body::refusal(answer).await.to_string()
            };
            return Err(format!("asked for the file from byte {from}, it answered {said}"));
        };
        let tag = |r: &reqwest::Response| r.headers().get(header::ETAG).cloned();
        if next.total != read.total || tag(&answer) != tag(&self.answer) {
            return Err("the file changed while it was read".into());
        }
        self.answer = answer;
        self.part = Some(next);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_read_from_its_range() {
        assert_eq!(Part::parse("bytes 0-9/36"), Some(Part { start: 0, end: 9, total: 36 }));
        for not in ["bytes */36", "bytes 0-9/*", "bytes 9-0/36", "bytes 0-36/36", "items 0-9/36", ""] {
            assert_eq!(Part::parse(not), None, "{not}");
        }
    }
}
