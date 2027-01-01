//! `palantarr`: the app's API from a terminal. It reads what the web app
//! reads: media (search, the library, the calendar) through the public media
//! API (`/api/media/v1`), as any outside app does, and the rest through the
//! server's `/api/v1`. It knows no media type or plugin of its own: what it
//! prints is whatever the server's plugins answered.
//!
//! Behind a login, the server is reached through the login proxy: with a
//! login of the CLI's own (`palantarr login`, the device flow, see
//! [`login`]), or a signed-in browser's session cookie (`--cookie`).

pub mod login;

use std::{fmt::Write as _, time::Duration};

use chrono::{Days, Utc};
use clap::{Parser, Subcommand};
use serde_json::Value;

/// The server's own API: health, who you are, plugins, the Doctor.
const API: &str = "/api/v1";
/// The public media API: what outside scripts and apps read media through.
const MEDIA_API: &str = "/api/media/v1";

#[derive(Parser)]
#[command(name = "palantarr", version, about = "palantarr's API from a terminal")]
pub struct Cli {
    /// The server, as a browser reaches it.
    #[arg(long, env = "PALANTARR_URL", default_value = "http://localhost:8080", global = true)]
    pub server: String,
    /// Behind a login: the login proxy's session cookie, `name=value`, as a
    /// signed-in browser has it.
    #[arg(long, env = "PALANTARR_COOKIE", hide_env_values = true, global = true)]
    pub cookie: Option<String>,
    /// Print the server's answer as JSON.
    #[arg(long, global = true)]
    pub json: bool,
    /// Where logins are kept (the user's config directory by default).
    #[arg(long, env = "PALANTARR_CLI_LOGINS", global = true, hide = true)]
    pub logins: Option<std::path::PathBuf>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Sign in to the server's identity provider, by the device flow: you
    /// approve a code in any browser. The login is kept for this server.
    Login {
        /// The identity provider (for the chart's bundled Dex, the server's
        /// address followed by /dex).
        #[arg(long, env = "PALANTARR_ISSUER")]
        issuer: String,
        /// The CLI's client at the provider (one of the chart's `auth.bearerTokens.audiences`).
        #[arg(long, default_value = "palantarr-cli")]
        client_id: String,
    },
    /// Forget this server's login.
    Logout,
    /// Whether the server answers, and its version.
    Health,
    /// Who the server takes you for.
    Me,
    /// What the plugins find for some text.
    Search {
        text: String,
        /// Only these media types (comma-separated).
        #[arg(long = "type")]
        types: Option<String>,
    },
    /// The merged library, a page at a time.
    Library {
        /// Only these media types (comma-separated).
        #[arg(long = "type")]
        types: Option<String>,
        /// In the title, subtitle, overview or a text or tags field.
        #[arg(long)]
        q: Option<String>,
        /// Only what's on hand.
        #[arg(long, conflicts_with = "wanted")]
        have: bool,
        /// Only what's wanted.
        #[arg(long)]
        wanted: bool,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    /// What's coming up.
    Calendar {
        /// How many days ahead, from today.
        #[arg(long, default_value_t = 14)]
        days: u64,
    },
    /// The plugins the server knows.
    Plugins,
    /// The Doctor's checks.
    Doctor,
    /// A plugin's own endpoint, as its screens call it: its answer, as JSON.
    App {
        plugin: String,
        /// Its path, e.g. `mine`.
        path: String,
        /// A JSON body: the call is a POST unless --method says otherwise.
        #[arg(long)]
        data: Option<String>,
        /// GET or POST.
        #[arg(long)]
        method: Option<String>,
    },
}

/// Runs a command against the server, returning what to print.
pub async fn run(cli: &Cli) -> Result<String, String> {
    let base = cli.server.trim_end_matches('/');
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        // A redirect means the login wants a browser: say so, don't follow.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let logins = cli.logins.clone().or_else(login::store_path).ok_or("no config directory to keep logins in")?;
    if let Some(said) = signed_in_or_out(&cli.command, &http, base, &logins).await? {
        return Ok(said);
    }
    // A cookie given wins; otherwise this server's kept login.
    let bearer = match &cli.cookie {
        Some(_) => None,
        None => kept_bearer(&http, base, &logins).await?,
    };
    let call = |method: reqwest::Method, path: String, query: Vec<(&str, String)>, body: Option<Value>| {
        let mut req = http.request(method, format!("{base}{path}")).query(&query);
        if let Some(c) = &cli.cookie {
            req = req.header(reqwest::header::COOKIE, c.trim());
        } else if let Some(t) = &bearer {
            req = req.bearer_auth(t);
        }
        if let Some(b) = &body {
            req = req.json(b);
        }
        async move { answer(req.send().await.map_err(|e| format!("can't reach {base}: {e}"))?).await }
    };
    let get = |api: &str, path: &str, query: Vec<(&str, String)>| {
        call(reqwest::Method::GET, format!("{api}{path}"), query, None)
    };
    let (body, print): (Value, fn(&Value) -> String) = match &cli.command {
        Command::Health => (get(API, "/health", vec![]).await?, health),
        Command::Me => (get(API, "/me", vec![]).await?, me),
        Command::Search { text, types } => {
            let mut q = vec![("q", text.clone())];
            q.extend(types.clone().map(|t| ("media_types", t)));
            (get(MEDIA_API, "/search", q).await?, search)
        }
        Command::Library { types, q, have, wanted, limit, offset } => {
            let mut query = vec![("limit", limit.to_string()), ("offset", offset.to_string())];
            query.extend(types.clone().map(|t| ("media_types", t)));
            query.extend(q.clone().map(|t| ("q", t)));
            if *have {
                query.push(("have", "yes".into()));
            } else if *wanted {
                query.push(("have", "no".into()));
            }
            (get(MEDIA_API, "/library/page", query).await?, library)
        }
        Command::Calendar { days } => {
            let start = Utc::now().date_naive();
            let end = start.checked_add_days(Days::new(*days)).unwrap_or(start);
            (get(MEDIA_API, "/calendar", vec![("start", start.to_string()), ("end", end.to_string())]).await?, calendar)
        }
        Command::Plugins => (get(API, "/plugins", vec![]).await?, plugins),
        Command::Doctor => (get(API, "/doctor", vec![]).await?, doctor),
        Command::Login { .. } | Command::Logout => unreachable!("answered above"),
        Command::App { plugin, path, data, method } => {
            let body = data
                .as_deref()
                .map(|d| serde_json::from_str::<Value>(d).map_err(|e| format!("--data isn't JSON: {e}")))
                .transpose()?;
            let method = match method.as_deref().map(str::to_ascii_uppercase).as_deref() {
                None if body.is_some() => reqwest::Method::POST,
                None | Some("GET") => reqwest::Method::GET,
                Some("POST") => reqwest::Method::POST,
                Some(other) => return Err(format!("--method {other}: GET or POST")),
            };
            let enc = |p: &str| p.split('/').filter(|s| !s.is_empty()).map(segment).collect::<Vec<_>>().join("/");
            let path = format!("{API}/plugins/{}/app/{}", segment(plugin), enc(path));
            (call(method, path, vec![], body).await?, |v: &Value| format!("{v:#}\n"))
        }
    };
    Ok(if cli.json { format!("{:#}\n", body) } else { print(&body) })
}

/// `login` and `logout`, which need no call to the server: what to print, or
/// `None` for every other command.
async fn signed_in_or_out(
    command: &Command,
    http: &reqwest::Client,
    base: &str,
    logins: &std::path::Path,
) -> Result<Option<String>, String> {
    match command {
        Command::Login { issuer, client_id } => {
            let issuer = issuer.trim_end_matches('/');
            let provider = palantarr_device_login::discover(http, issuer).await?;
            let code = palantarr_device_login::start(http, &provider, client_id, "").await?;
            match &code.verification_uri_complete {
                Some(uri) => eprintln!("Open {uri} and approve the code {}.", code.user_code),
                None => eprintln!("Open {} and enter the code {}.", code.verification_uri, code.user_code),
            }
            let signed = palantarr_device_login::finish(http, &provider, client_id, &code, issuer).await?;
            login::keep(logins, base, signed)?;
            Ok(Some(format!(
                "Signed in to {base}.
"
            )))
        }
        Command::Logout => Ok(Some(if login::forget(logins, base)? {
            format!(
                "Signed out of {base}.
"
            )
        } else {
            format!(
                "No login kept for {base}.
"
            )
        })),
        _ => Ok(None),
    }
}

/// This server's kept login's token, refreshed (and kept) if it's about to
/// lapse; `None` with no login kept.
async fn kept_bearer(http: &reqwest::Client, base: &str, logins: &std::path::Path) -> Result<Option<String>, String> {
    let Some(kept) = login::kept(logins, base)? else {
        return Ok(None);
    };
    let Some(now) = palantarr_device_login::current(http, &kept).await? else {
        return Err(format!("your login to {base} has lapsed: palantarr login again"));
    };
    if now != kept {
        login::keep(logins, base, now.clone())?;
    }
    Ok(Some(now.id_token))
}

/// The answer's JSON, or why there isn't one.
async fn answer(res: reqwest::Response) -> Result<Value, String> {
    let status = res.status();
    if status.is_redirection() {
        return Err(
            "the server wants a login: palantarr login, or a signed-in browser's session cookie with --cookie".into()
        );
    }
    let kind = res.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let (is_json, is_ndjson) = (kind.contains("json"), kind.contains("ndjson"));
    let text = res.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_owned))
            .unwrap_or_else(|| text.trim().chars().take(200).collect());
        return Err(format!("HTTP {}: {message}", status.as_u16()));
    }
    if !is_json {
        return Err("the answer isn't the API's: is that palantarr's address, and are you signed in?".into());
    }
    let not_json = |e: serde_json::Error| format!("the answer isn't JSON: {e}");
    if is_ndjson {
        // NDJSON (the Doctor's): the list of its lines.
        return text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str::<Value>(l).map_err(not_json))
            .collect();
    }
    serde_json::from_str(&text).map_err(not_json)
}

