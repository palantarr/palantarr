//! Reading what another service answers, never past a limit: a plugin, a
//! registry or a signature store can't make the server hold more than it
//! should.

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::body::Bytes;
use futures::{Stream, StreamExt as _, stream};
use palantarr_sdk::{ErrorBody, Failure, Why};
use serde::de::DeserializeOwned;
use tokio::sync::{
    mpsc::{self, error::SendTimeoutError},
    oneshot,
};

/// A plugin's answer: a report, a fill, a search. A merged
/// call's answers together, too (see [`Budget`]).
pub const PLUGIN_ANSWER_MAX: usize = 64 << 20;
/// A plugin's library, read a title at a time: what's kept of it has its own
/// bound (`media::LIBRARIES_MAX`).
pub const PLUGIN_LIBRARY_MAX: usize = 1 << 30;
/// A plugin's error: what it says of why it refused, told on as it is.
pub const PLUGIN_ERROR_MAX: usize = 8 << 10;
/// How long what a plugin says of why it refused is waited for, once it has.
const PLUGIN_ERROR_WAIT: Duration = Duration::from_secs(2);
/// A file a plugin serves to be shown (its UI's scripts and styles).
pub const PLUGIN_FILE_MAX: usize = 16 << 20;
/// A WebAssembly plugin's module.
pub const WASM_MAX: usize = 64 << 20;
/// An OCI manifest, index or token, or a signature's payload.
pub const OCI_DOCUMENT_MAX: usize = 4 << 20;
/// A plugin index.
pub const INDEX_MAX: usize = 4 << 20;
/// A published release's description (the update check).
pub const RELEASE_MAX: usize = 4 << 20;

/// How long whoever reads a file may take nothing of it before its source
/// is let go.
pub const UNREAD_MAX: Duration = Duration::from_secs(120);

/// Why another service didn't answer, without its address: that's for the
/// server's log, not for whoever is shown the error.
pub fn unanswered(e: reqwest::Error) -> String {
    e.without_url().to_string()
}

/// Why a plugin didn't answer a call: in words (`error`, for the log and a
/// failure's detail), and why as a failure says it, passed on from the
/// plugin's error answer unread past it, or the server's own (its time
/// running out).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallFailed {
    pub error: String,
    pub why: Why,
}

impl CallFailed {
    /// The call ran out of time: `error`.
    pub fn timed_out(error: impl Into<String>) -> Self {
        CallFailed { error: error.into(), why: Why::timed_out() }
    }

    /// The request got no answer: timed out, if that's why.
    pub fn unreached(e: reqwest::Error) -> Self {
        let why = if e.is_timeout() { Why::timed_out() } else { Why::default() };
        CallFailed { error: unanswered(e), why }
    }

    /// `plugin`'s failure, as a merged view reports it.
    pub fn of(self, plugin: impl Into<String>) -> Failure {
        Failure::because(plugin, self.error, self.why)
    }
}

impl From<String> for CallFailed {
    fn from(error: String) -> Self {
        CallFailed { error, why: Why::default() }
    }
}

impl std::fmt::Display for CallFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.error)
    }
}

/// What several answers read for one call may hold together (a merged
/// call's): each read takes what it reads from it.
#[derive(Clone)]
pub struct Budget {
    left: Arc<AtomicUsize>,
    max: usize,
}

impl Budget {
    pub fn new(max: usize) -> Self {
        Budget { left: Arc::new(AtomicUsize::new(max)), max }
    }

    /// Takes `n` bytes, if that many are left.
    fn take(&self, n: usize) -> bool {
        self.left.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| left.checked_sub(n)).is_ok()
    }
}

fn mib(n: usize) -> String {
    format!("{} MiB", n >> 20)
}

/// The response's body, refused once it passes `max` bytes (before reading,
/// if its length says so).
pub async fn read(resp: reqwest::Response, max: usize) -> Result<Vec<u8>, String> {
    read_within(resp, max, None).await
}

/// The same, refused too once the answers read within `budget` pass it.
pub async fn read_within(resp: reqwest::Response, max: usize, budget: Option<&Budget>) -> Result<Vec<u8>, String> {
    let over = || format!("answer over {}", mib(max));
    gather(resp, max as u64, None, over, |n| match budget {
        Some(b) if !b.take(n) => Err(format!("answers together over {}", mib(b.max))),
        _ => Ok(()),
    })
    .await
}

