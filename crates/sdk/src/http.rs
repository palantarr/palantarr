//! Small cross-target HTTP client for plugins: backed by `reqwest` under the
//! `plugin` feature and `wstd::http::Client` (`wasi:http/outgoing-handler`)
//! under the `wasm` feature, so an integration plugin compiles to both a
//! native container binary and a `wasm32-wasip2` component without duplicating
//! its HTTP code.

use std::time::Duration;

/// How long a call to an upstream waits by default. The server waits 15 s
/// for a plugin's answer, so an upstream that's slower fails here first,
/// as the plugin's own error ("timed out"), not the server's.
pub const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(12);
/// How long a health or status probe waits: a check should say quickly
/// that something isn't answering.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(4);

use chrono::{DateTime, Utc};
use serde::{Serialize, de::DeserializeOwned};

use crate::{outbound::Reach, plugin::PluginError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    /// A GET's status and headers, without its body.
    Head,
    Post,
    Put,
    Delete,
    Patch,
}

/// Why a request got no answer: in words, and of which kind.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct HttpError(pub String, Kind);

/// What kept a request from its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    TimedOut,
    /// The client may not ask that address.
    Refused,
    Other,
}

impl HttpError {
    fn new(why: impl Into<String>) -> Self {
        HttpError(why.into(), Kind::Other)
    }

    /// It ran out of time: `why`.
    fn timed_out(why: impl Into<String>) -> Self {
        HttpError(why.into(), Kind::TimedOut)
    }

    /// An address the client may not ask, itself or by a redirect.
    fn refused() -> Self {
        HttpError("the address is not allowed".into(), Kind::Refused)
    }

    /// Whether it ran out of time.
    pub fn is_timeout(&self) -> bool {
        self.1 == Kind::TimedOut
    }

    /// Whether the address isn't one the client may ask: asking again is
    /// refused again.
    pub fn is_refused(&self) -> bool {
        self.1 == Kind::Refused
    }

    /// The plugin's error for the request `what` (the upstream and the
    /// call, in the error's words) that got no answer: timed out
    /// ([`PluginError::timed_out`]), or the upstream failing.
    pub fn failed(self, what: &str) -> PluginError {
        let error = format!("{what} failed: {}", self.0);
        if self.is_timeout() { PluginError::timed_out(error) } else { PluginError::Upstream(error) }
    }
}

/// When an answer asks to be asked again (`Retry-After`, in seconds or as
/// an HTTP date), as of `now`; none if it doesn't say, or says the past.
pub fn retry_after(resp: &Response, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    retry_at(&resp.headers, now)
}

fn retry_at(headers: &[(String, String)], now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let said = header_in(headers, "retry-after")?.trim();
    let at = match said.parse::<u32>() {
        Ok(secs) => now + chrono::Duration::seconds(secs.into()),
        Err(_) => DateTime::parse_from_rfc2822(said).ok()?.with_timezone(&Utc),
    };
    (at > now).then_some(at)
}

/// Percent-encodes all but the unreserved characters: right for a path
/// segment or a query value.
pub fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Where a browser loads `plugin`'s image `reference` (its
/// `GET /v1/images/{ref}`): through the server, behind login.
pub fn image_path(plugin: &str, reference: &str) -> String {
    let segments: Vec<String> =
        reference.split('/').filter(|s| !s.is_empty() && *s != "." && *s != "..").map(encode_component).collect();
    format!("/api/v1/plugins/{}/images/{}", encode_component(plugin), segments.join("/"))
}

/// `image` as `plugin` gave it, as a browser loads it: a `plugin-image:`
/// ref through the server ([`image_path`]), anything else as it is.
pub fn served_image(plugin: &str, image: &str) -> String {
    crate::parse_image_ref(image).map_or_else(|| image.to_owned(), |r| image_path(plugin, r))
}

/// Percent-decoded (`%41` is `A`), as text; a `%` without two hex digits
/// after it is kept as it is.
pub fn decode_component(s: &str) -> String {
    let bytes = s.as_bytes();
    let digit = |i: usize| bytes.get(i).and_then(|b| (*b as char).to_digit(16));
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], digit(i + 1), digit(i + 2)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push((hi * 16 + lo) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The one range `Range: bytes=` asks of a file `len` long, first and last
/// byte: none for the whole file (not asked, or several ranges asked);
/// an error for one it can't give (416).
#[allow(clippy::result_unit_err)] // there's one reason
pub fn byte_range(asked: Option<&str>, len: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = asked.and_then(|r| r.trim().strip_prefix("bytes=")) else { return Ok(None) };
    if spec.contains(',') {
        return Ok(None);
    }
    let (first, last) = spec.split_once('-').ok_or(())?;
    let number = |n: &str| n.trim().parse::<u64>().map_err(|_| ());
    if len == 0 {
        return Err(());
    }
    let (start, end) = match (first.trim(), last.trim()) {
        ("", suffix) => (len.saturating_sub(number(suffix)?.max(1)), len - 1),
        (first, "") => (number(first)?, len - 1),
        (first, last) => (number(first)?, number(last)?.min(len - 1)),
    };
    if start > end {
        return Err(());
    }
    Ok(Some((start, end)))
}

pub fn append_query(base: &str, pairs: &[(String, String)]) -> String {
    if pairs.is_empty() {
        return base.to_owned();
    }
    let sep = if base.contains('?') { '&' } else { '?' };
    let encoded: Vec<String> =
        pairs.iter().map(|(k, v)| format!("{}={}", encode_component(k), encode_component(v))).collect();
    format!("{base}{sep}{}", encoded.join("&"))
}

/// Whether `If-None-Match` names `etag` (or is `*`), weak or strong.
pub fn etag_matches(if_none_match: &str, etag: &str) -> bool {
    fn strip(s: &str) -> &str {
        s.trim().strip_prefix("W/").unwrap_or(s.trim()).trim()
    }
    let target = strip(etag);
    if_none_match.split(',').any(|c| c.trim() == "*" || strip(c) == target)
}

/// An answer as it's sent, and its tag: the same answer has the same tag,
/// so a caller that kept it (`If-None-Match`) is told 304 instead.
pub fn tagged<T: Serialize>(answer: &T) -> Result<(Vec<u8>, String), serde_json::Error> {
    let body = serde_json::to_vec(answer)?;
    let tag = tag_of(&body);
    Ok((body, tag))
}

/// The tag (`ETag`) of `bytes`: the same bytes, the same tag.
pub fn tag_of(bytes: &[u8]) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    bytes.hash(&mut hash);
    format!("\"{:016x}\"", hash.finish())
}

/// The tag of a module (`GET /v1/module`): its digest, `"sha256:<hex>"`,
/// which whoever takes it holds it to.
pub fn digest_tag(bytes: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    format!("\"sha256:{:x}\"", Sha256::digest(bytes))
}

/// What a client sends with: a guarded `reqwest` client natively, the
/// host's `wasi:http` in a component.
#[cfg(feature = "plugin")]
type Backend = native::Native;
#[cfg(all(feature = "wasm", not(feature = "plugin")))]
type Backend = component::Host;

/// Whether a URL, as text, may be fetched from ([`ClientBuilder::only_where`]).
type Judge = std::sync::Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// Refuses `url` when `judge` doesn't pass it.
/// The most redirects a request follows.
const MAX_REDIRECTS: usize = 10;

