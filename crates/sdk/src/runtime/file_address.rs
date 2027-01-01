//! An item's file read through the server ([`FileReader`]), and at an
//! address on this machine, for a program that opens one and can't ask the
//! server ([`FileAddress`]).

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};

use super::{Acting, Host, HostError, sessions::id};
use crate::{FromPlugin, ItemRef, MediaAsset, http::byte_range, plugin::PluginError};

/// The first part of a file asked of the server for one request, and the
/// largest: each is twice the last, so a program that seeks about reads
/// little it doesn't want.
const FIRST: u64 = 256 << 10;
const LARGEST: u64 = 4 << 20;

/// How often a part is asked for before the program's connection is cut,
/// and how long after the first; twice as long after each.
const TRIES: u32 = 4;
const AGAIN_AFTER: Duration = Duration::from_millis(250);

/// One file of an item, read through the server as a program asks for it,
/// at an `http` address only this machine reaches and no one could guess,
/// until it's dropped. Ranges are served, so a program seeks in it.
///
/// A part that doesn't come is asked for again; after a few times the
/// connection is cut short of the length it said, which a program takes as
/// a failed read, never as the file's end.
pub struct FileAddress {
    url: String,
    size: u64,
    serving: tokio::task::JoinHandle<()>,
}

/// One file of an item, read through the server a part at a time, for as
/// long as whom it's read for may.
pub struct FileReader {
    host: Host,
    acting: Acting,
    item: FromPlugin<ItemRef>,
    asset: MediaAsset,
    size: u64,
}

impl FileAddress {
    /// Serves `item`'s file `asset`, one of [`Host::item_files`], as
    /// `acting` may read it: an error at once if it can't be read.
    pub async fn serve(
        host: Host,
        acting: Acting,
        item: FromPlugin<ItemRef>,
        asset: MediaAsset,
    ) -> Result<Self, PluginError> {
        let reading = FileReader::open(host, acting, item, asset).await?;
        let (size, asset) = (reading.size, &reading.asset);
        let failed = |e: std::io::Error| PluginError::Upstream(format!("an address for {}: {e}", asset.filename));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(failed)?;
        let at = listener.local_addr().map_err(failed)?;
        let path = format!("/{}/{}", id()?, crate::http::encode_component(&asset.filename));
        let url = format!("http://{at}{path}");
        // Matched by hand: a name may hold what a route's pattern means.
        let reading = Arc::new(reading);
        let router = Router::new().fallback(get(
            move |uri: axum::http::Uri, State(s): State<Arc<FileReader>>, h: HeaderMap| async move {
                if uri.path() == path { file(s, &h) } else { StatusCode::NOT_FOUND.into_response() }
            },
        ));
        let router = router.with_state(reading);
        let serving = tokio::spawn(async move {
            if let Err(e) = axum::serve(listener, router).await {
                tracing::warn!(error = %e, "a file's address is served no more");
            }
        });
        Ok(FileAddress { url, size, serving })
    }

    /// What the program opens; its last part is the file's name.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// How long the file is.
    pub fn size(&self) -> u64 {
        self.size
    }
}

