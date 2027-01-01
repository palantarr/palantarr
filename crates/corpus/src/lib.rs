//! Upstream-answer corpora: what an upstream really answered, recorded, and
//! served back to a plugin's tests as its upstream.
//!
//! A plugin keeps its corpus in `tests/upstream/`: `cases.json` (each case a
//! call, its input and the result expected of it) and `answers/` (one file per
//! request the cases make, with the upstream's answer). Its test starts an
//! [`Upstream`] over that folder, runs each case against it, and holds the
//! result to the case's `expect` with [`check`].
//!
//! With [`RECORD_ENV`] set to `"<url> <secret>"` of a live upstream, the
//! same test records instead: the [`Upstream`] passes each request through to
//! it, headers and body as they came (so any way of signing in works), keeps
//! the answer, and [`Upstream::finish`] replaces `answers/` with what was
//! asked this run. A read is kept by its method, path and query; a write
//! by its body too, so a case that changes the upstream goes last. The
//! secret and the upstream's address are taken out of every answer before it
//! is kept (or handed to the plugin), and so is any field the test names with
//! [`Upstream::hiding`] (what says where the recording was made). `tools/record-upstream.sh` seeds the
//! e2e suite's containers and records the corpora this way.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

mod many;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use palantarr_sdk::{
    ItemRef, http,
    integration::{Artwork, Brokered, Datasets, Integration, Requests, Views, Watching},
    testing::{self, Asked},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub use many::many;

/// `"<url> <secret> [<name>=<value>...]"` of a live upstream to record
/// from: the secret is what the plugin signs in with (an API key, a token, a
/// password); each named value is one the plugin is configured with that the
/// upstream made up (a user's id, say). See [`Upstream::value`].
pub const RECORD_ENV: &str = "PALANTARR_RECORD_UPSTREAM";

/// What stands in an answer for the secret it was recorded with.
pub const KEY_PLACEHOLDER: &str = "<api-key>";
/// The secret a replay signs in with, and what stands for the live one in a request.
const REPLAY_SECRET: &str = "recorded";
/// What stands in a recorded cookie for its value (a session).
pub const SESSION_PLACEHOLDER: &str = "<session>";

/// `name=value; attributes` with the value stood in for.
fn scrub_cookie(raw: &str) -> String {
    let (pair, attributes) = raw.split_once(';').map_or((raw, None), |(p, a)| (p, Some(a)));
    let name = pair.split_once('=').map_or(pair, |(n, _)| n).trim();
    match attributes {
        Some(a) => format!("{name}={SESSION_PLACEHOLDER};{a}"),
        None => format!("{name}={SESSION_PLACEHOLDER}"),
    }
}

/// What stands in an answer for a field [`Upstream::hiding`] names.
pub const HIDDEN_PLACEHOLDER: &str = "<hidden>";

/// What stands in an answer for the address it was recorded from.
pub const URL_PLACEHOLDER: &str = "http://upstream.invalid";

/// One case: a call, its input, and what its result must contain.
#[derive(Debug, Clone, Deserialize)]
pub struct Case {
    pub case: String,
    pub call: String,
    #[serde(default)]
    pub input: Value,
    pub expect: Value,
}

impl Case {
    /// Its input, as the call takes it.
    pub fn args<T: serde::de::DeserializeOwned>(&self) -> T {
        serde_json::from_value(self.input.clone()).unwrap_or_else(|e| panic!("{}: input: {e}", self.case))
    }
}

/// The cases in `<dir>/cases.json`.
pub fn cases(dir: impl AsRef<Path>) -> Vec<Case> {
    let path = dir.as_ref().join("cases.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A recorded answer: the request (method, path and its query sorted) and
/// what the upstream said.
#[derive(Debug, Clone, serde::Serialize, Deserialize)]
struct Answer {
    request: String,
    status: u16,
    /// Its cookies, each value stood in for by [`SESSION_PLACEHOLDER`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    set_cookie: Vec<String>,
    answer: Value,
}

impl Answer {
    fn of(request: &str, status: u16, answer: Value) -> Self {
        Answer { request: request.to_owned(), status, set_cookie: vec![], answer }
    }

    /// It, as the upstream's stand-in answers it.
    fn sent(&self) -> testing::Answer {
        let sent = testing::Answer::text("application/json", self.body()).with_status(self.status);
        self.set_cookie.iter().fold(sent, |sent, c| sent.with_header("set-cookie", c))
    }

    /// Its body as it was sent: text as text, anything else as JSON.
    fn body(&self) -> String {
        match &self.answer {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        }
    }
}

enum Mode {
    Replay,
    Record { target: String, key: String, named: Vec<(String, String)> },
}

/// What a recording keeps out of an answer it keeps.
#[derive(Clone)]
enum Left {
    /// A field's value, wherever it is, stood in for.
    Named(String),
    /// A dotted path from the root, left out.
    Path(String),
    /// The array at a dotted path from the root, only its entries `keep`
    /// says.
    Keeping(String, fn(&Value) -> bool),
}

impl From<&str> for Left {
    fn from(f: &str) -> Self {
        if f.contains('.') { Left::Path(f.to_owned()) } else { Left::Named(f.to_owned()) }
    }
}

struct Shared {
    mode: Mode,
    hidden: Mutex<Vec<Left>>,
    answers: Mutex<BTreeMap<String, Answer>>,
    asked: Mutex<Vec<String>>,
    missing: Mutex<Vec<String>>,
}

impl Shared {
    fn new(mode: Mode, answers: BTreeMap<String, Answer>) -> Self {
        Shared {
            mode,
            hidden: Mutex::new(vec![]),
            answers: Mutex::new(answers),
            asked: Mutex::new(vec![]),
            missing: Mutex::new(vec![]),
        }
    }
}

/// An upstream for a plugin's tests: its recorded answers, or a live one
/// recorded through (see the module docs).
pub struct Upstream {
    served: testing::Upstream,
    secret: String,
    answers_dir: PathBuf,
    shared: Arc<Shared>,
}

impl Upstream {
    /// Serves the answers in `<dir>/answers`, or records into it when
    /// [`RECORD_ENV`] is set.
    pub async fn start(dir: impl AsRef<Path>) -> Self {
        let answers_dir = dir.as_ref().join("answers");
        let (mode, secret) = match std::env::var(RECORD_ENV).ok().filter(|v| !v.trim().is_empty()) {
            Some(v) => {
                let mode = record_mode(&v)
                    .unwrap_or_else(|| panic!("{RECORD_ENV} is \"<url> <secret> [<name>=<value>...]\", not {v:?}"));
                let Mode::Record { key, .. } = &mode else { unreachable!() };
                let key = key.clone();
                (mode, key)
            }
            None => (Mode::Replay, REPLAY_SECRET.to_owned()),
        };
        let answers = if matches!(mode, Mode::Replay) { recorded_answers(&answers_dir) } else { BTreeMap::new() };
        let shared = Arc::new(Shared::new(mode, answers));
        let (serving, http) = (shared.clone(), http::Client::new());
        let served = testing::Upstream::serving(move |asked| {
            let (shared, http) = (serving.clone(), http.clone());
            async move { answer(asked, &shared, &http).await }
        })
        .await;
        Self { served, secret, answers_dir, shared }
    }

    /// Recording, keeps these fields' values out of every answer kept,
    /// wherever they are in it (the plugin is sent them as they came): for
    /// what an upstream says about the machine it runs on (its public
    /// address, say), or a session it hands out. A replay reads a hidden
    /// value as a string, so hide only what the plugin doesn't decode.
    /// A name with a dot is a path from the answer's root
    /// (`aggregate_credits.crew`; through an array, from each entry:
    /// `episodes.crew`), left out of what's kept altogether: for
    /// a part the plugin doesn't read and that shouldn't be kept (people's
    /// names it never uses), decoded by a replay as absent.
    pub fn hiding(self, fields: &[&str]) -> Self {
        self.shared.hidden.lock().unwrap().extend(fields.iter().map(|f| Left::from(*f)));
        self
    }

    /// Recording, keeps only the entries of the array at `path` (dotted,
    /// from the answer's root) that `keep` says, sending it on whole: for
    /// an upstream's long lists the plugin reads only part of (the people
    /// it takes), so what's kept is what's read.
    pub fn keeping(self, path: &str, keep: fn(&Value) -> bool) -> Self {
        self.shared.hidden.lock().unwrap().push(Left::Keeping(path.to_owned(), keep));
        self
    }

    /// Where the plugin reaches it.
    pub fn url(&self) -> &str {
        self.served.url()
    }

    /// The secret the plugin signs in with: the live one when recording.
    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// A value the upstream made up that the plugin is configured with:
    /// recording, the live one [`RECORD_ENV`] names, taken out of every
    /// request and answer for `recorded-<name>`; replaying, that stand-in.
    pub fn value(&self, name: &str) -> String {
        match &self.shared.mode {
            Mode::Replay => stand_in(name),
            Mode::Record { named, .. } => named
                .iter()
                .find(|(_, placeholder)| *placeholder == stand_in(name))
                .map(|(live, _)| live.clone())
                .unwrap_or_else(|| panic!("{RECORD_ENV} names no {name}=")),
        }
    }

    /// Whether this run records from a live upstream.
    pub fn recording(&self) -> bool {
        matches!(self.shared.mode, Mode::Record { .. })
    }

    /// Runs each of its folder's [`cases`] through `call`, then
    /// [`finish`](Self::finish)es and [`check`]s every result. A case's
    /// input names a made-up value by its stand-in (`recorded-<name>`):
    /// recording, it's given the live one.
    pub async fn hold(self, mut call: impl AsyncFnMut(&Case) -> Value) {
        let dir = self.answers_dir.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut results = vec![];
        for case in cases(&dir) {
            let asked = match &self.shared.mode {
                Mode::Record { named, .. } => Case { input: live(&case.input, named), ..case.clone() },
                Mode::Replay => case.clone(),
            };
            let got = call(&asked).await;
            results.push((case, got));
        }
        self.finish();
        check(&results);
    }

    /// Recording, replaces `answers/` with what was asked this run.
    /// Replaying, fails if a case asked for something never recorded.
    pub fn finish(self) {
        if self.recording() {
            // One left from before would pass for an answer of this run's.
            match std::fs::remove_dir_all(&self.answers_dir) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => panic!("{}: {e}", self.answers_dir.display()),
                _ => {}
            }
            std::fs::create_dir_all(&self.answers_dir).unwrap();
            for a in self.shared.answers.lock().unwrap().values() {
                let path = self.answers_dir.join(format!("{}.json", file_name(&a.request)));
                let mut text = serde_json::to_string_pretty(a).unwrap();
                text.push('\n');
                std::fs::write(&path, text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            }
        } else {
            let missing = self.shared.missing.lock().unwrap();
            assert!(missing.is_empty(), "no recorded answer for: {missing:#?} (re-record: tools/record-upstream.sh)");
        }
    }

    /// Every request asked of it so far, in order.
    pub fn asked(&self) -> Vec<String> {
        self.shared.asked.lock().unwrap().clone()
    }
}

/// The answers kept in `dir`, by their request.
fn recorded_answers(dir: &Path) -> BTreeMap<String, Answer> {
    let mut answers = BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|x| x == "json") {
            let text = std::fs::read_to_string(&path).unwrap();
            let a: Answer = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            answers.insert(a.request.clone(), a);
        }
    }
    answers
}

/// A request's key: its method, path and query pairs in order.
fn request_key(method: &str, target: &str) -> String {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut pairs: Vec<&str> = query.split('&').filter(|p| !p.is_empty()).collect();
    pairs.sort_unstable();
    if pairs.is_empty() { format!("{method} {path}") } else { format!("{method} {path}?{}", pairs.join("&")) }
}

/// A write's key with its body, its whitespace made one space: writes to
/// one place told apart by what each sends.
fn with_body(request: &str, body: &[u8]) -> String {
    let body = String::from_utf8_lossy(body);
    let body = palantarr_sdk::collapse_whitespace(&body);
    if body.is_empty() { request.to_owned() } else { format!("{request} {body}") }
}

/// A recorded request's key: as replay will ask it, with the secret and named values stood in for.
fn recorded_key(method: &str, target: &str, key: &str, named: &[(String, String)]) -> String {
    request_key(method, &stand_ins(target, named).replace(key, REPLAY_SECRET))
}

/// A file name for a request: readable, and distinct where requests are.
fn file_name(request: &str) -> String {
    let request = request.strip_prefix("GET ").unwrap_or(request);
    // The root is named, or its file would be hidden.
    let request = match request.split_once('/') {
        Some((method, rest)) if rest.is_empty() || rest.starts_with('?') => format!("{method}/root{rest}"),
        _ => request.to_owned(),
    };
    let request = request.as_str();
    let mut slug = String::new();
    for ch in request.trim_start_matches('/').chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    if slug.len() <= 80 {
        return slug.to_owned();
    }
    // FNV-1a, so a long request's name stays the same from run to run.
    let hash = request.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{}-{:08x}", slug[..80].trim_end_matches('-'), hash as u32)
}

/// What stands in for a named value: plain, so it keeps its place in a path.
fn stand_in(name: &str) -> String {
    format!("recorded-{name}")
}

/// `"<url> <secret> [<name>=<value>...]"`, as a recording; each named value
/// kept as `(live, stand-in)`.
fn record_mode(v: &str) -> Option<Mode> {
    let mut words = v.split_whitespace();
    let target = words.next()?.trim_end_matches('/').to_owned();
    let key = words.next()?.to_owned();
    let named = words
        .map(|w| w.split_once('=').map(|(name, live)| (live.to_owned(), stand_in(name))))
        .collect::<Option<Vec<_>>>()?;
    Some(Mode::Record { target, key, named })
}

/// Each named value's stand-in for its live one.
fn stand_ins(text: &str, named: &[(String, String)]) -> String {
    named.iter().fold(text.to_owned(), |t, (live, placeholder)| t.replace(live, placeholder))
}

/// Each stand-in's live value in its place.
fn live_of(text: &str, named: &[(String, String)]) -> String {
    named.iter().fold(text.to_owned(), |t, (live, placeholder)| t.replace(placeholder, live))
}

/// A case's input with each named value's live one for its stand-in.
fn live(input: &Value, named: &[(String, String)]) -> Value {
    match input {
        Value::String(s) => Value::String(live_of(s, named)),
        Value::Array(a) => Value::Array(a.iter().map(|x| live(x, named)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), live(x, named))).collect()),
        other => other.clone(),
    }
}