/// A path segment, percent-encoded.
fn segment(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// Rows as aligned columns.
fn table(head: &[&str], rows: Vec<Vec<String>>) -> String {
    let mut widths: Vec<usize> = head.iter().map(|h| h.chars().count()).collect();
    for r in &rows {
        for (w, c) in widths.iter_mut().zip(r) {
            *w = (*w).max(c.chars().count());
        }
    }
    let mut out = String::new();
    let line = |out: &mut String, cells: Vec<String>| {
        let last = cells.len().saturating_sub(1);
        for (i, (c, w)) in cells.iter().zip(&widths).enumerate() {
            let _ = if i == last { write!(out, "{c}") } else { write!(out, "{c:<w$}  ", w = *w) };
        }
        out.push('\n');
    };
    line(&mut out, head.iter().map(|h| (*h).to_owned()).collect());
    for r in rows {
        line(&mut out, r);
    }
    out
}

/// Plugins that didn't answer, after what the rest did.
fn failures(v: &Value) -> String {
    v["failures"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| format!("! {}: {}\n", s(f, "plugin"), s(f, "error")))
        .collect()
}

fn health(v: &Value) -> String {
    format!("{} {} ({})\n", s(v, "service"), s(v, "version"), s(v, "status"))
}

fn me(v: &Value) -> String {
    let signed = if v["signed_in"].as_bool() == Some(true) { "signed in" } else { "not signed in" };
    format!("{} ({}, {signed})\n", s(v, "name"), s(v, "id"))
}

fn search(v: &Value) -> String {
    let rows = v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            vec![
                s(r, "media_type").to_owned(),
                s(r, "title").to_owned(),
                s(r, "subtitle").to_owned(),
                if r["in_library"].as_bool() == Some(true) { "yes" } else { "" }.to_owned(),
                s(r, "plugin").to_owned(),
            ]
        })
        .collect();
    table(&["TYPE", "TITLE", "SUBTITLE", "HAVE", "PLUGIN"], rows) + &failures(v)
}