impl Drop for FileAddress {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

fn file(s: Arc<FileReader>, headers: &HeaderMap) -> Response {
    let asked = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let Ok(range) = byte_range(asked, s.size) else {
        return (StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{}", s.size))])
            .into_response();
    };
    let (from, end) = range.map_or((0, s.size), |(first, last)| (first, last + 1));
    let mut answer = Response::builder()
        .status(if range.is_some() { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK })
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, &s.asset.content_type)
        .header(header::CONTENT_LENGTH, end - from);
    if range.is_some() {
        answer = answer.header(header::CONTENT_RANGE, format!("bytes {from}-{}/{}", end - 1, s.size));
    }
    let parts = futures::stream::try_unfold((s, from, FIRST), move |(s, at, len)| async move {
        if at >= end {
            return Ok::<_, HostError>(None);
        }
        let part = s.read(at, len.min(end - at)).await?;
        let next = at + part.len() as u64;
        Ok(Some((part, (s, next, (len * 2).min(LARGEST)))))
    });
    answer.body(Body::from_stream(parts)).unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

impl FileReader {
    /// `item`'s file `asset`, one of [`Host::item_files`], as `acting` may
    /// read it: an error at once if it can't be read.
    pub async fn open(
        host: Host,
        acting: Acting,
        item: FromPlugin<ItemRef>,
        asset: MediaAsset,
    ) -> Result<Self, PluginError> {
        let size = acting.run(host.item_file(None, &item, &asset.id, 0, 1)).await?.size;
        Ok(FileReader { host, acting, item, asset, size })
    }

    /// How long the file is.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// `len` bytes from `at` (a few MiB at most), fewer only at the file's
    /// end; asked for again when they don't come, unless they never will.
    pub async fn read(&self, at: u64, len: u64) -> Result<Vec<u8>, HostError> {
        let mut wait = AGAIN_AFTER;
        for tried in 1.. {
            let read = self.acting.run(self.host.item_file(None, &self.item, &self.asset.id, at, len)).await;
            match read {
                Ok(part) if part.size == self.size => return Ok(part.bytes),
                Ok(_) => return Err(HostError::Server(format!("{} is another file now", self.asset.filename))),
                Err(e) if tried == TRIES || !matches!(e, HostError::Server(_)) => {
                    tracing::warn!(file = %self.asset.filename, at, error = %e, "a program's read of a file failed");
                    return Err(e);
                }
                Err(_) => tokio::time::sleep(wait).await,
            }
            wait *= 2;
        }
        unreachable!("the last try returns")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AssetRole, testing::FakeServer};

    struct Opened {
        server: FakeServer,
        file: FileAddress,
        bytes: Vec<u8>,
    }

    async fn opened() -> Opened {
        let server = FakeServer::start().await;
        let item = FromPlugin { plugin: "shelf".into(), item: ItemRef::new("tape", "t/1") };
        let bytes: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        let asset = MediaAsset::new("f:1", AssetRole::Primary, "a tape {1}.iso", "application/x-tape");
        server.hold_files(item.clone(), vec![asset.clone()], &[&bytes]);
        let file = FileAddress::serve(server.host(), server.acting_for("ada"), item, asset).await.unwrap();
        Opened { server, file, bytes }
    }

    async fn ask(url: &str, range: Option<&str>) -> reqwest::Response {
        let ask = reqwest::Client::new().get(url);
        range.map_or(ask.try_clone().unwrap(), |r| ask.header("range", r)).send().await.unwrap()
    }

    #[tokio::test]
    async fn a_program_reads_a_file_whole_or_from_anywhere_in_it() {
        let o = opened().await;
        assert!(o.file.url().starts_with("http://127.0.0.1:") && o.file.url().ends_with("/a%20tape%20%7B1%7D.iso"));
        let whole = ask(o.file.url(), None).await;
        assert_eq!((whole.status().as_u16(), whole.content_length()), (200, Some(700_000)));
        assert_eq!(whole.bytes().await.unwrap(), o.bytes);
        let end = ask(o.file.url(), Some("bytes=699998-")).await;
        assert_eq!(end.headers()["content-range"], "bytes 699998-699999/700000");
        assert_eq!((end.status().as_u16(), end.bytes().await.unwrap().to_vec()), (206, o.bytes[699_998..].to_vec()));
        assert_eq!(ask(o.file.url(), Some("bytes=700000-")).await.status(), 416);
        let guessed = o.file.url().replace('a', "b");
        assert_eq!(ask(&guessed, None).await.status(), 404);
    }

    #[tokio::test]
    async fn a_source_that_stops_cuts_the_read_short_and_a_dropped_address_is_gone() {
        let o = opened().await;
        o.server.kept_parts_left(Some(1));
        let cut = ask(o.file.url(), None).await;
        assert_eq!(cut.content_length(), Some(700_000));
        assert!(cut.bytes().await.is_err(), "an error, not a short file");
        o.server.kept_parts_left(None);
        assert_eq!(ask(o.file.url(), None).await.bytes().await.unwrap(), o.bytes, "and it can be read again");
        let url = o.file.url().to_owned();
        drop(o.file);
        tokio::task::yield_now().await;
        assert!(reqwest::get(url).await.is_err());
    }
}