/// Where an answer of `status` with `location` sends a `method` request to
/// `url` next, as browsers and the native client follow it: the method
/// (a 303, or a 301 or 302 to anything but a GET or HEAD, becomes a GET)
/// and URL, and whether its body goes too (a 307 or 308 only). None for
/// an answer that isn't a redirect, or a location that's no http(s) URL.
#[cfg(any(test, feature = "plugin", feature = "wasm"))]
pub(crate) fn redirected(
    method: Method,
    status: u16,
    location: Option<&str>,
    url: &str,
) -> Option<(Method, String, bool)> {
    let keep = match status {
        307 | 308 => true,
        301..=303 => false,
        _ => return None,
    };
    let next = url::Url::parse(url).ok()?.join(location?.trim()).ok()?;
    if !matches!(next.scheme(), "http" | "https") {
        return None;
    }
    let method = if keep || matches!(method, Method::Get | Method::Head) { method } else { Method::Get };
    Some((method, next.to_string(), keep))
}

/// The headers a request takes to any host a redirect sends it to; the
/// rest (its keys, however they're named) go only to the host it was for.
#[cfg(any(test, feature = "plugin", feature = "wasm"))]
const TO_ANY_HOST: &[&str] = &["accept", "accept-encoding", "accept-language", "content-type", "range", "user-agent"];

/// `headers` for a redirect from `from` to `to`: on another host or port,
/// only [`TO_ANY_HOST`].
#[cfg(any(test, feature = "plugin", feature = "wasm"))]
fn carry(headers: &mut Vec<(String, String)>, from: &str, to: &str) {
    let place = |u: &str| {
        url::Url::parse(u).ok().map(|u| (u.host_str().map(str::to_ascii_lowercase), u.port_or_known_default()))
    };
    if place(from) != place(to) {
        headers.retain(|(k, _)| TO_ANY_HOST.contains(&k.to_ascii_lowercase().as_str()));
    }
}

fn judged(judge: Option<&Judge>, url: &str) -> Result<(), HttpError> {
    match judge {
        Some(passes) if !passes(url) => Err(HttpError::refused()),
        _ => Ok(()),
    }
}

#[derive(Clone)]
pub struct Client {
    inner: Backend,
}

/// The guarded client: a plugin's derived `Default` makes one this way.
impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

/// How far a [`Client`] reaches, and where it may fetch from.
pub struct ClientBuilder {
    reach: Reach,
    judge: Option<Judge>,
}

impl ClientBuilder {
    /// How far its requests reach, every redirect included
    /// ([`Reach::Upstream`] unless said). In a component the host holds it
    /// no further than it lets the component reach.
    pub fn reach(mut self, reach: Reach) -> Self {
        self.reach = reach;
        self
    }

    /// Fetches only from a URL `judge` passes (given as text, as the client
    /// reads it): the first and every redirect.
    pub fn only_where(mut self, judge: impl Fn(&str) -> bool + Send + Sync + 'static) -> Self {
        self.judge = Some(std::sync::Arc::new(judge));
        self
    }
}

impl Client {
    /// An upstream client ([`Client::new`]) unless told otherwise.
    pub fn builder() -> ClientBuilder {
        ClientBuilder { reach: Reach::Upstream, judge: None }
    }

    /// A client that reaches as far as an upstream may.
    pub fn new() -> Self {
        Self::builder().build()
    }

    pub fn request(&self, method: Method, url: impl Into<String>) -> RequestBuilder {
        RequestBuilder {
            client: self.inner.clone(),
            method,
            url: url.into(),
            query: vec![],
            headers: vec![],
            body: None,
            timeout: UPSTREAM_TIMEOUT,
            max_bytes: None,
        }
    }

    pub fn get(&self, url: impl Into<String>) -> RequestBuilder {
        self.request(Method::Get, url)
    }

    pub fn post(&self, url: impl Into<String>) -> RequestBuilder {
        self.request(Method::Post, url)
    }
}

#[derive(Clone)]
pub struct RequestBuilder {
    client: Backend,
    method: Method,
    url: String,
    query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    timeout: Duration,
    max_bytes: Option<u64>,
}

impl RequestBuilder {
    pub fn query_pair(mut self, k: impl Into<String>, v: impl Into<String>) -> Self {
        self.query.push((k.into(), v.into()));
        self
    }

    pub fn query_pairs<K: AsRef<str>, V: AsRef<str>>(mut self, pairs: &[(K, V)]) -> Self {
        for (k, v) in pairs {
            self.query.push((k.as_ref().to_owned(), v.as_ref().to_owned()));
        }
        self
    }

    pub fn header(mut self, k: impl Into<String>, v: impl Into<String>) -> Self {
        self.headers.push((k.into(), v.into()));
        self
    }

    /// The header `name` (lower case) as it's to be sent.
    pub(crate) fn header_value(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// With the header `name` as `v`, in place of any there.
    pub(crate) fn with_header(mut self, name: &str, v: &str) -> Self {
        self.headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
        self.header(name, v)
    }

    pub fn bearer_auth(self, token: impl AsRef<str>) -> Self {
        self.header("authorization", format!("Bearer {}", token.as_ref()))
    }

    /// A body as it is, with whatever `content-type` a header says.
    pub fn body(mut self, bytes: Vec<u8>) -> Self {
        self.body = Some(bytes);
        self
    }

    pub fn json<T: Serialize + ?Sized>(mut self, value: &T) -> Result<Self, HttpError> {
        let bytes = serde_json::to_vec(value).map_err(|e| HttpError::new(e.to_string()))?;
        self.headers.push(("content-type".into(), "application/json".into()));
        self.body = Some(bytes);
        Ok(self)
    }

    pub fn form<K: AsRef<str>, V: AsRef<str>>(mut self, pairs: &[(K, V)]) -> Self {
        let encoded: Vec<String> = pairs
            .iter()
            .map(|(k, v)| format!("{}={}", encode_component(k.as_ref()), encode_component(v.as_ref())))
            .collect();
        self.headers.push(("content-type".into(), "application/x-www-form-urlencoded".into()));
        self.body = Some(encoded.join("&").into_bytes());
        self
    }

    pub fn timeout(mut self, d: Duration) -> Self {
        self.timeout = d;
        self
    }

    /// Refuses an answer over `n` bytes as it arrives, rather than
    /// holding whatever an upstream sends.
    pub fn max_bytes(mut self, n: u64) -> Self {
        self.max_bytes = Some(n);
        self
    }

    /// The host asked, and its port when it isn't the usual one: what a
    /// failure names.
    pub(crate) fn host(&self) -> String {
        let named = url::Url::parse(&self.url).ok().and_then(|u| {
            let host = u.host_str()?;
            Some(u.port().map_or_else(|| host.to_owned(), |port| format!("{host}:{port}")))
        });
        named.unwrap_or_else(|| "the upstream".to_owned())
    }
}

/// An answer's headers, names in lower case; a value that isn't text is
/// left out.
fn lowered<'a>(pairs: impl Iterator<Item = (&'a str, Option<&'a str>)>) -> Vec<(String, String)> {
    pairs.filter_map(|(k, v)| Some((k.to_ascii_lowercase(), v?.to_owned()))).collect()
}