/// A file's body, of the `size` its server said: refused once it's larger,
/// if it ends before that, and once nothing comes for `stall`. `told` is
/// how much has come, as it does.
pub(crate) async fn read_sized(
    resp: reqwest::Response,
    size: u64,
    stall: Duration,
    mut told: impl FnMut(u64),
) -> Result<Vec<u8>, String> {
    let mut come = 0;
    let over = || "it's larger than the server said".to_owned();
    let whole = gather(resp, size, Some(stall), over, |n| {
        come += n as u64;
        told(come);
        Ok(())
    })
    .await?;
    if (whole.len() as u64) < size {
        return Err(format!("it ended after {} of its {size} bytes", whole.len()));
    }
    Ok(whole)
}

/// The response's next chunk, failing if none comes within `stall`.
pub(crate) async fn next_chunk(resp: &mut reqwest::Response, stall: Duration) -> Result<Option<Bytes>, String> {
    match tokio::time::timeout(stall, resp.chunk()).await {
        Ok(r) => r.map_err(unanswered),
        Err(_) => Err(format!("no data for {}s", stall.as_secs_f32())),
    }
}

/// `source`, sent on as it's read, and let go once its reader has taken
/// nothing for [`UNREAD_MAX`] or is gone: a reader that stalls without
/// going would keep its plugin, its file and its turn for good. It then
/// ends in an error: a reader still there asks for the rest.
pub(crate) fn taken<S, E>(source: S) -> impl Stream<Item = io::Result<Bytes>> + Send
where
    S: Stream<Item = Result<Bytes, E>> + Send + 'static,
    E: std::error::Error + Send + Sync + 'static,
{
    let (tx, rx) = mpsc::channel(1);
    let (told, untaken) = oneshot::channel();
    tokio::spawn(async move {
        let mut source = std::pin::pin!(source);
        loop {
            let next = tokio::select! {
                next = source.next() => next,
                () = tx.closed() => return,
            };
            let Some(next) = next else { return };
            match tx.send_timeout(next.map_err(io::Error::other), UNREAD_MAX).await {
                Ok(()) => {}
                Err(SendTimeoutError::Closed(_)) => return,
                Err(SendTimeoutError::Timeout(_)) => {
                    let why = format!("nothing was read for {}s", UNREAD_MAX.as_secs());
                    tracing::info!("a file's sending is ended: {why}");
                    let _ = told.send(io::Error::new(io::ErrorKind::TimedOut, why));
                    return;
                }
            }
        }
    });
    stream::unfold((rx, Some(untaken)), |(mut rx, mut untaken)| async move {
        if let Some(next) = rx.recv().await {
            return Some((next, (rx, untaken)));
        }
        let why = untaken.take()?.await.ok()?; // told: nothing went wrong, it's read to its end
        Some((Err(why), (rx, None)))
    })
}

/// The response's body, refused as `over` says past `max` bytes (before
/// reading, if its length says so), and as `took` does, told each chunk's
/// size before it's kept.
async fn gather(
    resp: reqwest::Response,
    max: u64,
    stall: Option<Duration>,
    over: impl Fn() -> String,
    mut took: impl FnMut(usize) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    pieces(resp, max, stall, over, |chunk| {
        took(chunk.len())?;
        out.extend_from_slice(chunk);
        Ok(())
    })
    .await?;
    Ok(out)
}

/// The response's body, each piece handed to `take` as it comes and not
/// kept here: refused as `over` says past `max` bytes (before reading, if
/// its length says so), and as `take` does.
async fn pieces(
    mut resp: reqwest::Response,
    max: u64,
    stall: Option<Duration>,
    over: impl Fn() -> String,
    mut take: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    if resp.content_length().is_some_and(|n| n > max) {
        return Err(over());
    }
    let mut come = 0;
    while let Some(chunk) = next_chunk(&mut resp, stall.unwrap_or(Duration::MAX)).await? {
        come += chunk.len() as u64;
        if come > max {
            return Err(over());
        }
        take(&chunk)?;
    }
    Ok(())
}

/// A plugin's answer up to `max` bytes, each piece handed to `take` as it
/// comes; or why not, as [`plugin_answer`] says it.
pub(crate) async fn plugin_answer_pieces(
    r: reqwest::Response,
    max: usize,
    take: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), CallFailed> {
    if !r.status().is_success() {
        return Err(refusal(r).await);
    }
    let over = || format!("answer over {}", mib(max));
    Ok(pieces(r, max as u64, None, over, take).await.map_err(|e| format!("unexpected answer: {e}"))?)
}

/// The response's body as JSON, read under `max`.
pub async fn json<T: DeserializeOwned>(resp: reqwest::Response, max: usize) -> Result<T, String> {
    serde_json::from_slice(&read(resp, max).await?).map_err(|e| e.to_string())
}

