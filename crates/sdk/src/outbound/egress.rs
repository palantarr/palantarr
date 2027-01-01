//! A forward proxy on this machine for a program that fetches by itself (a
//! downloader's binary, run by its plugin or launched by the server): each connection it opens, the first and every
//! redirect's, goes to an address the proxy resolved and vetted itself
//! ([`Reach`]), so a name that resolves to a public address when checked
//! and a private one when the tool connects (DNS rebinding) reaches
//! nothing. HTTPS by `CONNECT`, plain HTTP by an absolute-form request; a
//! plain-HTTP connection kept alive stays with the address it was vetted
//! for.

use std::{io, net::SocketAddr, sync::Arc};

use super::{Reach, resolve};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};
use url::Url;

/// The most a request's head may hold before the proxy gives up on it.
const HEAD_MAX: usize = 16 * 1024;

/// The running proxy: stopped when dropped.
pub struct Egress {
    url: String,
    task: JoinHandle<()>,
}

impl Drop for Egress {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Egress {
    /// A proxy on a free loopback port, connecting only where `reach` allows.
    pub async fn start(reach: Reach) -> io::Result<Self> {
        Self::judging(move |_| reach).await
    }

    /// The same, connecting to each host (as it's asked for: a name, or an
    /// address) as far as `reach` says for it.
    pub async fn judging(reach: impl Fn(&str) -> Reach + Send + Sync + 'static) -> io::Result<Self> {
        let reach = Arc::new(reach);
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let url = format!("http://{}", listener.local_addr()?);
        let task = tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let reach = reach.clone();
                tokio::spawn(async move {
                    if let Err(e) = serve(client, &*reach).await {
                        tracing::warn!("egress: {e}");
                    }
                });
            }
        });
        Ok(Self { url, task })
    }

    /// Its address, for the program's proxy setting (`http://127.0.0.1:<port>`).
    pub fn url(&self) -> &str {
        &self.url
    }
}

/// One client connection: its request's head read, its destination
/// vetted, then the bytes passed both ways.
async fn serve(mut client: TcpStream, reach: &(dyn Fn(&str) -> Reach + Send + Sync)) -> io::Result<()> {
    let (head, rest) = read_head(&mut client).await?;
    let Some(line) = head.lines().next() else { return refuse(&mut client, "an empty request").await };
    let mut parts = line.split(' ');
    let (method, target, version) =
        (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let tunnel = method.eq_ignore_ascii_case("CONNECT");
    let Some((host, port, path)) = destination(tunnel, target) else {
        return refuse(&mut client, &format!("no destination in {line:?}")).await;
    };
    let addrs = match resolve(&host, port, reach(&host)).await {
        Ok(addrs) => addrs,
        Err(why) => return refuse(&mut client, &why).await,
    };
    let mut upstream = connect(&addrs).await?;
    if tunnel {
        client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await?;
    } else {
        // Origin-form for the server, the head's other lines as they were.
        let headers = head.split_once("\r\n").map_or("\r\n", |(_, h)| h);
        upstream.write_all(format!("{method} {path} {version}\r\n{headers}").as_bytes()).await?;
    }
    upstream.write_all(&rest).await?;
    copy_bidirectional(&mut client, &mut upstream).await.map(drop)
}

/// The request's head (through its blank line) and any bytes read past it.
async fn read_head(client: &mut TcpStream) -> io::Result<(String, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf.split_off(end + 4);
            return Ok((String::from_utf8_lossy(&buf).into_owned(), rest));
        }
        if buf.len() > HEAD_MAX {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "request head too long"));
        }
        let n = client.read(&mut chunk).await?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed before its request"));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// Where a request goes: host, port and (plain HTTP) its origin-form path.
fn destination(tunnel: bool, target: &str) -> Option<(String, u16, String)> {
    if tunnel {
        let url = Url::parse(&format!("https://{target}")).ok()?;
        return Some((url.host_str()?.to_owned(), url.port_or_known_default()?, String::new()));
    }
    let url = Url::parse(target).ok().filter(|u| u.scheme().eq_ignore_ascii_case("http"))?;
    let path = match url.query() {
        Some(q) => format!("{}?{q}", url.path()),
        None => url.path().to_owned(),
    };
    Some((url.host_str()?.to_owned(), url.port_or_known_default()?, path))
}