fn library(v: &Value) -> String {
    let rows: Vec<Vec<String>> = v["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            vec![
                s(r, "media_type").to_owned(),
                s(r, "title").to_owned(),
                s(r, "subtitle").to_owned(),
                if r["available"].as_bool() == Some(true) { "yes" } else { "no" }.to_owned(),
                s(r, "plugin").to_owned(),
            ]
        })
        .collect();
    let shown = rows.len();
    let offset = v["offset"].as_u64().unwrap_or(0);
    let total = v["total"].as_u64().unwrap_or(0);
    let range = if shown == 0 {
        format!("0 of {total}")
    } else {
        format!("{}-{} of {total}", offset + 1, offset + shown as u64)
    };
    table(&["TYPE", "TITLE", "SUBTITLE", "HAVE", "PLUGIN"], rows) + &format!("{range}\n") + &failures(v)
}

fn calendar(v: &Value) -> String {
    let rows = v["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| {
            vec![
                s(e, "at").chars().take(10).collect(),
                s(e, "label").to_owned(),
                s(e, "media_type").to_owned(),
                s(e, "title").to_owned(),
                s(e, "subtitle").to_owned(),
            ]
        })
        .collect();
    table(&["DATE", "WHAT", "TYPE", "TITLE", "SUBTITLE"], rows) + &failures(v)
}

