//! What answers at an address, for the app's setup: a palantarr server, a
//! login in front of something, or neither, and why. Asked here because a
//! page can't read another origin's answer, nor tell a wrong certificate from
//! no answer. On Android 17 and later the home network is asked for first,
//! when that's where the address is ([`Home`]). One address a time, as given:
//! which to try, and what to say of each, is the page's
//! (`web/lib/setup-find.js`).

use std::{
    error::Error as _,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use palantarr_sdk::outbound::Reach;
use palantarr_server::follow;
use serde::Serialize;
use serde_json::Value;

/// How long an address has to answer.
const WAIT: Duration = Duration::from_secs(10);
/// What a palantarr server calls itself (`GET /api/v1/health`, and
/// `/invite/server.json`, which is open in front of a login).
const SERVICE: &str = "palantarr-server";
/// The most of an answer that's read: either file is a line.
const ANSWER_MAX: usize = 64 << 10;

/// Asks the user to let the app reach the home network, unless they have:
/// whether it may. It waits for their answer. None where no app has to ask.
pub type Home = Option<Arc<dyn Fn() -> bool + Send + Sync>>;

/// What's there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Answer {
    /// A palantarr server.
    Palantarr,
    /// Something that wants a login before it says what it is.
    Login,
    /// Something else.
    Other,
    /// Nothing answers.
    Nothing,
    /// Something answers, not encrypted, to a call that is.
    NoTls,
    Timeout,
    /// The address names no machine.
    UnknownName,
    /// The machine's certificate isn't for this address, or isn't trusted.
    Certificate,
    /// It's on the home network, which the user keeps the app off.
    NotAllowed,
}

/// What answers at `server`, an address checked, `home` asked first if it's
/// on the home network.
pub async fn probe(server: &str, home: &Home) -> Answer {
    // told: as not allowed, below.
    if let Some(ask) = home.clone()
        && is_home(server).await
        && !tokio::task::spawn_blocking(move || ask()).await.unwrap_or(false)
    {
        tracing::warn!(%server, "setup: the user doesn't let the app reach the home network");
        return Answer::NotAllowed;
    }
    let http = match follow::client().timeout(WAIT).build() {
        Ok(http) => http,
        Err(e) => {
            tracing::error!(error = %e, "no client to look for a server with");
            return Answer::Nothing;
        }
    };
    let health = match http.get(format!("{server}/api/v1/health")).send().await {
        Ok(r) => r,
        Err(e) => {
            tracing::info!(%server, error = ?e, "setup: no answer");
            return unanswered(&e);
        }
    };
    if !follow::wants_login(&health) {
        return if is_palantarr(health).await { Answer::Palantarr } else { Answer::Other };
    }
    let says = match http.get(format!("{server}/invite/server.json")).send().await {
        Ok(r) => is_palantarr(r).await,
        Err(_) => false,
    };
    if says { Answer::Palantarr } else { Answer::Login }
}

/// Whether `server` is on the home network, not this device: by its address,
/// or any its name has. A `.local` name is, unresolved: the home network
/// itself is asked for those.
async fn is_home(server: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(server) else { return false };
    let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else { return false };
    let host = host.trim_start_matches('[').trim_end_matches([']', '.']);
    if host.ends_with(".local") {
        return true;
    }
    let found = tokio::time::timeout(WAIT, tokio::net::lookup_host((host, port))).await;
    // A name that doesn't resolve is said by the call that follows.
    found.is_ok_and(|found| found.is_ok_and(|mut at| at.any(|at: SocketAddr| home_ip(at.ip()))))
}

fn home_ip(ip: IpAddr) -> bool {
    !Reach::Public.allows(ip) && !ip.to_canonical().is_loopback()
}

/// Whether `r` is a palantarr server saying so.
async fn is_palantarr(r: reqwest::Response) -> bool {
    if !r.status().is_success() {
        return false;
    }
    let said = palantarr_server::body::json::<Value>(r, ANSWER_MAX).await;
    said.is_ok_and(|v| v["service"] == SERVICE)
}