/// A plugin's answer, or why not, with its own message and why if it sent
/// them.
pub async fn plugin_answer<T: DeserializeOwned>(r: Result<reqwest::Response, reqwest::Error>) -> Result<T, CallFailed> {
    plugin_answer_within(r, None).await
}

/// The same, read within `budget`.
pub async fn plugin_answer_within<T: DeserializeOwned>(
    r: Result<reqwest::Response, reqwest::Error>,
    budget: Option<&Budget>,
) -> Result<T, CallFailed> {
    let r = r.map_err(CallFailed::unreached)?;
    if !r.status().is_success() {
        return Err(refusal(r).await);
    }
    let body = read_within(r, PLUGIN_ANSWER_MAX, budget).await.map_err(|e| format!("unexpected answer: {e}"))?;
    Ok(serde_json::from_slice(&body).map_err(|e| format!("unexpected answer: {e}"))?)
}

/// Why a plugin refused: its status, and its own message and why if it
/// sent them no longer than [`PLUGIN_ERROR_MAX`] (none is read past it),
/// within [`PLUGIN_ERROR_WAIT`].
pub async fn refusal(r: reqwest::Response) -> CallFailed {
    let status = r.status();
    let said = tokio::time::timeout(PLUGIN_ERROR_WAIT, json::<ErrorBody>(r, PLUGIN_ERROR_MAX)).await;
    let said = said.ok().and_then(Result::ok).unwrap_or_else(|| ErrorBody::new("")); // told: by its status
    let error = if said.error.is_empty() { format!("HTTP {status}") } else { format!("HTTP {status}: {}", said.error) };
    CallFailed { error, why: said.why }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn serve(len: usize, chunked: bool) -> String {
        let app = axum::Router::new().route(
            "/",
            axum::routing::get(move || async move {
                if chunked {
                    let chunks = (0..len / 1024).map(|_| Ok::<_, std::io::Error>(vec![b'x'; 1024]));
                    axum::body::Body::from_stream(futures::stream::iter(chunks))
                } else {
                    axum::body::Body::from(vec![b'x'; len])
                }
            }),
        );
        let url = format!("{}/", palantarr_sdk::testing::serve(app).await);
        url
    }

    /// Serves `status` with `{"error": <len x's>}`.
    async fn refusing(status: u16, len: usize) -> String {
        let body = serde_json::json!({ "error": "x".repeat(len) }).to_string();
        let status = axum::http::StatusCode::from_u16(status).unwrap();
        let app = axum::Router::new().route("/", axum::routing::get(move || async move { (status, body) }));
        format!("{}/", palantarr_sdk::testing::serve(app).await)
    }

    #[tokio::test]
    async fn an_error_is_told_only_as_long_as_an_error_may_be() {
        let http = reqwest::Client::new();
        let short = plugin_answer::<serde_json::Value>(http.get(refusing(500, 5).await).send().await).await;
        assert_eq!(short.unwrap_err().error, "HTTP 500 Internal Server Error: xxxxx");
        let long = plugin_answer::<serde_json::Value>(http.get(refusing(500, 1 << 20).await).send().await).await;
        assert_eq!(long.unwrap_err().error, "HTTP 500 Internal Server Error", "unread past its limit, and not told");
    }

    #[tokio::test]
    async fn an_error_that_never_ends_is_told_by_its_status() {
        let endless = || async {
            let body = axum::body::Body::from_stream(futures::stream::pending::<std::io::Result<Bytes>>());
            (axum::http::StatusCode::BAD_GATEWAY, body)
        };
        let app = axum::Router::new().route("/", axum::routing::get(endless));
        let url = format!("{}/", palantarr_sdk::testing::serve(app).await);
        let told = refusal(reqwest::get(url).await.unwrap());
        let told = palantarr_sdk::testing::comes("its status, not waiting for more", told).await;
        assert_eq!(told.error, "HTTP 502 Bad Gateway");
    }

    #[tokio::test]
    async fn answers_read_within_one_budget_share_it() {
        let http = reqwest::Client::new();
        for chunked in [false, true] {
            let budget = Budget::new(3 << 20);
            let url = serve(2 << 20, chunked).await;
            let first = read_within(http.get(&url).send().await.unwrap(), 4 << 20, Some(&budget)).await;
            assert_eq!(first.unwrap().len(), 2 << 20, "chunked={chunked}");
            let second = read_within(http.get(&url).send().await.unwrap(), 4 << 20, Some(&budget)).await;
            assert!(second.is_err_and(|e| e.contains("together over 3 MiB")), "chunked={chunked}");
        }
    }

    #[tokio::test]
    async fn an_answer_over_its_limit_is_refused() {
        let http = reqwest::Client::new();
        for chunked in [false, true] {
            let url = serve(2 << 20, chunked).await;
            let over = read(http.get(&url).send().await.unwrap(), 1 << 20).await;
            assert!(over.is_err_and(|e| e.contains("over 1 MiB")), "chunked={chunked}");
            let under = read(http.get(&url).send().await.unwrap(), 4 << 20).await.unwrap();
            assert_eq!(under.len(), 2 << 20);
        }
    }

    /// A server sending 3 KiB, a KiB at a time, then nothing more, without
    /// ending.
    async fn stalling() -> String {
        let app = axum::Router::new().route(
            "/",
            axum::routing::get(|| async {
                let come = futures::stream::iter((0..3).map(|_| Ok::<_, std::io::Error>(vec![b'x'; 1024])));
                axum::body::Body::from_stream(futures::StreamExt::chain(come, futures::stream::pending()))
            }),
        );
        format!("{}/", palantarr_sdk::testing::serve(app).await)
    }

    /// What's at `url`, said to be of `size`; and how much was told to have come.
    async fn sized(url: &str, size: u64, stall: Duration) -> (Result<Vec<u8>, String>, Vec<u64>) {
        let mut told = Vec::new();
        let resp = reqwest::get(url).await.unwrap();
        let read = read_sized(resp, size, stall, |n| told.push(n)).await;
        (read, told)
    }

    #[tokio::test]
    async fn a_file_is_read_to_the_size_its_server_said() {
        let long = Duration::from_secs(30);
        for chunked in [false, true] {
            let url = serve(4096, chunked).await;
            let (whole, told) = sized(&url, 4096, long).await;
            assert_eq!(whole.unwrap().len(), 4096, "chunked={chunked}");
            assert_eq!(told.last(), Some(&4096), "it's told as it comes: {told:?}");
            assert!(told.is_sorted(), "{told:?}");

            let (larger, told) = sized(&url, 3000, long).await;
            assert_eq!(larger.unwrap_err(), "it's larger than the server said", "chunked={chunked}");
            assert!(told.iter().all(|n| *n <= 3000), "nothing past its size is taken: {told:?}");

            let (short, _) = sized(&url, 5000, long).await;
            assert_eq!(short.unwrap_err(), "it ended after 4096 of its 5000 bytes", "chunked={chunked}");
        }
    }

    #[tokio::test]
    async fn a_file_that_stops_coming_is_given_up() {
        let url = stalling().await;
        let read = sized(&url, 4096, Duration::from_millis(300));
        let (stalled, told) = palantarr_sdk::testing::comes("its giving up", read).await;
        assert_eq!(stalled.unwrap_err(), "no data for 0.3s");
        assert_eq!(told.last(), Some(&3072), "what came was told: {told:?}");
    }

    /// A source of `parts` parts, and whether it's still held.
    fn source(parts: usize) -> (impl Stream<Item = io::Result<Bytes>> + Send + 'static, std::sync::Weak<()>) {
        let held = Arc::new(());
        let watched = Arc::downgrade(&held);
        let parts = stream::iter(0..parts).map(move |_| {
            let _held = &held;
            Ok(Bytes::from_static(b"part"))
        });
        (parts, watched)
    }

    #[tokio::test(start_paused = true)]
    async fn a_file_nobody_takes_is_let_go_and_said_to_be_cut() {
        let (parts, held) = source(10);
        let mut reader = std::pin::pin!(taken(parts));
        assert!(reader.next().await.unwrap().is_ok());
        tokio::time::sleep(UNREAD_MAX / 2).await;
        assert!(held.upgrade().is_some(), "a slow reader isn't a stalled one");
        assert!(reader.next().await.unwrap().is_ok());
        tokio::time::sleep(UNREAD_MAX * 2).await;
        assert!(held.upgrade().is_none(), "its source is let go");
        let rest: Vec<_> = reader.collect().await;
        assert!(rest.last().unwrap().is_err(), "cut, not ended: {rest:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_file_is_let_go_once_its_reader_is_gone_or_has_it_all() {
        let (parts, held) = source(3);
        let all: Vec<_> =
            taken(parts.chain(stream::once(tokio::time::sleep(UNREAD_MAX * 2)).filter_map(async |()| None)))
                .collect()
                .await;
        assert!(all.len() == 3 && all.iter().all(Result::is_ok), "a source that's slow isn't let go: {all:?}");
        assert!(held.upgrade().is_none());

        let (parts, held) = source(0);
        let mut reader = Box::pin(taken(parts.chain(stream::pending())));
        assert!(futures::poll!(reader.next()).is_pending());
        drop(reader);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(held.upgrade().is_none(), "with nothing to send, too");
    }
}