fn plugins(v: &Value) -> String {
    let rows = v
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let types: Vec<&str> =
                p["media_types"].as_array().into_iter().flatten().filter_map(|t| t["id"].as_str()).collect();
            vec![
                s(p, "id").to_owned(),
                s(p, "name").to_owned(),
                s(p, "version").to_owned(),
                types.join(","),
                if p["builtin"].as_bool() == Some(true) { "built-in".to_owned() } else { s(p, "url").to_owned() },
            ]
        })
        .collect();
    table(&["ID", "NAME", "VERSION", "TYPES", "WHERE"], rows)
}

/// The Doctor's lines: each check, then the summary.
fn doctor(v: &Value) -> String {
    let lines = v.as_array().map(Vec::as_slice).unwrap_or_default();
    let health = lines.iter().find(|l| l["id"].is_null()).map_or("", |l| s(l, "health"));
    let rows = lines
        .iter()
        .filter(|c| c["id"].is_string())
        .map(|c| {
            let mark = if c["ok"].as_bool() == Some(true) { "ok" } else { s(c, "severity") };
            vec![mark.to_owned(), s(c, "label").to_owned(), s(c, "message").to_owned()]
        })
        .collect();
    format!("health: {health}\n") + &table(&["", "CHECK", ""], rows)
}

// The session cookie signs in as the user: printed, it's only said to be there.
impl std::fmt::Debug for Cli {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cli")
            .field("server", &self.server)
            .field("cookie", &self.cookie.as_ref().map(|_| "<set>"))
            .field("json", &self.json)
            .field("logins", &self.logins)
            .field("command", &self.command)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_session_cookie_never_prints() {
        use clap::Parser as _;
        let cli = Cli::parse_from(["palantarr", "--cookie", "_oauth2_proxy=hunter2", "me"]);
        let shown = format!("{cli:?}");
        assert!(!shown.contains("hunter2"), "{shown}");
    }

    use super::*;

    #[test]
    fn columns_line_up_and_the_last_isnt_padded() {
        let t = table(&["A", "LONGER"], vec![vec!["xyz".into(), "1".into()], vec!["é".into(), "22".into()]]);
        assert_eq!(t, "A    LONGER\nxyz  1\né    22\n");
    }

    #[test]
    fn a_page_says_which_rows_of_how_many() {
        let v = serde_json::json!({ "rows": [{ "title": "A", "available": true, "plugin": "p", "media_type": "t" }], "offset": 10, "total": 42 });
        assert!(library(&v).ends_with("11-11 of 42\n"), "{}", library(&v));
        assert!(library(&serde_json::json!({ "rows": [], "total": 0 })).ends_with("0 of 0\n"));
    }

    #[test]
    fn failures_follow_what_answered() {
        let v = serde_json::json!({ "results": [], "failures": [{ "plugin": "slow", "error": "timed out" }] });
        assert!(search(&v).ends_with("! slow: timed out\n"));
    }
}