/// Takes the key and the address out of a recorded answer.
fn scrub(text: &str, target: &str, key: &str) -> String {
    let mut out = text.replace(key, KEY_PLACEHOLDER).replace(target, URL_PLACEHOLDER);
    if let Some(host) = target.split_once("://").map(|(_, h)| h) {
        out = out.replace(host, URL_PLACEHOLDER.trim_start_matches("http://"));
    }
    out
}

/// A live answer as it's kept, scrubbed, and as it's sent on: the same,
/// but with its cookies and hidden fields, for the plugin's session to go on working.
fn recorded(
    request: &str,
    status: u16,
    text: &str,
    cookies: Vec<String>,
    (upstream, secret, hidden): (&str, &str, &[Left]),
) -> (Answer, Answer) {
    let text = scrub(text, upstream, secret);
    let answer: Value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    let mut hidden_answer = answer.clone();
    hide(&mut hidden_answer, hidden);
    let kept = Answer {
        set_cookie: cookies.iter().map(|c| scrub_cookie(c)).collect(),
        ..Answer::of(request, status, hidden_answer)
    };
    let sent = Answer { set_cookie: cookies, ..Answer::of(request, status, answer) };
    (kept, sent)
}

/// Keeps out of `v` what `left` says.
fn hide(v: &mut Value, left: &[Left]) {
    let mut names = vec![];
    for l in left {
        match l {
            Left::Named(n) => names.push(n.clone()),
            Left::Path(p) => leave_out(v, p),
            Left::Keeping(p, keep) => each_at(v, p, &mut |at| {
                if let Value::Array(a) = at {
                    a.retain(keep);
                }
            }),
        }
    }
    hide_named(v, &names);
}