/// A connection to the first of `addrs` that answers.
async fn connect(addrs: &[SocketAddr]) -> io::Result<TcpStream> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no address");
    for addr in addrs {
        match TcpStream::connect(addr).await {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Tells the client its destination is refused, and logs why.
async fn refuse(client: &mut TcpStream, why: &str) -> io::Result<()> {
    tracing::warn!("egress refused: {why}");
    client.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server on loopback answering every request with `body`.
    async fn origin(body: &'static str) -> SocketAddr {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).await;
                let reply =
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = s.write_all(reply.as_bytes()).await;
            }
        });
        addr
    }

    /// What the proxy at `proxy` answers to `request`.
    async fn ask(proxy: &Egress, request: String) -> String {
        let addr = proxy.url().trim_start_matches("http://").to_owned();
        let mut s = TcpStream::connect(addr).await.expect("proxy");
        s.write_all(request.as_bytes()).await.expect("write");
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out).await;
        String::from_utf8_lossy(&out).into_owned()
    }

    #[tokio::test]
    async fn a_public_only_proxy_reaches_nothing_on_this_machine() {
        let at = origin("secret").await;
        let proxy = Egress::start(Reach::Public).await.expect("start");
        let plain = ask(&proxy, format!("GET http://{at}/x HTTP/1.1\r\nHost: {at}\r\n\r\n")).await;
        assert!(plain.starts_with("HTTP/1.1 403") && !plain.contains("secret"), "{plain}");
        let tunnel = ask(&proxy, format!("CONNECT {at} HTTP/1.1\r\nHost: {at}\r\n\r\n")).await;
        assert!(tunnel.starts_with("HTTP/1.1 403"), "{tunnel}");
        let named = ask(&proxy, "CONNECT localhost:443 HTTP/1.1\r\n\r\n".into()).await;
        assert!(named.starts_with("HTTP/1.1 403"), "a name for this machine too: {named}");
    }

    #[tokio::test]
    async fn where_its_reach_allows_it_passes_the_request_and_the_answer() {
        let at = origin("hello").await;
        let proxy = Egress::start(Reach::Upstream).await.expect("start");
        let plain = ask(&proxy, format!("GET http://{at}/x?y=1 HTTP/1.1\r\nHost: {at}\r\n\r\n")).await;
        assert!(plain.starts_with("HTTP/1.1 200") && plain.ends_with("hello"), "{plain}");
        let tunnel = ask(&proxy, format!("CONNECT {at} HTTP/1.1\r\nHost: {at}\r\n\r\nGET / HTTP/1.1\r\n\r\n")).await;
        assert!(tunnel.starts_with("HTTP/1.1 200 Connection Established") && tunnel.ends_with("hello"), "{tunnel}");
    }

    #[tokio::test]
    async fn a_judging_proxy_reaches_each_host_as_far_as_its_told() {
        let at = origin("hello").await;
        let known = |host: &str| if host == "127.0.0.1" { Reach::Upstream } else { Reach::Public };
        let proxy = Egress::judging(known).await.expect("start");
        let named = ask(&proxy, format!("GET http://{at}/ HTTP/1.1\r\nHost: {at}\r\n\r\n")).await;
        assert!(named.ends_with("hello"), "{named}");
        let other = ask(&proxy, format!("GET http://localhost:{}/ HTTP/1.1\r\n\r\n", at.port())).await;
        assert!(other.starts_with("HTTP/1.1 403"), "the same place by a name it wasn't told: {other}");
    }

    #[test]
    fn a_destination_is_a_tunnels_authority_or_a_plain_requests_url() {
        assert_eq!(destination(true, "example.com:443"), Some(("example.com".into(), 443, String::new())));
        assert_eq!(destination(false, "http://example.com/a?b=1"), Some(("example.com".into(), 80, "/a?b=1".into())));
        assert_eq!(destination(false, "/relative"), None, "only absolute-form");
        assert_eq!(destination(false, "https://example.com/"), None, "https only by CONNECT");
    }
}
