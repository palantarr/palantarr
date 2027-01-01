//! Where a hosted plugin may send requests, and sending them: the hosts its
//! manifest names and an admin configured, each reaching only as far as it
//! may.

use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use futures::{Stream, StreamExt};
use http_body_util::{BodyDataStream, BodyExt};
use palantarr_sdk::outbound::{REACH_HEADER, Reach};
use wasmtime_wasi_http::{RequestOptions, WasiBody, WasiHttpHooks};

/// How long a hosted plugin's own request may take to connect.
const OUTBOUND_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Where a hosted plugin may send requests, by whose word: the hosts its
/// manifest names (`manifest_rules`), and those an admin configured in
/// its settings or the host's own bridge to the plugin port.
#[derive(Clone, Debug, Default)]
pub(super) struct Outbound {
    pub(super) declared: Vec<String>,
    pub(super) configured: Vec<String>,
}

impl Outbound {
    /// How far a request to `host` may reach, if anywhere: an admin's
    /// host as far as an upstream may be, the plugin's own only to the
    /// public internet, and never further than the plugin `asked`. An
    /// address written as one is judged here; a name, by where it resolves
    /// (`palantarr_sdk::outbound`).
    pub(super) fn reach(&self, host: &str, port: Option<u16>, asked: Reach) -> Option<Reach> {
        let host = canonical_host(host);
        let granted = if host_allowed(&self.configured, &host, port) {
            Reach::Upstream
        } else if host_allowed(&self.declared, &host, port) {
            Reach::Public
        } else {
            return None;
        };
        let reach = granted.min(asked);
        literal_ip(&host).is_none_or(|ip| reach.allows(ip)).then_some(reach)
    }

    pub(super) fn configure(&mut self, host_port: String) {
        if !self.configured.contains(&host_port) {
            self.configured.push(host_port);
        }
    }
}

pub(super) struct AllowlistHooks {
    pub(super) outbound: Outbound,
}

impl WasiHttpHooks for AllowlistHooks {
    fn send_request(
        &mut self,
        mut request: http::Request<WasiBody>,
        options: Option<RequestOptions>,
        fut: Box<dyn Future<Output = Result<(), wasmtime_wasi_http::Error>> + Send>,
    ) -> Box<
        dyn Future<
                Output = Result<
                    (http::Response<WasiBody>, Box<dyn Future<Output = Result<(), wasmtime_wasi_http::Error>> + Send>),
                    wasmtime_wasi_http::Error,
                >,
            > + Send,
    > {
        let host = request.uri().host().unwrap_or_default().to_ascii_lowercase();
        let port = request.uri().port_u16();
        let asked = asked_reach(request.headers());
        // The plugin's word to the host, not the upstream's business.
        request.headers_mut().remove(REACH_HEADER);
        let reach = asked.and_then(|asked| self.outbound.reach(&host, port, asked));
        // The plugin's own wait for an answer, when it sets one.
        let first_byte = options.and_then(|o| o.first_byte_timeout);
        Box::new(async move {
            let _ = fut;
            let Some(reach) = reach else {
                tracing::warn!(host = %host, ?port, ?asked, "blocked outbound HTTP from wasm plugin");
                return Err(wasmtime_wasi_http::Error::HttpRequestDenied);
            };
            let sent = send_with(reach, request);
            let response = match first_byte {
                Some(t) => {
                    tokio::time::timeout(t, sent).await.unwrap_or(Err(wasmtime_wasi_http::Error::ConnectionReadTimeout))
                }
                None => sent.await,
            }
            .inspect_err(|e| {
                tracing::warn!(host = %host, ?port, ?reach, error = %e, "outbound HTTP from wasm plugin failed");
            })?;
            Ok((response, Box::new(async { Ok(()) }) as _))
        })
    }
}

/// How far a hosted plugin's request asks to reach ([`REACH_HEADER`]): as
/// far as the host lets it when it doesn't say; none when it names a reach
/// this host doesn't know, which is refused.
fn asked_reach(headers: &http::HeaderMap) -> Option<Reach> {
    match headers.get(REACH_HEADER) {
        None => Some(Reach::Upstream),
        Some(named) => named.to_str().ok().and_then(Reach::named),
    }
}