/// The value of header `name` (any case) in `headers`, lowered names.
fn header_in<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let needle = name.to_ascii_lowercase();
    headers.iter().find(|(k, _)| *k == needle).map(|(_, v)| v.as_str())
}

fn is_success(status: u16) -> bool {
    (200..300).contains(&status)
}

/// The plugin's error for `what` answering `status`, not a success (see
/// [`Response::answered`]).
fn failed_with(status: u16, headers: &[(String, String)], what: &str) -> PluginError {
    let error = format!("{what} returned HTTP {status}");
    match status {
        401 | 403 => PluginError::refused(error),
        429 => PluginError::limited(error, retry_at(headers, Utc::now())),
        408 | 504 => PluginError::timed_out(error),
        _ => PluginError::Upstream(error),
    }
}

fn over_cap(cap: Option<u64>) -> HttpError {
    if cap.is_some() && cap == crate::image_reading::cap() {
        return HttpError::new(crate::image_reading::refusal());
    }
    HttpError::new(format!("the answer is over the {} byte cap", cap.unwrap_or(0)))
}

/// How far a [`RequestBuilder::download_to`] has got, read while it runs:
/// each clone reads the same download.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    written: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// The answer's declared length; 0, not said (yet).
    total: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Progress {
    /// The bytes written to the file so far.
    pub fn written(&self) -> u64 {
        self.written.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The length the answer said it is, once it has said.
    pub fn total(&self) -> Option<u64> {
        Some(self.total.load(std::sync::atomic::Ordering::Relaxed)).filter(|n| *n > 0)
    }

    fn started(&self, total: Option<u64>) {
        self.written.store(0, std::sync::atomic::Ordering::Relaxed);
        self.total.store(total.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
    }

    fn wrote(&self, written: u64) {
        self.written.store(written, std::sync::atomic::Ordering::Relaxed);
    }
}

/// What [`RequestBuilder::download_to`] wrote.
pub struct Downloaded {
    status: u16,
    bytes: u64,
}

impl Downloaded {
    pub fn status(&self) -> u16 {
        self.status
    }

    pub fn is_success(&self) -> bool {
        is_success(self.status)
    }

    /// The bytes written to the file.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

/// The file a download streams into, chunk by chunk, held to its cap.
struct Sink {
    out: std::io::BufWriter<std::fs::File>,
    file: std::path::PathBuf,
    written: u64,
    max_bytes: Option<u64>,
    progress: Progress,
}

impl Sink {
    /// `file`, made for an answer that said it's `declared` long: refused,
    /// nothing made, when that's over `max_bytes`.
    fn create(
        file: &std::path::Path,
        max_bytes: Option<u64>,
        declared: Option<u64>,
        progress: &Progress,
    ) -> Result<Self, HttpError> {
        if let Some(declared) = declared
            && max_bytes.is_some_and(|cap| declared > cap)
        {
            return Err(HttpError::new(format!("{declared} bytes is over the {} byte cap", max_bytes.unwrap_or(0))));
        }
        progress.started(declared);
        let out = std::fs::File::create(file).map_err(|e| Self::failed(file, &e))?;
        let out = std::io::BufWriter::with_capacity(256 * 1024, out);
        Ok(Sink { out, file: file.to_path_buf(), written: 0, max_bytes, progress: progress.clone() })
    }

    /// Writes `chunk`, unless it takes the file over the cap.
    fn write(&mut self, chunk: &[u8]) -> Result<(), HttpError> {
        use std::io::Write as _;
        self.written += chunk.len() as u64;
        if self.max_bytes.is_some_and(|cap| self.written > cap) {
            return Err(HttpError::new(format!("over the {} byte cap", self.max_bytes.unwrap_or(0))));
        }
        self.out.write_all(chunk).map_err(|e| Self::failed(&self.file, &e))?;
        self.progress.wrote(self.written);
        Ok(())
    }

    /// The file's length once the answer `ended` and it's on disk; a
    /// failure removes it.
    fn finish(self, ended: Result<(), HttpError>) -> Result<u64, HttpError> {
        let Sink { out, file, written, .. } = self;
        let result = ended.and_then(|()| {
            let out = out.into_inner().map_err(|e| Self::failed(&file, e.error()))?;
            out.sync_all().map_err(|e| Self::failed(&file, &e))
        });
        if result.is_err() {
            crate::disk::discard(&file);
        }
        result.map(|()| written)
    }

    fn failed(file: &std::path::Path, e: &std::io::Error) -> HttpError {
        HttpError::new(format!("{}: {e}", file.display()))
    }
}

fn stalled(stall: Duration) -> HttpError {
    HttpError::timed_out(format!("the download stalled for {}s", stall.as_secs()))
}

pub struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    pub fn status(&self) -> u16 {
        self.status
    }

    pub fn is_success(&self) -> bool {
        is_success(self.status)
    }

    pub fn error_for_status(self) -> Result<Self, HttpError> {
        if self.is_success() { Ok(self) } else { Err(HttpError::new(format!("HTTP {}", self.status))) }
    }

    /// The answer, if it's a success; else the plugin's error for it, by
    /// its status, the call named `what` in its words: credentials refused
    /// (401, 403) [`PluginError::refused`]; limited (429)
    /// [`PluginError::limited`], until its `Retry-After`; timed out (408,
    /// 504) [`PluginError::timed_out`]; else the upstream failing.
    pub fn answered(self, what: &str) -> Result<Self, PluginError> {
        if self.is_success() { Ok(self) } else { Err(failed_with(self.status, &self.headers, what)) }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        header_in(&self.headers, name)
    }

    pub fn headers_all(&self, name: &str) -> Vec<&str> {
        let needle = name.to_ascii_lowercase();
        self.headers.iter().filter(|(k, _)| *k == needle).map(|(_, v)| v.as_str()).collect()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn bytes(&self) -> &[u8] {
        &self.body
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.body
    }

    pub fn json<T: DeserializeOwned>(&self) -> Result<T, HttpError> {
        serde_json::from_slice(&self.body).map_err(|e| HttpError::new(e.to_string()))
    }
}

#[cfg(feature = "plugin")]
mod native {
    use super::*;

    /// Whether a request may go to `url`: not to an address `reach` refuses
    /// written as one (a name is judged where it resolves), and only where
    /// `judge` passes.
    pub(super) fn hop_allowed(url: &reqwest::Url, reach: Reach, judge: Option<&Judge>) -> bool {
        crate::outbound::url_reaches(url, reach) && judged(judge, url.as_str()).is_ok()
    }

    fn reqwest_method(m: Method) -> reqwest::Method {
        match m {
            Method::Get => reqwest::Method::GET,
            Method::Head => reqwest::Method::HEAD,
            Method::Post => reqwest::Method::POST,
            Method::Put => reqwest::Method::PUT,
            Method::Delete => reqwest::Method::DELETE,
            Method::Patch => reqwest::Method::PATCH,
        }
    }

    /// `e` without its URL's query or credentials, where upstreams' keys
    /// travel: what failed, why, and where.
    fn described(e: reqwest::Error, url: &str) -> HttpError {
        let timed_out = e.is_timeout();
        let (_, why) = crate::outbound::failure(e);
        let shown = reqwest::Url::parse(url).map_or_else(
            |_| "the upstream".to_owned(),
            |mut u| {
                u.set_query(None);
                u.set_fragment(None);
                let _ = u.set_username("");
                let _ = u.set_password(None);
                u.to_string()
            },
        );
        let why = format!("{why} ({shown})");
        if timed_out { HttpError::timed_out(why) } else { HttpError::new(why) }
    }

    /// An answer's headers, names in lower case.
    fn head(resp: &reqwest::Response) -> Vec<(String, String)> {
        lowered(resp.headers().iter().map(|(k, v)| (k.as_str(), v.to_str().ok())))
    }

    /// A `reqwest` client and what it may reach.
    #[derive(Clone)]
    pub struct Native {
        client: reqwest::Client,
        reach: Reach,
        judge: Option<Judge>,
    }

    impl ClientBuilder {
        /// A client that never reaches past its reach (and never a
        /// `crate::forbidden_ip`), however an address is named, nor fetches
        /// where its judge refuses, not even by following a redirect: it
        /// follows them itself ([`RequestBuilder::followed`]).
        pub fn build(self) -> Client {
            let ClientBuilder { reach, judge } = self;
            let client = crate::outbound::builder(reach)
                .redirect(reqwest::redirect::Policy::none())
                .referer(false)
                .build()
                .expect("an HTTP client builds");
            Client { inner: Native { client, reach, judge } }
        }
    }

    impl RequestBuilder {
        /// Sends each hop with `send` (given it and its URL), following
        /// redirects as a component does: each hop judged, refused when its
        /// URL names a forbidden address outright, its body only on a 307
        /// or 308, and to another host only the headers any may see
        /// ([`carry`]). The last answer, and its URL.
        async fn followed<F, Fut>(self, send: F) -> Result<(reqwest::Response, String), HttpError>
        where
            F: Fn(reqwest::RequestBuilder, String) -> Fut,
            Fut: std::future::Future<Output = Result<reqwest::Response, HttpError>>,
        {
            let Native { client, reach, judge } = self.client;
            let (mut method, mut url) = (self.method, append_query(&self.url, &self.query));
            let (mut headers, mut body) = (self.headers, self.body);
            for _ in 0..=MAX_REDIRECTS {
                if reqwest::Url::parse(&url).is_ok_and(|u| !hop_allowed(&u, reach, judge.as_ref())) {
                    return Err(HttpError::refused());
                }
                let mut req = client.request(reqwest_method(method), &url);
                for (k, v) in &headers {
                    req = req.header(k, v);
                }
                if let Some(b) = &body {
                    req = req.body(b.clone());
                }
                let resp = send(req, url.clone()).await?;
                let location = resp.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok());
                let Some((next, to, keep)) = redirected(method, resp.status().as_u16(), location, &url) else {
                    return Ok((resp, url));
                };
                carry(&mut headers, &url, &to);
                (method, url) = (next, to);
                body = body.filter(|_| keep);
            }
            Err(HttpError::new("too many redirects"))
        }

        /// Sends, giving the answer's status and headers once they come
        /// within the timeout, as a stall.
        async fn sent_within(self) -> Result<(reqwest::Response, String, Duration), HttpError> {
            let stall = self.timeout;
            let (resp, url) = self
                .followed(|req, url| async move {
                    tokio::time::timeout(stall, req.send())
                        .await
                        .map_err(|_| HttpError::timed_out(format!("no answer in {}s", stall.as_secs())))?
                        .map_err(|e| described(e, &url))
                })
                .await?;
            Ok((resp, url, stall))
        }

        /// Streams the answer into `file` as it arrives, never holding it whole,
        /// for files of any size: refused before writing if its declared length
        /// is over `max_bytes`, stopped as soon as it passes it. The timeout is
        /// how long the stream may stall, not its total. An error status writes
        /// nothing; a failure removes what was written. `progress` says how far
        /// it has got while it runs.
        pub async fn download_to(
            self,
            file: &std::path::Path,
            max_bytes: Option<u64>,
            progress: &Progress,
        ) -> Result<Downloaded, HttpError> {
            let (mut resp, url, stall) = self.sent_within().await?;
            let status = resp.status().as_u16();
            if !resp.status().is_success() {
                return Ok(Downloaded { status, bytes: 0 });
            }
            // The file is made, written and synced on a blocking thread,
            // the answer read here as it comes.
            let (target, declared, progress) = (file.to_path_buf(), resp.content_length(), progress.clone());
            let (chunks, mut writing) = tokio::sync::mpsc::channel::<axum::body::Bytes>(8);
            let writer = tokio::task::spawn_blocking(move || {
                let mut sink = Sink::create(&target, max_bytes, declared, &progress)?;
                let mut wrote = Ok(());
                while let Some(chunk) = writing.blocking_recv() {
                    if let Err(e) = sink.write(&chunk) {
                        wrote = Err(e);
                        break;
                    }
                }
                Ok::<_, HttpError>((sink, wrote))
            });
            let read = loop {
                match tokio::time::timeout(stall, resp.chunk()).await {
                    Err(_) => break Err(stalled(stall)),
                    Ok(Err(e)) => break Err(described(e, &url)),
                    Ok(Ok(None)) => break Ok(()),
                    // The writer stopped: it says why.
                    Ok(Ok(Some(chunk))) => {
                        if chunks.send(chunk).await.is_err() {
                            break Ok(());
                        }
                    }
                }
            };
            drop(chunks);
            let (sink, wrote) = writer.await.map_err(|e| HttpError::new(e.to_string()))??;
            let bytes = tokio::task::spawn_blocking(move || sink.finish(wrote.and(read)))
                .await
                .map_err(|e| HttpError::new(e.to_string()))??;
            Ok(Downloaded { status, bytes })
        }

        pub async fn send(self) -> Result<Response, HttpError> {
            let (timeout, max_bytes) = (self.timeout, self.max_bytes.or(crate::image_reading::cap()));
            let (resp, url) = self
                .followed(|req, url| async move { req.timeout(timeout).send().await.map_err(|e| described(e, &url)) })
                .await?;
            match max_bytes {
                Some(cap) => Response::read_capped(resp, cap, &url).await,
                None => Response::read(resp).await.map_err(|e| described(e, &url)),
            }
        }

        /// Sends, and hands back the status and headers as soon as they come,
        /// the body to read as it arrives ([`StreamingResponse::into_chunks`]):
        /// for passing a file on without holding it. The timeout is how long
        /// the answer may stall, not its total.
        pub async fn send_streaming(self) -> Result<StreamingResponse, HttpError> {
            let (resp, _, stall) = self.sent_within().await?;
            Ok(StreamingResponse { status: resp.status().as_u16(), headers: head(&resp), inner: resp, stall })
        }
    }

    /// An answer whose body is read as it arrives
    /// ([`RequestBuilder::send_streaming`]).
    pub struct StreamingResponse {
        status: u16,
        headers: Vec<(String, String)>,
        inner: reqwest::Response,
        stall: Duration,
    }

    impl StreamingResponse {
        pub fn status(&self) -> u16 {
            self.status
        }

        pub fn is_success(&self) -> bool {
            is_success(self.status)
        }

        pub fn header(&self, name: &str) -> Option<&str> {
            header_in(&self.headers, name)
        }

        /// The answer, if it's a success; else the plugin's error for it
        /// (see [`Response::answered`]).
        pub fn answered(self, what: &str) -> Result<Self, PluginError> {
            if self.is_success() { Ok(self) } else { Err(failed_with(self.status, &self.headers, what)) }
        }

        /// The body's chunks as they come; a stall longer than the request's
        /// timeout, or a broken connection, ends it with an error.
        pub fn into_chunks(self) -> tokio::sync::mpsc::Receiver<Result<Vec<u8>, String>> {
            let (tx, rx) = tokio::sync::mpsc::channel(4);
            let StreamingResponse { mut inner, stall, .. } = self;
            tokio::spawn(async move {
                loop {
                    let next = match tokio::time::timeout(stall, inner.chunk()).await {
                        Err(_) => Err(format!("the answer stalled for {}s", stall.as_secs_f32())),
                        Ok(Err(e)) => Err(e.without_url().to_string()),
                        Ok(Ok(None)) => return,
                        Ok(Ok(Some(c))) => Ok(c.to_vec()),
                    };
                    let failed = next.is_err();
                    if tx.send(next).await.is_err() || failed {
                        return;
                    }
                }
            });
            rx
        }
    }

    impl Response {
        /// A reqwest answer, read whole while it's no more than `cap` bytes.
        async fn read_capped(mut resp: reqwest::Response, cap: u64, url: &str) -> Result<Self, HttpError> {
            if resp.content_length().is_some_and(|n| n > cap) {
                return Err(over_cap(Some(cap)));
            }
            let (status, headers) = (resp.status().as_u16(), head(&resp));
            let mut body = Vec::new();
            while let Some(chunk) = resp.chunk().await.map_err(|e| described(e, url))? {
                if (body.len() + chunk.len()) as u64 > cap {
                    return Err(over_cap(Some(cap)));
                }
                body.extend_from_slice(&chunk);
            }
            Ok(Response { status, headers, body })
        }

        /// A reqwest answer, read whole.
        pub(crate) async fn read(resp: reqwest::Response) -> Result<Self, reqwest::Error> {
            let (status, headers) = (resp.status().as_u16(), head(&resp));
            let body = resp.bytes().await?.to_vec();
            Ok(Response { status, headers, body })
        }
    }
}

#[cfg(all(feature = "wasm", not(feature = "plugin")))]
mod component {
    use super::*;

    /// A component holds no client: the host sends, as far as it lets the
    /// component reach and no further than its own reach (named in
    /// [`REACH_HEADER`](crate::outbound::REACH_HEADER)), and follows no
    /// redirect: the component follows them ([`redirected`]), each hop
    /// judged as the first.
    #[derive(Clone)]
    pub struct Host {
        reach: Reach,
        judge: Option<Judge>,
    }

    impl ClientBuilder {
        pub fn build(self) -> Client {
            Client { inner: Host { reach: self.reach, judge: self.judge } }
        }
    }

    /// One request, as the host sends it, held to `reach`.
    async fn send_once(
        reach: Reach,
        method: Method,
        url: &str,
        headers: &[(String, String)],
        body: Option<Vec<u8>>,
        timeout: Duration,
    ) -> Result<wstd::http::Response<wstd::http::Body>, HttpError> {
        let method = match method {
            Method::Get => wstd::http::Method::GET,
            Method::Head => wstd::http::Method::HEAD,
            Method::Post => wstd::http::Method::POST,
            Method::Put => wstd::http::Method::PUT,
            Method::Delete => wstd::http::Method::DELETE,
            Method::Patch => wstd::http::Method::PATCH,
        };
        let mut builder =
            wstd::http::Request::builder().method(method).uri(url).header(crate::outbound::REACH_HEADER, reach.name());
        for (k, v) in headers {
            builder = builder.header(k.as_str(), v.as_str());
        }
        let body = body.map_or_else(wstd::http::Body::empty, wstd::http::Body::from);
        let req = builder.body(body).map_err(|e| HttpError::new(e.to_string()))?;
        let mut client = wstd::http::Client::new();
        let t = wstd::time::Duration::from_millis(timeout.as_millis() as u64);
        client.set_connect_timeout(t);
        client.set_first_byte_timeout(t);
        client.send(req).await.map_err(|e| {
            use wstd::http::ErrorCode as E;
            let timed_out = matches!(
                e.downcast_ref::<E>(),
                Some(
                    E::DnsTimeout
                        | E::ConnectionTimeout
                        | E::ConnectionReadTimeout
                        | E::ConnectionWriteTimeout
                        | E::HttpResponseTimeout
                )
            );
            if timed_out { HttpError::timed_out(e.to_string()) } else { HttpError::new(e.to_string()) }
        })
    }

    impl RequestBuilder {
        /// Sends, giving the answer as soon as its status and headers come;
        /// its body is read as it arrives. Redirects are followed, each hop
        /// judged, the request's own headers kept only on the same host
        /// ([`carry`]).
        async fn sent(self) -> Result<wstd::http::Response<wstd::http::Body>, HttpError> {
            let (mut method, mut url) = (self.method, append_query(&self.url, &self.query));
            let (mut headers, mut body) = (self.headers, self.body);
            for _ in 0..=MAX_REDIRECTS {
                judged(self.client.judge.as_ref(), &url)?;
                let resp = send_once(self.client.reach, method, &url, &headers, body.clone(), self.timeout).await?;
                let location = resp.headers().get("location").and_then(|v| v.to_str().ok());
                let Some((next, to, keep)) = redirected(method, resp.status().as_u16(), location, &url) else {
                    return Ok(resp);
                };
                carry(&mut headers, &url, &to);
                (method, url) = (next, to);
                body = body.filter(|_| keep);
            }
            Err(HttpError::new("too many redirects"))
        }

        pub async fn send(self) -> Result<Response, HttpError> {
            let max_bytes = self.max_bytes.or(crate::image_reading::cap());
            let mut resp = self.sent().await?;
            let status = resp.status().as_u16();
            let headers = lowered(resp.headers().iter().map(|(k, v)| (k.as_str(), v.to_str().ok())));
            let over = |n: u64| max_bytes.is_some_and(|cap| n > cap);
            if header_in(&headers, "content-length").and_then(|v| v.parse().ok()).is_some_and(over) {
                return Err(over_cap(max_bytes));
            }
            let body = resp.body_mut().contents().await.map_err(|e| HttpError::new(e.to_string()))?.to_vec();
            if over(body.len() as u64) {
                return Err(over_cap(max_bytes));
            }
            Ok(Response { status, headers, body })
        }

        /// Streams the answer into `file` as it arrives, as the native
        /// client's `download_to` does: refused before writing if its
        /// declared length is over `max_bytes`, stopped as soon as it passes
        /// it; the timeout is how long it may stall; an error status writes
        /// nothing; a failure removes what was written.
        pub async fn download_to(
            self,
            file: &std::path::Path,
            max_bytes: Option<u64>,
            progress: &Progress,
        ) -> Result<Downloaded, HttpError> {
            use wstd::{future::FutureExt as _, http::BodyExt as _};
            let stall = self.timeout;
            let resp = self.sent().await?;
            let status = resp.status().as_u16();
            if !is_success(status) {
                return Ok(Downloaded { status, bytes: 0 });
            }
            let body = resp.into_body();
            let mut sink = Sink::create(file, max_bytes, body.content_length(), progress)?;
            let mut body = body.into_boxed_body();
            let wait = wstd::time::Duration::from_millis(stall.as_millis() as u64);
            let ended = loop {
                match body.frame().timeout(wait).await {
                    Err(_) => break Err(stalled(stall)),
                    Ok(None) => break Ok(()),
                    Ok(Some(Err(e))) => break Err(HttpError::new(e.to_string())),
                    Ok(Some(Ok(frame))) => {
                        if let Ok(data) = frame.into_data()
                            && let Err(e) = sink.write(&data)
                        {
                            break Err(e);
                        }
                    }
                }
            };
            Ok(Downloaded { status, bytes: sink.finish(ended)? })
        }
    }
}

#[cfg(feature = "plugin")]
pub use native::StreamingResponse;

/// A check's request to the upstream called `name`, sent with
/// [`PROBE_TIMEOUT`]: its successful answer, or why the check failed (no
/// answer, `credential` refused with 401 or 403, or another error status;
/// without a `credential` a refusal is just an error status).
pub async fn probe(req: RequestBuilder, name: &str, credential: Option<&str>) -> Result<Response, crate::CheckOutcome> {
    use crate::CheckOutcome;
    match req.timeout(PROBE_TIMEOUT).send().await {
        Err(e) => Err(CheckOutcome::failed(format!("{name} unreachable: {e}"))),
        Ok(r) => match credential {
            Some(credential) if matches!(r.status(), 401 | 403) => {
                Err(CheckOutcome::failed(format!("{name} refused the {credential}")))
            }
            _ if !r.is_success() => Err(CheckOutcome::failed(format!("{name} answered HTTP {}", r.status()))),
            _ => Ok(r),
        },
    }
}

#[cfg(all(test, feature = "plugin"))]
mod tests {
    use super::{Client, Method, byte_range, decode_component, encode_component, probe, redirected, served_image};

    #[test]
    fn a_redirect_is_followed_as_the_native_client_follows_it() {
        let from = "https://covers.example.com/b/isbn/1-L.jpg?default=false";
        let to = |m, s, l: Option<&str>| redirected(m, s, l, from);
        assert_eq!(
            to(Method::Get, 302, Some("https://archive.example.org/view/1.jpg")),
            Some((Method::Get, "https://archive.example.org/view/1.jpg".into(), false))
        );
        assert_eq!(
            to(Method::Get, 301, Some("/elsewhere")),
            Some((Method::Get, "https://covers.example.com/elsewhere".into(), false))
        );
        assert_eq!(to(Method::Head, 302, Some("/moved")).map(|h| (h.0, h.2)), Some((Method::Head, false)));
        assert_eq!(to(Method::Post, 303, Some("/done")).map(|h| (h.0, h.2)), Some((Method::Get, false)));
        assert_eq!(to(Method::Post, 302, Some("/done")).map(|h| (h.0, h.2)), Some((Method::Get, false)));
        assert_eq!(to(Method::Put, 307, Some("/again")).map(|h| (h.0, h.2)), Some((Method::Put, true)));
        assert_eq!(to(Method::Post, 308, Some("/again")).map(|h| (h.0, h.2)), Some((Method::Post, true)));
        assert_eq!(to(Method::Get, 200, Some("/x")), None, "not a redirect");
        assert_eq!(to(Method::Get, 302, None), None, "no location");
        assert_eq!(to(Method::Get, 302, Some("file:///etc/passwd")), None, "not http(s)");
    }

    #[test]
    fn a_plugins_image_ref_is_served_through_the_server_and_a_url_as_it_is() {
        assert_eq!(served_image("a b", "plugin-image:poster/1 2"), "/api/v1/plugins/a%20b/images/poster/1%202");
        assert_eq!(served_image("p", "plugin-image:/x//../y"), "/api/v1/plugins/p/images/x/y");
        assert_eq!(served_image("p", "https://example.com/a.jpg"), "https://example.com/a.jpg");
    }

    #[test]
    fn a_component_decodes_what_it_encoded_and_keeps_a_stray_percent() {
        let text = "Hollow of the Waking Tide/1971?a=b&c+é";
        assert_eq!(decode_component(&encode_component(text)), text);
        assert_eq!(decode_component("100%25 a+b %zz %4"), "100% a+b %zz %4");
    }

    #[test]
    fn a_component_keeps_only_the_unreserved() {
        assert_eq!(
            encode_component("Hollow of the Waking Tide/1971?a=b&c"),
            "Hollow%20of%20the%20Waking%20Tide%2F1971%3Fa%3Db%26c"
        );
        assert_eq!(encode_component("A-z_0.9~"), "A-z_0.9~");
        assert_eq!(encode_component("é"), "%C3%A9");
    }

    #[tokio::test]
    async fn a_probe_passes_on_an_answer_and_says_why_there_was_none() {
        use crate::{
            CheckOutcome,
            testing::{Answer, Upstream},
        };
        let up = Upstream::start(|asked| match asked.header("x-key") {
            Some("good") => Answer::json(serde_json::json!({"version": "1"})),
            Some("broken") => Answer::status(500),
            _ => Answer::status(401),
        })
        .await;
        let ask = |key: &str| Client::new().get(format!("{}/status", up.url())).header("X-Key", key);
        assert_eq!(probe(ask("good"), "Shelf", Some("API key")).await.unwrap().text(), r#"{"version":"1"}"#);
        let refused = probe(ask("bad"), "Shelf", Some("API key")).await.err();
        assert_eq!(refused, Some(CheckOutcome::failed("Shelf refused the API key")));
        let unasked = probe(ask("bad"), "Shelf", None).await.err();
        assert_eq!(unasked, Some(CheckOutcome::failed("Shelf answered HTTP 401")));
        let broken = probe(ask("broken"), "Shelf", Some("API key")).await.err();
        assert_eq!(broken, Some(CheckOutcome::failed("Shelf answered HTTP 500")));
        let away = probe(Client::new().get("http://127.0.0.1:9/status"), "Shelf", None).await.err().unwrap();
        assert!(!away.ok && away.message.starts_with("Shelf unreachable: "), "{away:?}");
    }

    #[tokio::test]
    async fn an_upstreams_refusal_limit_or_timeout_is_answered_as_one() {
        use chrono::{TimeZone, Utc};

        use crate::{
            FailureKind,
            testing::{Answer, Upstream},
        };
        let up = Upstream::start(|asked| match asked.path.as_str() {
            "/ok" => Answer::json(serde_json::json!({})),
            "/key" => Answer::status(401),
            "/banned" => Answer::status(403),
            "/busy" => Answer::status(429).with_header("retry-after", "120"),
            "/busy-until" => Answer::status(429).with_header("retry-after", "Wed, 01 Jan 2098 00:00:00 GMT"),
            "/busy-unsaid" => Answer::status(429),
            "/slow" => Answer::status(504),
            _ => Answer::status(500),
        })
        .await;
        let ask = |path: &str| {
            let url = format!("{}{path}", up.url());
            async move {
                let r = Client::new().get(url).send().await.unwrap();
                r.answered("Shelf").map(|r| r.status()).map_err(|e| (e.why(), e.status(), e.to_string()))
            }
        };
        assert_eq!(ask("/ok").await, Ok(200));
        let before = Utc::now();
        for (path, kind, status) in [
            ("/key", FailureKind::Refused, 502),
            ("/banned", FailureKind::Refused, 502),
            ("/busy", FailureKind::Limited, 503),
            ("/busy-unsaid", FailureKind::Limited, 503),
            ("/slow", FailureKind::TimedOut, 504),
            ("/broken", FailureKind::Unanswered, 502),
        ] {
            let (why, answered, said) = ask(path).await.unwrap_err();
            assert_eq!((why.kind, answered), (kind, status), "{path}");
            assert!(said.starts_with("upstream: Shelf returned HTTP "), "{path}: {said}");
        }
        let (busy, ..) = ask("/busy").await.unwrap_err();
        let after = busy.retry_after.unwrap();
        assert!(
            after >= before + chrono::Duration::seconds(120) && after <= Utc::now() + chrono::Duration::seconds(120)
        );
        assert_eq!(ask("/busy-unsaid").await.unwrap_err().0.retry_after, None);
        let (until, ..) = ask("/busy-until").await.unwrap_err();
        assert_eq!(until.retry_after, Some(Utc.with_ymd_and_hms(2098, 1, 1, 0, 0, 0).unwrap()));
    }

    #[tokio::test]
    async fn a_request_that_runs_out_of_time_is_answered_as_timed_out() {
        use crate::{FailureKind, testing::Upstream};
        let up = Upstream::serving(|_| async {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            crate::testing::Answer::status(200)
        })
        .await;
        let ask = Client::new().get(format!("{}/slow", up.url())).timeout(std::time::Duration::from_millis(100));
        let e = ask.send().await.err().expect("no answer in time");
        assert!(e.is_timeout(), "{e}");
        let failed = e.failed("Shelf /slow");
        assert_eq!((failed.why().kind, failed.status()), (FailureKind::TimedOut, 504), "{failed}");
        let refused = Client::new().get("http://127.0.0.1:9/").send().await.err().expect("nothing listens");
        assert!(!refused.is_timeout());
        assert_eq!(refused.failed("Shelf").why().kind, FailureKind::Unanswered);
    }

    #[tokio::test]
    async fn a_failed_request_names_its_host_but_never_its_query() {
        // Several upstreams take their API key in the query.
        let e = Client::new().get("http://127.0.0.1:9/api/items?apikey=hunter2").send().await.err().expect("refused");
        assert!(!e.0.contains("hunter2"), "{}", e.0);
        assert!(e.0.contains("127.0.0.1:9/api/items"), "{}", e.0);
    }

    #[tokio::test]
    async fn a_redirect_to_another_host_carries_none_of_the_requests_own_headers() {
        use crate::testing::{Answer, Upstream};
        let elsewhere = Upstream::start(|_| Answer::json(serde_json::json!({}))).await;
        let port = elsewhere.url().rsplit(':').next().unwrap().to_owned();
        let same = Upstream::start(move |asked| match asked.path.as_str() {
            "/away" => Answer::status(302).with_header("location", &format!("http://localhost:{port}/seen")),
            "/along" => Answer::status(307).with_header("location", "/seen"),
            _ => Answer::json(serde_json::json!({})),
        })
        .await;
        let ask = |path: &str| {
            Client::new()
                .get(format!("{}{path}", same.url()))
                .header("X-Api-Key", "s3cret")
                .header("Authorization", "Bearer t0k")
                .header("Accept", "application/json")
        };
        ask("/along").send().await.unwrap();
        let along = same.asked().pop().unwrap();
        assert_eq!((along.header("x-api-key"), along.header("authorization")), (Some("s3cret"), Some("Bearer t0k")));
        ask("/away").send().await.unwrap();
        let away = elsewhere.asked().pop().unwrap();
        assert_eq!(away.path, "/seen");
        assert_eq!((away.header("x-api-key"), away.header("authorization")), (None, None), "{:?}", away.headers);
        assert_eq!(away.header("accept"), Some("application/json"), "what any host may see goes on");
        assert_eq!(away.header("referer"), None, "nor where it came from, query and all");
    }

    #[tokio::test]
    async fn an_upstream_call_never_reaches_link_local_even_by_a_redirect() {
        let app = axum::Router::new().route(
            "/go",
            axum::routing::get(|| async { axum::response::Redirect::temporary("http://[::ffff:169.254.169.254]/") }),
        );
        let at = crate::testing::serve(app).await;
        // However the client was made: a plugin's `Default` makes its own.
        for (made, client) in [("new", Client::new()), ("default", Client::default())] {
            // Cloud metadata lives at link-local addresses.
            let direct = client.get("http://169.254.169.254/latest/meta-data").send().await;
            assert!(direct.is_err_and(|e| e.0.contains("not allowed")), "{made}: directly");
            let bounced = client.get(format!("{at}/go")).send().await;
            assert!(bounced.is_err_and(|e| e.0.contains("not allowed")), "{made}: by a redirect");
        }
        assert!(crate::forbidden_ip("::ffff:169.254.169.254".parse().unwrap()));
        assert!(!crate::forbidden_ip("192.168.1.10".parse().unwrap()));
    }

    #[tokio::test]
    async fn a_public_client_never_reaches_a_private_address_even_by_a_redirect() {
        use crate::outbound::Reach;
        let at = crate::testing::serve(axum::Router::new().route("/", axum::routing::get(|| async { "ok" }))).await;
        let public = Client::builder().reach(Reach::Public).build();
        let direct = public.get("http://127.0.0.1:9/hook").send().await;
        assert!(direct.is_err_and(|e| e.0.contains("not allowed")), "an address written as one");
        let port = at.rsplit(':').next().unwrap();
        let named = public.get(format!("http://localhost:{port}/")).send().await;
        assert!(named.is_err_and(|e| e.0.contains("not allowed")), "a name, by where it resolves");
        assert_eq!(Client::new().get(format!("{at}/")).send().await.unwrap().text(), "ok", "upstream is the default");
        // A public first hop can't be served from loopback: its redirects are
        // judged as every hop is.
        let hop = |s: &str| reqwest::Url::parse(s).unwrap();
        assert!(!super::native::hop_allowed(&hop("http://10.0.0.5/"), Reach::Public, None));
        assert!(!super::native::hop_allowed(&hop("http://[::1]/"), Reach::Public, None));
        assert!(super::native::hop_allowed(&hop("http://10.0.0.5/"), Reach::Upstream, None));
        assert!(super::native::hop_allowed(&hop("https://93.184.216.34/"), Reach::Public, None));
    }

    #[tokio::test]
    async fn a_network_client_never_reaches_this_machine_or_metadata_even_by_a_redirect() {
        use crate::outbound::Reach;
        let at = crate::testing::serve(axum::Router::new().route("/", axum::routing::get(|| async { "ok" }))).await;
        let port = at.rsplit(':').next().unwrap();
        let network = Client::builder().reach(Reach::Network).build();
        for url in [
            format!("http://127.0.0.1:{port}/"),
            format!("http://localhost:{port}/"),
            "http://169.254.169.254/latest/meta-data".into(),
            "http://[fd00:ec2::254]/latest".into(),
        ] {
            let refused = network.get(&url).send().await;
            assert!(refused.is_err_and(|e| e.0.contains("not allowed")), "{url}");
        }
        // Every hop is judged as the first: a LAN address may be one, this
        // machine never.
        let hop = |s: &str| reqwest::Url::parse(s).unwrap();
        assert!(super::native::hop_allowed(&hop("http://192.168.1.10/favicon.ico"), Reach::Network, None));
        assert!(!super::native::hop_allowed(&hop("http://[::1]/"), Reach::Network, None));
        assert!(!super::native::hop_allowed(&hop("http://127.1/"), Reach::Network, None));
    }

    #[tokio::test]
    async fn a_client_fetches_only_from_urls_its_judge_passes_every_hop() {
        let app = axum::Router::new()
            .route("/file", axum::routing::get(|| async { "file" }))
            .route("/go", axum::routing::get(|| async { axum::response::Redirect::temporary("/file") }));
        let at = crate::testing::serve(app).await;
        let port = at.rsplit(':').next().unwrap().to_owned();
        // Two names for the fake: only `127.0.0.1` passes.
        let judged = Client::builder().only_where(|url: &str| url.starts_with("http://127.0.0.1:")).build();
        assert_eq!(judged.get(format!("http://127.0.0.1:{port}/go")).send().await.unwrap().text(), "file");
        let first = judged.get(format!("http://localhost:{port}/file")).send().await;
        assert!(first.is_err_and(|e| e.0.contains("not allowed")), "the first hop");
        let hop = axum::Router::new().route(
            "/go",
            axum::routing::get(move || {
                let to = format!("http://localhost:{port}/file");
                async move { axum::response::Redirect::temporary(&to) }
            }),
        );
        let bouncer = crate::testing::serve(hop).await;
        let bounced = judged.get(format!("{bouncer}/go")).send().await;
        assert!(bounced.is_err_and(|e| e.0.contains("not allowed")), "a redirect");
    }

    #[tokio::test]
    async fn a_streamed_answer_comes_as_it_arrives_and_a_stall_ends_it() {
        use std::time::Duration;
        let slow = |stall: bool| {
            let chunks = futures::stream::unfold(0u8, move |n| async move {
                match n {
                    0 => Some((Ok::<_, std::io::Error>(b"abc".to_vec()), 1)),
                    1 if stall => {
                        tokio::time::sleep(Duration::from_secs(30)).await;
                        None
                    }
                    1 => Some((Ok(b"def".to_vec()), 2)),
                    _ => None,
                }
            });
            axum::body::Body::from_stream(chunks)
        };
        let app = axum::Router::new()
            .route("/whole", axum::routing::get(move || async move { slow(false) }))
            .route("/stalls", axum::routing::get(move || async move { slow(true) }));
        let at = crate::testing::serve(app).await;

        let resp = Client::new().get(format!("{at}/whole")).send_streaming().await.unwrap();
        assert_eq!(resp.status(), 200);
        let mut chunks = resp.into_chunks();
        let mut got = Vec::new();
        while let Some(c) = chunks.recv().await {
            got.extend(c.unwrap());
        }
        assert_eq!(got, b"abcdef");

        // short: the stall it's to find takes as long
        let resp =
            Client::new().get(format!("{at}/stalls")).timeout(Duration::from_secs(3)).send_streaming().await.unwrap();
        let mut chunks = resp.into_chunks();
        assert_eq!(chunks.recv().await.unwrap().unwrap(), b"abc");
        let stalled = chunks.recv().await.unwrap();
        assert!(stalled.is_err_and(|e| e.contains("stalled")));
    }

    #[tokio::test]
    async fn a_download_streams_to_its_file_and_stops_at_the_cap() {
        let app = axum::Router::new()
            .route("/small", axum::routing::get(|| async { vec![b'a'; 1000] }))
            .route("/big", axum::routing::get(|| async { vec![b'b'; 64 * 1024] }))
            .route("/gone", axum::routing::get(|| async { axum::http::StatusCode::NOT_FOUND }));
        let at = crate::testing::serve(app).await;
        let tmp = crate::testing::TempDir::new("sdk-download");
        let dir = tmp.path();

        let small = dir.join("small.part");
        let progress = super::Progress::default();
        let got = Client::new().get(format!("{at}/small")).download_to(&small, Some(4096), &progress).await.unwrap();
        assert_eq!((got.status(), got.bytes()), (200, 1000));
        assert_eq!(std::fs::read(&small).unwrap().len(), 1000);
        assert_eq!((progress.written(), progress.total()), (1000, Some(1000)), "how far it got, of what was said");

        let big = dir.join("big.part");
        let over = Client::new().get(format!("{at}/big")).download_to(&big, Some(4096), &progress).await;
        assert!(over.is_err_and(|e| e.0.contains("4096")));
        assert!(!big.exists(), "nothing left of a refused download");

        let gone = dir.join("gone.part");
        let r = Client::new().get(format!("{at}/gone")).download_to(&gone, None, &progress).await.unwrap();
        assert_eq!(r.status(), 404);
        assert!(!gone.exists());
    }

    /// A download's file is written on a blocking thread, not the
    /// runtime's: a one-thread runtime starts one for it (an address
    /// written as one isn't resolved, so nothing else does).
    #[test]
    fn a_download_is_written_off_the_runtime() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let started = std::sync::Arc::new(AtomicUsize::new(0));
        let counted = started.clone();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .on_thread_start(move || {
                counted.fetch_add(1, SeqCst);
            })
            .build()
            .unwrap();
        let tmp = crate::testing::TempDir::new("sdk-download-blocking");
        let file = tmp.path().join("a.part");
        let (before, got) = rt.block_on(async {
            let app = axum::Router::new().route("/a", axum::routing::get(|| async { vec![b'a'; 1000] }));
            let at = crate::testing::serve(app).await;
            let before = started.load(SeqCst);
            let got = Client::new().get(format!("{at}/a")).download_to(&file, None, &super::Progress::default()).await;
            (before, got.unwrap().bytes())
        });
        assert_eq!(got, 1000);
        assert!(started.load(SeqCst) > before, "no blocking thread started");
    }

    #[test]
    fn a_range_is_one_span_of_the_file_or_refused() {
        assert_eq!(byte_range(None, 10), Ok(None));
        assert_eq!(byte_range(Some("bytes=2-5"), 10), Ok(Some((2, 5))));
        assert_eq!(byte_range(Some("bytes=4-"), 10), Ok(Some((4, 9))));
        assert_eq!(byte_range(Some("bytes=-3"), 10), Ok(Some((7, 9))));
        assert_eq!(byte_range(Some("bytes=8-100"), 10), Ok(Some((8, 9))), "cut to the file");
        assert_eq!(byte_range(Some("bytes=0-1,4-5"), 10), Ok(None), "several: the whole file");
        assert_eq!(byte_range(Some("bytes=10-"), 10), Err(()), "past the end");
        assert_eq!(byte_range(Some("bytes=5-2"), 10), Err(()));
        assert_eq!(byte_range(Some("bytes=x-"), 10), Err(()));
        assert_eq!(byte_range(Some("bytes=0-"), 0), Err(()), "an empty file has no range");
    }
}