/// Runs `f` on everywhere a dotted path from the root leads: a step into
/// an array of objects is a step into each of them (`episodes.crew`).
fn each_at(v: &mut Value, path: &str, f: &mut impl FnMut(&mut Value)) {
    let (key, rest) = path.split_once('.').map_or((path, None), |(k, r)| (k, Some(r)));
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| each_at(x, path, f)),
        Value::Object(o) => match (o.get_mut(key), rest) {
            (Some(next), Some(rest)) => each_at(next, rest, f),
            (Some(next), None) => f(next),
            (None, _) => {}
        },
        _ => {}
    }
}

/// Removes `path`'s last key from wherever its others lead.
fn leave_out(v: &mut Value, path: &str) {
    let (parent, last) = path.rsplit_once('.').expect("a path has a dot");
    each_at(v, parent, &mut |at| match at {
        Value::Object(o) => {
            o.remove(last);
        }
        Value::Array(a) => a.iter_mut().filter_map(Value::as_object_mut).for_each(|o| {
            o.remove(last);
        }),
        _ => {}
    });
}

fn hide_named(v: &mut Value, fields: &[String]) {
    match v {
        Value::Object(o) => {
            for (k, x) in o.iter_mut() {
                if fields.contains(k) {
                    *x = json!(HIDDEN_PLACEHOLDER);
                } else {
                    hide_named(x, fields);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| hide_named(x, fields)),
        _ => {}
    }
}

/// Headers about the connection, not the request: not passed on.
const HOP_BY_HOP: [&str; 5] = ["host", "content-length", "connection", "transfer-encoding", "accept-encoding"];

async fn answer(asked: Asked, shared: &Shared, http: &http::Client) -> testing::Answer {
    let request = key_of(shared, &asked);
    shared.asked.lock().unwrap().push(request.clone());
    let found = shared.answers.lock().unwrap().get(&request).cloned();
    let a = match (found, &shared.mode) {
        (Some(a), _) => a,
        (None, Mode::Replay) => {
            shared.missing.lock().unwrap().push(request.clone());
            Answer::of(&request, 501, json!({ "message": format!("no recorded answer for {request}") }))
        }
        (None, Mode::Record { target, key, named }) => record(asked, request, shared, http, (target, key, named)).await,
    };
    a.sent()
}

/// Where a request asked: its path and query.
fn target_of(asked: &Asked) -> String {
    if asked.query.is_empty() { asked.path.clone() } else { format!("{}?{}", asked.path, asked.query) }
}

/// The key a request's answer is kept under: a read's method, path and
/// query, a write's with its body; recording, with the secret and named
/// values stood in for, as replay will ask it.
fn key_of(shared: &Shared, asked: &Asked) -> String {
    let target = target_of(asked);
    let request = match &shared.mode {
        Mode::Record { key, named, .. } => recorded_key(&asked.method, &target, key, named),
        Mode::Replay => request_key(&asked.method, &target),
    };
    if matches!(asked.method.as_str(), "GET" | "HEAD") {
        return request;
    }
    let text = String::from_utf8_lossy(&asked.body);
    let text = match &shared.mode {
        Mode::Record { key, named, .. } => stand_ins(&text, named).replace(key.as_str(), REPLAY_SECRET),
        Mode::Replay => text.into_owned(),
    };
    with_body(&request, text.as_bytes())
}

/// Recording: passes the request on to the live upstream, keeps its answer
/// (scrubbed) under `request`, and sends it on. A stand-in the plugin read
/// in an answer is asked for as what it stands for.
async fn record(
    asked: Asked,
    request: String,
    shared: &Shared,
    http: &http::Client,
    (upstream, secret, named): (&str, &str, &[(String, String)]),
) -> Answer {
    let Some(verb) = recorded_method(&asked.method) else {
        return Answer::of(&request, 405, json!({ "message": format!("{} is not recorded", asked.method) }));
    };
    let mut req = http
        .request(verb, format!("{upstream}{}", live_of(&target_of(&asked), named)))
        .timeout(Duration::from_secs(120));
    for (k, v) in asked.headers.into_iter().filter(|(k, _)| !HOP_BY_HOP.contains(&k.as_str())) {
        req = req.header(k, v);
    }
    if !asked.body.is_empty() {
        req = req.body(match String::from_utf8(asked.body) {
            Ok(text) => live_of(&text, named).into_bytes(),
            Err(not_text) => not_text.into_bytes(),
        });
    }
    let (kept, sent) = match req.send().await {
        Ok(r) => {
            let hidden = shared.hidden.lock().unwrap().clone();
            let cookies = r.headers_all("set-cookie").into_iter().map(str::to_owned).collect();
            recorded(&request, r.status(), &stand_ins(&r.text(), named), cookies, (upstream, secret, &hidden))
        }
        Err(e) => {
            let a = Answer::of(&request, 502, json!({ "message": e.to_string() }));
            (a.clone(), a)
        }
    };
    shared.answers.lock().unwrap().insert(request, kept);
    sent
}

/// The methods a recording passes on.
fn recorded_method(method: &str) -> Option<http::Method> {
    match method {
        "GET" => Some(http::Method::Get),
        "POST" => Some(http::Method::Post),
        "PUT" => Some(http::Method::Put),
        "DELETE" => Some(http::Method::Delete),
        _ => None,
    }
}

/// Where `got` differs from `expect`: every key `expect` names must be in
/// `got` with what it holds (a `null` matches one left out), arrays alike in
/// length and item by item (or, ending in `"..."`, those first and any
/// more), scalars equal. Keys `expect` leaves out are not
/// looked at, so a case pins what it means to and no more.
pub fn differences(expect: &Value, got: &Value) -> Vec<String> {
    let mut out = vec![];
    diff(expect, got, "$", &mut out);
    out
}

fn diff(expect: &Value, got: &Value, at: &str, out: &mut Vec<String>) {
    match (expect, got) {
        (Value::Object(e), Value::Object(g)) => {
            for (k, ev) in e {
                match g.get(k) {
                    Some(gv) => diff(ev, gv, &format!("{at}.{k}"), out),
                    None if ev.is_null() => {}
                    None => out.push(format!("{at}.{k}: missing, expected {ev}")),
                }
            }
        }
        (Value::Array(e), Value::Array(g)) => {
            // A last `"..."`: these first, and any more after them.
            let (e, open) = match e.split_last() {
                Some((last, first)) if last == "..." => (first, true),
                _ => (&e[..], false),
            };
            if open && g.len() < e.len() {
                out.push(format!("{at}: {} items, expected at least {}", g.len(), e.len()));
            } else if !open && g.len() != e.len() {
                out.push(format!("{at}: {} items, expected {}", g.len(), e.len()));
            }
            for (i, (ev, gv)) in e.iter().zip(g).enumerate() {
                diff(ev, gv, &format!("{at}[{i}]"), out);
            }
        }
        (Value::Number(e), Value::Number(g)) if e.as_f64() == g.as_f64() => {}
        (e, g) if e == g => {}
        (e, g) => out.push(format!("{at}: {g}, expected {e}")),
    }
}

/// Holds each case's result to its `expect`, failing with every difference
/// (and the whole result, to label a new case from).
pub fn check(results: &[(Case, Value)]) {
    let mut failures = vec![];
    for (case, got) in results {
        let diffs = differences(&case.expect, got);
        if !diffs.is_empty() {
            failures.push(format!(
                "{} ({}):\n  {}\n  got: {}",
                case.case,
                case.call,
                diffs.join("\n  "),
                serde_json::to_string_pretty(got).unwrap()
            ));
        }
    }
    assert!(failures.is_empty(), "{} case(s) failed:\n{}", failures.len(), failures.join("\n\n"));
}

/// The `media.available` a case's input describes: `{"media_type", "arrived"}`,
/// `arrived` a [`MediaAvailable`](palantarr_sdk::events::MediaAvailable).
pub fn arrival(input: &Value) -> palantarr_sdk::PluginEvent {
    use palantarr_sdk::events::{MEDIA_AVAILABLE, MediaAvailable};
    let arrived: MediaAvailable = serde_json::from_value(input["arrived"].clone()).expect("arrived");
    let mut event = palantarr_sdk::EmitEvent::of(MEDIA_AVAILABLE, "", "1", &arrived);
    event.media_type = input["media_type"].as_str().map(str::to_owned);
    event.stamped("1".into(), "a-manager")
}

/// What the integration `p` answers a case's call with, with the settings
/// `c`: `check.<id>`, a view, a request, a dataset, artwork, `discover`,
/// `discover.personal`, `progress`, or any other capability it offers through the broker.
pub async fn answered<P>(p: &P, c: &P::Config, case: &Case) -> Value
where
    P: Integration + Views + Requests + Datasets + Artwork + Watching + Brokered,
{
    if let Some(id) = case.call.strip_prefix("check.") {
        return json!(p.checked(c, id).await);
    }
    match case.call.as_str() {
        "calendar" => outcome(p.calendar(c, case.args()).await),
        "library" => outcome(p.library(c, case.args()).await),
        "search" => outcome(p.search(c, case.args()).await),
        "item" => {
            let i: ItemRef = case.args();
            outcome(p.item(c, &i.media_type, &i.item_id).await)
        }
        "fill" => outcome(p.fill(c, &case.args::<String>(), Default::default()).await),
        "request" => outcome(p.request(c, case.args()).await),
        "request_status" => outcome(p.request_status(c, case.args()).await),
        "dataset" => outcome(p.dataset(c, &case.args::<String>()).await),
        "artwork_resolve" => outcome(p.artwork_resolve(c, case.args()).await),
        "discover" => outcome(p.discover(c, case.input.clone()).await),
        "discover.personal" => outcome(p.discover_personal(c, case.input.clone()).await),
        "progress" => outcome(p.progress(c, case.input.clone()).await),
        capability => outcome(p.capability(c, capability, case.input.clone()).await),
    }
}

/// A call's result as a case holds it: its value, or `{"error": ...}`.
pub fn outcome<T: serde::Serialize, E: std::fmt::Display>(r: Result<T, E>) -> Value {
    match r {
        Ok(v) => serde_json::to_value(v).unwrap(),
        Err(e) => json!({ "error": e.to_string() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asking(method: &str, path: &str, query: &str, headers: &[(&str, &str)], body: &str) -> Asked {
        Asked {
            method: method.into(),
            path: path.into(),
            query: query.into(),
            headers: headers.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
            body: body.as_bytes().to_vec(),
        }
    }

    fn recording(live: &str) -> Shared {
        Shared::new(record_mode(&format!("{live} s3cret user=ab12")).unwrap(), BTreeMap::new())
    }

    fn body(a: &testing::Answer) -> Value {
        serde_json::from_slice(&a.body).unwrap()
    }

    #[tokio::test]
    async fn a_replay_answers_what_was_recorded_and_notes_what_wasnt() {
        let kept = Answer {
            set_cookie: vec!["SID=<session>".into()],
            ..Answer::of("GET /api/movie?a=1&b=2", 201, json!({ "id": 1 }))
        };
        let shared = Shared::new(Mode::Replay, BTreeMap::from([(kept.request.clone(), kept)]));
        let http = http::Client::new();

        let a = answer(asking("GET", "/api/movie", "b=2&a=1", &[], ""), &shared, &http).await;
        assert_eq!((a.status, body(&a)), (201, json!({ "id": 1 })), "found by its sorted query");
        assert_eq!(a.headers, [("set-cookie".to_owned(), "SID=<session>".to_owned())]);

        let a = answer(asking("DELETE", "/api/movie/1", "", &[], ""), &shared, &http).await;
        assert_eq!(a.status, 501);
        assert_eq!(body(&a)["message"], "no recorded answer for DELETE /api/movie/1");
        assert_eq!(*shared.missing.lock().unwrap(), ["DELETE /api/movie/1"]);
        assert_eq!(*shared.asked.lock().unwrap(), ["GET /api/movie?a=1&b=2", "DELETE /api/movie/1"]);
    }

    #[tokio::test]
    async fn holding_runs_each_case_and_checks_what_it_gave() {
        let tmp = testing::TempDir::new("corpus-hold");
        let dir = tmp.path();
        std::fs::create_dir_all(dir.join("answers")).unwrap();
        let cases = json!([
            { "case": "one", "call": "echo", "input": { "n": 1 }, "expect": { "n": 1 } },
            { "case": "two", "call": "echo", "input": { "n": 2, "more": true }, "expect": { "n": 2 } },
        ]);
        std::fs::write(dir.join("cases.json"), cases.to_string()).unwrap();
        let mut ran = vec![];
        Upstream::start(dir)
            .await
            .hold(async |c: &Case| {
                ran.push(c.case.clone());
                c.input.clone()
            })
            .await;
        assert_eq!(ran, ["one", "two"]);
    }

    #[tokio::test]
    async fn a_replay_tells_writes_apart_by_their_body() {
        let kept = Answer::of("POST /games where id = 1;", 200, json!([{ "id": 1 }]));
        let read = Answer::of("GET /games", 200, json!([]));
        let shared =
            Shared::new(Mode::Replay, BTreeMap::from([(kept.request.clone(), kept), (read.request.clone(), read)]));
        let http = http::Client::new();
        let a = answer(asking("POST", "/games", "", &[], "where  id = 1;\n"), &shared, &http).await;
        assert_eq!(body(&a), json!([{ "id": 1 }]));
        for (method, other) in [("POST", "where id = 2;"), ("POST", ""), ("PUT", "where id = 1;")] {
            let a = answer(asking(method, "/games", "", &[], other), &shared, &http).await;
            assert_eq!(a.status, 501, "{method} {other:?}");
        }
        let a = answer(asking("GET", "/games", "", &[], "ignored"), &shared, &http).await;
        assert_eq!(a.status, 200, "a read by its path and query alone");
    }

    #[tokio::test]
    async fn recording_passes_a_request_on_and_keeps_it_as_replay_will_ask() {
        let live = testing::Upstream::start(|asked| {
            testing::Answer::json(json!({
                "user": "ab12",
                "key": "s3cret",
                "body": asked.text(),
                "auth": asked.header("x-api-key"),
                "host_passed_on": asked.header("x-forwarded-host"),
            }))
            .with_status(202)
            .with_header("set-cookie", "SID=live; HttpOnly")
        })
        .await;
        let shared = recording(live.url());
        *shared.hidden.lock().unwrap() = vec!["user".into()];
        let http = http::Client::new();
        let asked = asking(
            "POST",
            "/users/ab12/items",
            "apiKey=s3cret",
            &[("x-api-key", "s3cret"), ("host", "somewhere.else"), ("accept-encoding", "br")],
            "{\"q\":1}",
        );

        let sent = answer(asked, &shared, &http).await;
        assert_eq!(sent.status, 202);
        assert_eq!(sent.headers, [("set-cookie".to_owned(), "SID=live; HttpOnly".to_owned())]);
        assert_eq!(
            body(&sent),
            json!({ "user": "recorded-user", "key": KEY_PLACEHOLDER, "body": "{\"q\":1}", "auth": KEY_PLACEHOLDER,
                    "host_passed_on": null }),
            "the plugin is sent what it was, the secret and named values stood in for"
        );
        let live_asked = live.asked();
        assert_eq!(live_asked.len(), 1);
        assert_eq!((live_asked[0].path.as_str(), live_asked[0].query.as_str()), ("/users/ab12/items", "apiKey=s3cret"));
        assert_ne!(live_asked[0].header("host"), Some("somewhere.else"), "a connection's headers aren't passed on");
        assert_ne!(live_asked[0].header("accept-encoding"), Some("br"));

        let key = r#"POST /users/recorded-user/items?apiKey=recorded {"q":1}"#;
        let answers = shared.answers.lock().unwrap().clone();
        let kept = &answers[key];
        assert_eq!(kept.status, 202);
        assert_eq!(kept.set_cookie, ["SID=<session>; HttpOnly"]);
        assert_eq!(kept.answer["user"], HIDDEN_PLACEHOLDER);
        assert_eq!(kept.answer["key"], KEY_PLACEHOLDER);

        let again = asking("POST", "/users/ab12/items", "apiKey=s3cret", &[], "{\"q\":1}");
        assert_eq!(answer(again, &shared, &http).await.status, 202);
        assert_eq!(live.asked().len(), 1, "asked again, it's answered from what was kept");
    }

    #[tokio::test]
    async fn recording_a_write_stands_in_for_the_secret_in_its_body() {
        let live = testing::Upstream::start(|_| testing::Answer::json(json!([]))).await;
        let shared = recording(live.url());
        let http = http::Client::new();
        answer(asking("POST", "/q", "", &[], "user ab12 key s3cret"), &shared, &http).await;
        assert_eq!(*shared.asked.lock().unwrap(), ["POST /q user recorded-user key recorded"]);
        assert_eq!(live.asked()[0].text(), "user ab12 key s3cret", "passed on as it came");
    }

    #[tokio::test]
    async fn recording_asks_for_what_a_stand_in_read_in_an_answer_stands_for() {
        let live = testing::Upstream::start(|_| testing::Answer::json(json!([]))).await;
        let shared = recording(live.url());
        let http = http::Client::new();
        answer(asking("POST", "/users/recorded-user", "", &[], "of recorded-user"), &shared, &http).await;
        assert_eq!(*shared.asked.lock().unwrap(), ["POST /users/recorded-user of recorded-user"]);
        let asked = live.asked();
        assert_eq!((asked[0].path.as_str(), asked[0].text().as_ref()), ("/users/ab12", "of ab12"));
    }

    #[tokio::test]
    async fn recording_says_what_it_cant_pass_on() {
        let http = http::Client::new();
        let shared = recording("http://127.0.0.1:1");
        let a = answer(asking("PATCH", "/x", "", &[], ""), &shared, &http).await;
        assert_eq!((a.status, body(&a)["message"].as_str()), (405, Some("PATCH is not recorded")));
        assert!(shared.answers.lock().unwrap().is_empty(), "nothing kept");

        let a = answer(asking("GET", "/x", "", &[], ""), &shared, &http).await;
        assert_eq!(a.status, 502, "the live upstream unreachable");
        assert!(body(&a)["message"].is_string());
        assert_eq!(shared.answers.lock().unwrap()["GET /x"].status, 502);
    }

    #[test]
    fn a_live_session_reaches_the_plugin_and_is_kept_without_its_value() {
        let (kept, sent) = recorded(
            "POST /login",
            200,
            "Ok. http://127.0.0.1:5555 s3cret",
            vec!["SID=abc123; HttpOnly".into()],
            ("http://127.0.0.1:5555", "s3cret", &[]),
        );
        assert_eq!(sent.set_cookie, ["SID=abc123; HttpOnly"]);
        assert_eq!(kept.set_cookie, ["SID=<session>; HttpOnly"]);
        assert_eq!(kept.body(), "Ok. http://upstream.invalid <api-key>");
        assert_eq!(sent.body(), kept.body());
    }

    #[test]
    fn a_named_value_is_recorded_as_its_stand_in() {
        let Some(Mode::Record { target, key, named }) = record_mode("http://h:1/ s3cret user=ab12 lib=7f") else {
            panic!("not a recording")
        };
        assert_eq!((target.as_str(), key.as_str()), ("http://h:1", "s3cret"));
        assert_eq!(
            stand_ins("/Users/ab12/Items?ParentId=7f", &named),
            "/Users/recorded-user/Items?ParentId=recorded-lib"
        );
        assert!(record_mode("http://h:1 s3cret user").is_none());
        assert!(record_mode("http://h:1").is_none());
    }

    #[test]
    fn recording_a_case_names_a_made_up_value_by_its_stand_in() {
        let Some(Mode::Record { named, .. }) = record_mode("http://h:1 s3cret job=nzo_x1") else {
            panic!("not a recording")
        };
        let input = json!({ "id": "recorded-job", "ids": ["recorded-job/2"], "n": 1 });
        assert_eq!(live(&input, &named), json!({ "id": "nzo_x1", "ids": ["nzo_x1/2"], "n": 1 }));
    }

    #[test]
    fn a_hidden_field_is_hidden_wherever_it_is() {
        let (kept, sent) = recorded(
            "GET /x",
            200,
            r#"{"ip":"192.0.2.7","peers":[{"ip":"192.0.2.8","port":1}]}"#,
            vec![],
            ("http://127.0.0.1:5555", "s3cret", &["ip".into()]),
        );
        assert_eq!(kept.answer, json!({ "ip": "<hidden>", "peers": [{ "ip": "<hidden>", "port": 1 }] }));
        // Sent on as it came, like a session, for the plugin to go on working.
        assert_eq!(sent.answer, json!({ "ip": "192.0.2.7", "peers": [{ "ip": "192.0.2.8", "port": 1 }] }));
    }

    #[test]
    fn a_path_is_left_out_of_what_is_kept_and_sent_whole() {
        let (kept, sent) = recorded(
            "GET /x",
            200,
            r#"{"credits":{"cast":["A"],"crew":["B"]},"crew":["C"]}"#,
            vec![],
            ("http://127.0.0.1:5555", "s3cret", &["credits.crew".into()]),
        );
        // Only that path: a replay decodes it as absent, not as a placeholder.
        assert_eq!(kept.answer, json!({ "credits": { "cast": ["A"] }, "crew": ["C"] }));
        assert_eq!(sent.answer, json!({ "credits": { "cast": ["A"], "crew": ["B"] }, "crew": ["C"] }));
    }

    #[test]
    fn a_path_through_an_array_is_left_out_of_each_entry() {
        let (kept, _) = recorded(
            "GET /x",
            200,
            r#"{"episodes":[{"name":"A","crew":["B"]},{"name":"C"},{"name":"D","crew":["E"]}]}"#,
            vec![],
            ("http://127.0.0.1:5555", "s3cret", &["episodes.crew".into()]),
        );
        assert_eq!(kept.answer, json!({ "episodes": [{ "name": "A" }, { "name": "C" }, { "name": "D" }] }));
    }

    #[test]
    fn an_array_keeps_only_what_its_keep_says_and_is_sent_whole() {
        let keep: Left = Left::Keeping("credits.cast".into(), |m| m["order"].as_u64() < Some(2));
        let (kept, sent) = recorded(
            "GET /x",
            200,
            r#"{"credits":{"cast":[{"order":0},{"order":5},{"order":1}]}}"#,
            vec![],
            ("http://127.0.0.1:5555", "s3cret", &[keep]),
        );
        assert_eq!(kept.answer, json!({ "credits": { "cast": [{ "order": 0 }, { "order": 1 }] } }));
        assert_eq!(sent.answer["credits"]["cast"].as_array().map(Vec::len), Some(3));
    }

    #[test]
    fn a_cookie_is_kept_without_its_value_and_text_is_sent_as_text() {
        assert_eq!(scrub_cookie("SID=abc123; HttpOnly; Path=/"), "SID=<session>; HttpOnly; Path=/");
        assert_eq!(scrub_cookie("QBT_SID_8080=v53"), "QBT_SID_8080=<session>");
        assert_eq!(Answer::of("POST /login", 200, json!("Ok.")).body(), "Ok.");
        assert_eq!(Answer::of("GET /x", 200, json!({ "a": 1 })).body(), r#"{"a":1}"#);
    }

    #[test]
    fn a_recorded_request_is_keyed_by_the_secret_replay_signs_in_with() {
        let Some(Mode::Record { key, named, .. }) = record_mode("http://h:1 s3cret user=ab12") else {
            panic!("not a recording")
        };
        let recorded = recorded_key("POST", "/auth?apiKey=s3cret&user=ab12", &key, &named);
        assert_eq!(recorded, request_key("POST", "/auth?apiKey=recorded&user=recorded-user"));
        assert!(!file_name(&recorded).contains("s3cret"));
    }

    #[test]
    fn a_request_is_keyed_by_its_path_and_sorted_query() {
        assert_eq!(request_key("GET", "/api/v3/movie"), "GET /api/v3/movie");
        assert_eq!(
            request_key("GET", "/api/v3/queue?page=1&includeMovie=true"),
            "GET /api/v3/queue?includeMovie=true&page=1"
        );
    }

    #[test]
    fn file_names_are_readable_and_long_ones_stay_distinct() {
        assert_eq!(file_name("GET /api/v3/movie/lookup?term=The%20Matrix"), "api-v3-movie-lookup-term-the-20matrix");
        let a = file_name(&format!("GET /api/v3/x?{}", "a".repeat(100)));
        let b = file_name(&format!("GET /api/v3/x?{}", "b".repeat(100)));
        assert_ne!(a, b);
        assert!(a.len() < 100);
    }

    #[test]
    fn a_body_tells_apart_requests_to_one_place() {
        // An API that takes its query in the body (all of them POST /games).
        let search = with_body("POST /games", b"search \"zelda\";\nlimit 5;");
        assert_eq!(search, "POST /games search \"zelda\"; limit 5;");
        assert_ne!(search, with_body("POST /games", b"where id = 1;"));
        assert_eq!(with_body("GET /x", b""), "GET /x");
    }

    #[test]
    fn the_root_has_a_name_too() {
        // An empty name is a hidden file, never read back.
        assert_eq!(file_name("GET /"), "root");
        assert_eq!(file_name("POST /"), "post-root");
    }

    #[test]
    fn the_key_and_address_are_scrubbed() {
        let got = scrub(
            r#"{"apiKey":"s3cret","url":"http://127.0.0.1:5555/x","host":"127.0.0.1:5555"}"#,
            "http://127.0.0.1:5555",
            "s3cret",
        );
        assert_eq!(got, r#"{"apiKey":"<api-key>","url":"http://upstream.invalid/x","host":"upstream.invalid"}"#);
    }

    #[test]
    fn expect_pins_only_what_it_names() {
        let got = json!({ "id": "603", "title": "The Matrix", "year": 1999, "fields": { "runtime": 136 } });
        assert!(differences(&json!({ "id": "603", "fields": {} }), &got).is_empty());
        assert!(differences(&json!({ "gone": null }), &got).is_empty());
        assert_eq!(differences(&json!({ "year": 2000 }), &got), vec!["$.year: 1999, expected 2000"]);
        assert_eq!(differences(&json!([1, 2]), &json!([1])), vec!["$: 1 items, expected 2"]);
        assert!(differences(&json!([1, "..."]), &json!([1, 2, 3])).is_empty());
        assert_eq!(differences(&json!([1, 2, "..."]), &json!([1])), vec!["$: 1 items, expected at least 2"]);
        assert!(differences(&json!(8.0), &json!(8)).is_empty());
    }
}