/// The client a hosted plugin's requests go out by, for each reach: it
/// connects only to addresses it vetted, and follows no redirect (the
/// plugin sends the next request, which is judged in its turn).
fn outbound_client(reach: Reach) -> &'static reqwest::Client {
    static UPSTREAM: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    static NETWORK: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    static PUBLIC: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let cell = match reach {
        Reach::Upstream => &UPSTREAM,
        Reach::Network => &NETWORK,
        Reach::Public => &PUBLIC,
    };
    cell.get_or_init(|| {
        palantarr_sdk::outbound::builder(reach)
            .connect_timeout(OUTBOUND_CONNECT_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("an HTTP client builds")
    })
}

/// What a hosted plugin sends, taken to its end even where the upstream
/// answers before it has it all, and closes: a plugin refused the rest
/// reads that as a broken connection, and never sees the answer. The end is
/// the plugin's, or its call's.
struct ToItsEnd(Option<BodyDataStream<WasiBody>>);

impl Stream for ToItsEnd {
    type Item = Result<axum::body::Bytes, wasmtime_wasi_http::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let Some(body) = self.0.as_mut() else { return Poll::Ready(None) };
        let next = std::task::ready!(body.poll_next_unpin(cx));
        if !matches!(next, Some(Ok(_))) {
            self.0 = None;
        }
        Poll::Ready(next)
    }
}

impl Drop for ToItsEnd {
    fn drop(&mut self) {
        if let (Some(mut rest), Ok(here)) = (self.0.take(), tokio::runtime::Handle::try_current()) {
            here.spawn(async move { while let Some(Ok(_)) = rest.next().await {} });
        }
    }
}

/// Sends a hosted plugin's request with `reach`, its body streamed both ways.
async fn send_with(
    reach: Reach,
    request: http::Request<WasiBody>,
) -> Result<http::Response<WasiBody>, wasmtime_wasi_http::Error> {
    let (parts, body) = request.into_parts();
    let body = reqwest::Body::wrap_stream(ToItsEnd(Some(body.into_data_stream())));
    let request = reqwest::Request::try_from(http::Request::from_parts(parts, body)).map_err(outbound_error)?;
    let response: http::Response<reqwest::Body> =
        outbound_client(reach).execute(request).await.map_err(outbound_error)?.into();
    Ok(response.map(|b| b.map_err(outbound_error).boxed_unsync()))
}

/// A hosted plugin's failed request, as it's logged and the plugin told:
/// without its URL, whose query may hold a key.
fn outbound_error(e: reqwest::Error) -> wasmtime_wasi_http::Error {
    use wasmtime_wasi_http::Error;
    let (e, why) = palantarr_sdk::outbound::failure(e);
    if e.is_timeout() {
        Error::ConnectionTimeout
    } else if why.contains("not allowed") {
        Error::DestinationIpProhibited
    } else if e.is_connect() {
        Error::Connect(std::io::Error::other(why))
    } else {
        Error::InternalError(Some(why))
    }
}

/// A host as the request will reach it: an address in any spelling a URL
/// parser accepts (`2130706433`, `127.1`, `0x7f000001`) as the address
/// it is, a name in lower case.
fn canonical_host(host: &str) -> String {
    let host = host.trim();
    url::Host::parse(host).map(|h| h.to_string()).unwrap_or_else(|_| host.to_ascii_lowercase())
}

/// The address a host names, if it is one (in any spelling).
fn literal_ip(host: &str) -> Option<std::net::IpAddr> {
    match url::Host::parse(host.trim()).ok()? {
        url::Host::Ipv4(ip) => Some(ip.into()),
        url::Host::Ipv6(ip) => Some(ip.into()),
        url::Host::Domain(_) => None,
    }
}

/// Loopback: the server itself, whose app port trusts the login's headers.
fn is_loopback(host: &str) -> bool {
    let h = canonical_host(host);
    h == "localhost" || h.ends_with(".localhost") || literal_ip(&h).is_some_and(|ip| ip.is_loopback())
}