/// Why a call wasn't answered.
fn unanswered(e: &reqwest::Error) -> Answer {
    if e.is_timeout() {
        return Answer::Timeout;
    }
    let mut why = String::new();
    let mut at = e.source();
    while let Some(cause) = at {
        why.push_str(&cause.to_string().to_lowercase());
        why.push('\n');
        at = cause.source();
    }
    kind(&why)
}

/// The kind of failure `why`, its causes in lower case, says.
fn kind(why: &str) -> Answer {
    let says = |any: &[&str]| any.iter().any(|s| why.contains(s));
    if says(&["certificate"]) {
        Answer::Certificate
    } else if says(&["dns error", "failed to lookup"]) {
        Answer::UnknownName
    } else if says(&["corrupt message", "invalidcontenttype", "wrong version number"]) {
        Answer::NoTls
    } else {
        Answer::Nothing
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::{Json, Router, response::Redirect, routing::get};
    use palantarr_sdk::testing::serve;
    use serde_json::json;

    use super::*;

    #[tokio::test]
    async fn setup_tells_a_server_a_login_and_something_else_apart() {
        let says = |service: &'static str| get(move || async move { Json(json!({ "service": service })) });
        let open = serve(Router::new().route("/api/v1/health", says(SERVICE))).await;
        assert_eq!(probe(&open, &None).await, Answer::Palantarr);

        let login = || Router::new().route("/api/v1/health", get(|| async { Redirect::to("/oauth2/sign_in") }));
        let behind = serve(login().route("/invite/server.json", says(SERVICE))).await;
        assert_eq!(probe(&behind, &None).await, Answer::Palantarr, "it says what it is in front of its login");
        assert_eq!(probe(&serve(login()).await, &None).await, Answer::Login);

        assert_eq!(probe(&serve(Router::new()).await, &None).await, Answer::Other, "404");
        let another = serve(Router::new().route("/api/v1/health", says("some-other-app"))).await;
        assert_eq!(probe(&another, &None).await, Answer::Other);
        let page = serve(Router::new().route("/api/v1/health", get(|| async { "<html>" }))).await;
        assert_eq!(probe(&page, &None).await, Answer::Other);
    }

    #[tokio::test]
    async fn setup_tells_why_nothing_answered() {
        let plain = serve(Router::new()).await;
        assert_eq!(probe(&plain.replace("http://", "https://"), &None).await, Answer::NoTls);
        assert_eq!(probe("http://127.0.0.1:1", &None).await, Answer::Nothing);
        assert_eq!(probe("http://no-such-machine.invalid", &None).await, Answer::UnknownName);
        assert_eq!(kind("invalid peer certificate: unknownissuer"), Answer::Certificate);
        assert_eq!(kind("connection refused"), Answer::Nothing);
    }

    #[test]
    fn the_page_is_told_in_words_it_knows() {
        let words = [Answer::Palantarr, Answer::NoTls, Answer::UnknownName].map(|a| json!(a));
        assert_eq!(words, [json!("palantarr"), json!("no-tls"), json!("unknown-name")]);
    }

    #[tokio::test]
    async fn the_home_network_is_asked_for_before_a_server_on_it() {
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let home: Home = Some(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            false
        }));
        // Refused, so nothing is looked for there.
        for at in ["http://192.168.1.20:8080", "https://10.0.0.2", "http://[fd00::20]:8080", "http://nas.local"] {
            assert_eq!(probe(at, &home).await, Answer::NotAllowed, "{at}");
        }
        assert_eq!(asked.swap(0, Ordering::SeqCst), 4);

        let here = serve(Router::new()).await;
        assert_eq!(probe(&here, &home).await, Answer::Other, "this device isn't the network");
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        for at in ["https://1.1.1.1", "http://[2606:4700::1111]", "http://localhost:8080"] {
            assert!(!is_home(at).await, "{at}");
        }
    }

    #[tokio::test]
    async fn a_server_on_the_home_network_is_looked_for_once_allowed() {
        let home: Home = Some(Arc::new(|| true));
        let answer = probe("http://no-such-machine.local", &home).await;
        assert!(matches!(answer, Answer::UnknownName | Answer::Timeout), "{answer:?}");
    }
}