/// A manifest's outbound rules, as the host keeps them: never everything
/// (`*`, or `*.` over fewer than two labels), never loopback, never an
/// address (a name, its resolution vetted).
/// Loopback is reached only by the host's own bridge to the plugin port, or
/// a URL an admin configured.
pub(super) fn manifest_rules(declared: &[String]) -> Vec<String> {
    declared
        .iter()
        .map(|r| r.trim().to_ascii_lowercase())
        .filter(|r| !r.is_empty() && r != "*")
        .filter_map(|r| {
            let (host, port) = if r.starts_with('[') {
                let (h, rest) = r.split_once(']')?;
                (format!("{h}]"), rest.to_owned())
            } else {
                match r.split_once(':') {
                    Some((h, p)) => (h.to_owned(), format!(":{p}")),
                    None => (r.clone(), String::new()),
                }
            };
            // A wildcard stays as written, over a domain of two labels at
            // least (never a whole top-level one); a host, as the request
            // will name it.
            let host = match host.strip_prefix("*.") {
                Some(domain) => {
                    let labels: Vec<&str> = domain.split('.').collect();
                    (labels.len() >= 2 && labels.iter().all(|l| !l.is_empty() && !l.contains('*'))).then_some(host)?
                }
                None => canonical_host(&host),
            };
            (!is_loopback(&host) && literal_ip(&host).is_none()).then(|| format!("{host}{port}"))
        })
        .collect()
}

pub(super) fn host_allowed(allowed: &[String], host: &str, port: Option<u16>) -> bool {
    let host = canonical_host(host);
    if host.is_empty() {
        return false;
    }
    let host_port = port.map(|p| format!("{host}:{p}"));
    // Loopback only by an exact host:port rule: no wildcard or bare host covers it.
    if is_loopback(&host) {
        return host_port.is_some_and(|hp| allowed.iter().any(|r| r.trim().eq_ignore_ascii_case(&hp)));
    }
    for rule in allowed {
        let r = rule.trim().to_ascii_lowercase();
        if r.is_empty() {
            continue;
        }
        if r == "*" || r == host || host_port.as_deref() == Some(r.as_str()) {
            return true;
        }
        if let Some(suffix) = r.strip_prefix("*.")
            && (host == suffix || host.ends_with(&format!(".{suffix}")))
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_failed_request_says_nothing_of_its_url() {
        // A closed port: the request fails to connect.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{port}/feed?apikey=s3cret");
        let e = reqwest::Client::new().get(&url).send().await.unwrap_err();
        let err = outbound_error(e);
        let said = format!("{err:?} / {err}");
        assert!(!said.contains("s3cret"), "{said}");
        assert!(!said.contains("/feed"), "{said}");
    }

    #[test]
    fn allowlist_matches_exact_port_and_wildcard() {
        let rules = vec!["api.example.com".into(), "films:7878".into(), "*.images.example".into()];
        assert!(host_allowed(&rules, "api.example.com", None));
        assert!(host_allowed(&rules, "API.EXAMPLE.COM", Some(443)));
        assert!(host_allowed(&rules, "films", Some(7878)));
        assert!(!host_allowed(&rules, "films", Some(8989)));
        assert!(host_allowed(&rules, "cdn.images.example", None));
        assert!(host_allowed(&rules, "images.example", None));
        assert!(!host_allowed(&rules, "evil-images.example", None));
        assert!(!host_allowed(&[], "api.example.com", None));
    }

    #[test]
    fn loopback_needs_an_exact_rule_the_server_or_an_admin_made() {
        // With login on, the server's own app port trusts the login's
        // headers: a plugin reaching it could claim to be anyone.
        assert!(!host_allowed(&["*".into()], "127.0.0.1", Some(8080)));
        assert!(!host_allowed(&["*".into()], "localhost", None));
        assert!(!host_allowed(&["localhost".into()], "localhost", Some(8080)));
        assert!(!host_allowed(&["*.0.0.1".into()], "127.0.0.1", Some(8080)));
        // The host's bridge to the plugin port, exactly.
        assert!(host_allowed(&["127.0.0.1:8081".into()], "127.0.0.1", Some(8081)));
        assert!(!host_allowed(&["127.0.0.1:8081".into()], "127.0.0.1", Some(8080)));
    }

    #[test]
    fn a_plugins_own_hosts_reach_the_public_internet_only() {
        use palantarr_sdk::outbound::Reach;
        let out = Outbound {
            declared: manifest_rules(&["api.example.com".into(), "*.cdn.example".into(), "10.0.0.1".into()]),
            configured: vec!["films:7878".into(), "127.0.0.1:8081".into(), "192.168.1.5:8989".into()],
        };
        // The plugin's own: wherever the name leads must be public.
        assert_eq!(out.reach("api.example.com", None, Reach::Upstream), Some(Reach::Public));
        assert_eq!(out.reach("img.cdn.example", Some(443), Reach::Upstream), Some(Reach::Public));
        // An address it names is judged as written.
        assert_eq!(out.reach("10.0.0.1", None, Reach::Upstream), None);
        // An admin's URLs and the host's bridge: as far as an upstream may be.
        assert_eq!(out.reach("films", Some(7878), Reach::Upstream), Some(Reach::Upstream));
        assert_eq!(out.reach("192.168.1.5", Some(8989), Reach::Upstream), Some(Reach::Upstream));
        assert_eq!(out.reach("127.0.0.1", Some(8081), Reach::Upstream), Some(Reach::Upstream));
        assert_eq!(out.reach("elsewhere.example", None, Reach::Upstream), None);
    }

    #[test]
    fn a_plugin_may_ask_for_less_reach_never_more() {
        let out = Outbound {
            declared: manifest_rules(&["api.example.com".into()]),
            configured: vec!["nas.lan:5000".into(), "192.168.1.5:80".into(), "127.0.0.1:8081".into()],
        };
        // An admin's host, held to the network the plugin asked for: a
        // name by where it resolves, an address as written.
        assert_eq!(out.reach("nas.lan", Some(5000), Reach::Network), Some(Reach::Network));
        assert_eq!(out.reach("192.168.1.5", Some(80), Reach::Network), Some(Reach::Network));
        assert_eq!(out.reach("127.0.0.1", Some(8081), Reach::Network), None);
        assert_eq!(out.reach("nas.lan", Some(5000), Reach::Public), Some(Reach::Public));
        assert_eq!(out.reach("192.168.1.5", Some(80), Reach::Public), None);
        // The plugin's own stay public, whatever it asks.
        assert_eq!(out.reach("api.example.com", None, Reach::Network), Some(Reach::Public));
        assert_eq!(out.reach("api.example.com", None, Reach::Upstream), Some(Reach::Public));
    }

    #[test]
    fn a_request_names_its_reach_and_one_unknown_is_refused() {
        let asked = |named: Option<&str>| {
            let mut headers = http::HeaderMap::new();
            if let Some(v) = named {
                headers.insert(REACH_HEADER, v.parse().unwrap());
            }
            asked_reach(&headers)
        };
        assert_eq!(asked(None), Some(Reach::Upstream), "unsaid: as far as the host lets it");
        assert_eq!(asked(Some("network")), Some(Reach::Network));
        assert_eq!(asked(Some("public")), Some(Reach::Public));
        assert_eq!(asked(Some("everywhere")), None);
    }

    /// What the host answers a hosted plugin's GET of `url`, naming `reach`
    /// (none: unsaid), with `out` its outbound hosts.
    async fn sent(
        out: &Outbound,
        url: &str,
        reach: Option<&str>,
    ) -> Result<http::Response<WasiBody>, wasmtime_wasi_http::Error> {
        let mut request = http::Request::get(url);
        if let Some(reach) = reach {
            request = request.header(REACH_HEADER, reach);
        }
        let body = http_body_util::Empty::<axum::body::Bytes>::new().map_err(|never| match never {}).boxed_unsync();
        let mut hooks = AllowlistHooks { outbound: out.clone() };
        let pending = hooks.send_request(request.body(body).unwrap(), None, Box::new(async { Ok(()) }));
        Box::into_pin(pending).await.map(|(response, _)| response)
    }

    #[tokio::test]
    async fn a_network_request_through_the_host_never_reaches_this_machine() {
        // Whether the upstream was told the plugin's reach.
        let app = axum::Router::new().route(
            "/",
            axum::routing::get(|headers: axum::http::HeaderMap| async move {
                if headers.contains_key(REACH_HEADER) { "told" } else { "untold" }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await });
        let out =
            Outbound { declared: vec![], configured: vec![format!("localhost:{port}"), format!("127.0.0.1:{port}")] };
        let (named, written) = (format!("http://localhost:{port}/"), format!("http://127.0.0.1:{port}/"));
        // A name, by where it resolves; an address, as written.
        let resolved = sent(&out, &named, Some("network")).await;
        assert!(matches!(resolved, Err(wasmtime_wasi_http::Error::DestinationIpProhibited)), "{resolved:?}");
        let literal = sent(&out, &written, Some("network")).await;
        assert!(matches!(literal, Err(wasmtime_wasi_http::Error::HttpRequestDenied)), "{literal:?}");
        let unknown = sent(&out, &named, Some("everywhere")).await;
        assert!(matches!(unknown, Err(wasmtime_wasi_http::Error::HttpRequestDenied)), "{unknown:?}");
        // As far as the admin opened it, the reach kept from the upstream.
        for reach in [None, Some("upstream")] {
            let answer = sent(&out, &named, reach).await.unwrap();
            let body = answer.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(body.as_ref(), b"untold", "{reach:?}");
        }
    }

    /// An upstream that answers `ok` to the head alone, and closes.
    async fn answers_early() -> String {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio::io::BufReader::new(socket);
            let mut line = String::new();
            while socket.read_line(&mut line).await.unwrap() > 2 {
                line.clear();
            }
            let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok";
            socket.get_mut().write_all(answer).await.unwrap();
        });
        at
    }

    #[tokio::test]
    async fn an_answer_before_the_request_is_all_sent_is_no_failure_to_send_it() {
        let at = answers_early().await;
        let out = Outbound { declared: vec![], configured: vec![at.clone()] };
        let (tx, rx) = tokio::sync::mpsc::channel::<std::io::Result<Vec<u8>>>(1);
        let chunks = futures::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|c| (c, rx)) });
        let body = axum::body::Body::from_stream(chunks)
            .map_err(|e| wasmtime_wasi_http::Error::InternalError(Some(e.to_string())))
            .boxed_unsync();
        let request = http::Request::get(format!("http://{at}/")).body(body).unwrap();
        let pending = AllowlistHooks { outbound: out }.send_request(request, None, Box::new(async { Ok(()) }));
        let (answer, _) = Box::into_pin(pending).await.unwrap();
        assert_eq!(answer.into_body().collect().await.unwrap().to_bytes().as_ref(), b"ok");
        // The plugin sends on, far past what a closed connection takes.
        for n in 0..64 {
            assert!(
                tx.send(Ok(vec![0; 64 * 1024])).await.is_ok(),
                "chunk {n} was refused, which a plugin reads as a reset"
            );
        }
    }

    #[test]
    fn a_manifest_names_its_hosts_never_everything_or_loopback() {
        let declared = vec![
            "*".into(),
            "api.example.com".into(),
            "127.0.0.1:8080".into(),
            "localhost".into(),
            "[::1]:9".into(),
            "*.example.org".into(),
        ];
        assert_eq!(manifest_rules(&declared), ["api.example.com", "*.example.org"]);
    }

    #[test]
    fn a_wildcard_covers_a_domain_never_a_whole_top_level_one() {
        // At least two labels after `*.`, none of them empty or a wildcard.
        let declared: Vec<String> =
            ["*.", "*.com", "*.com.", "*..com", "*.a..b", "*.*.com", "*.example.com:443", "*.co.uk"]
                .map(str::to_owned)
                .into();
        assert_eq!(manifest_rules(&declared), ["*.example.com:443", "*.co.uk"]);
        let out = Outbound { declared: manifest_rules(&["*.com".into(), "*.".into()]), configured: vec![] };
        assert_eq!(out.reach("anything.com", None, Reach::Upstream), None);
    }

    #[test]
    fn a_manifest_names_hosts_not_addresses() {
        // An address is where a name leads, the resolver's to vet: a
        // manifest naming one directly is refused, however it's spelled.
        let declared = vec![
            "93.184.215.14".into(),
            "1.2.3.4:443".into(),
            "16909060".into(),
            "[2606:4700::1]:443".into(),
            "127.0.0.1.:8080".into(),
            "cdn.example".into(),
        ];
        assert_eq!(manifest_rules(&declared), ["cdn.example"]);
    }

    #[test]
    fn an_address_is_judged_however_it_is_spelled() {
        use palantarr_sdk::outbound::Reach;
        // 127.0.0.1 and 169.254.169.254 as a URL parser reads them.
        let spellings = ["2130706433", "127.1", "0x7f000001", "0177.0.0.1", "127.0.0.1.", "2852039166"];
        let declared: Vec<String> = spellings.iter().map(|h| format!("{h}:8080")).collect();
        let out = Outbound { declared: manifest_rules(&declared), configured: vec![] };
        for h in spellings {
            assert_eq!(out.reach(h, Some(8080), Reach::Upstream), None, "{h}");
        }
        assert!(!host_allowed(&["*".into()], "2130706433", Some(8080)));
        // An admin's URL, however spelled, is the address it names.
        let admin = Outbound { declared: vec![], configured: vec!["127.0.0.1:8081".into()] };
        assert_eq!(admin.reach("2130706433", Some(8081), Reach::Upstream), Some(Reach::Upstream));
    }
}
