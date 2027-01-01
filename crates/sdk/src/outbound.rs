//! Where an outbound request may lead, judged by address, not by how a name
//! is spelled: a name is resolved, every address it leads to is vetted, and
//! the connection goes to those addresses only, so it can't resolve
//! elsewhere in between (DNS rebinding). A program that fetches by itself
//! is held the same way through [`Egress`].

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

#[cfg(feature = "plugin")]
mod egress;

#[cfg(feature = "plugin")]
pub use egress::Egress;

/// How far a request may reach, narrowest first: the lesser of two
/// ([`Ord::min`]) is the one that holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    /// The public internet only: what a plugin names for itself, never this
    /// machine, a private network or a link-local address.
    Public,
    /// Anywhere on people's own networks or the internet but this machine,
    /// and never a [`forbidden_ip`]: what an admin typed for a plugin to
    /// fetch, where this machine's own ports (the server's, which trusts
    /// the login's headers) aren't theirs to point at.
    Network,
    /// Anywhere an upstream may live, people's own networks and this
    /// machine included; never a [`forbidden_ip`] (cloud metadata).
    Upstream,
}

/// The header a component's request names its [`Reach`] in
/// ([`Reach::name`]), for the host to hold it to no further than that. The
/// host takes it off before sending; one it doesn't know is refused.
pub const REACH_HEADER: &str = "x-palantarr-reach";

/// A URL's scheme, `http` or `https` in any case (as its spelling, `http`
/// or `https`), and what follows its `://`. None for any other scheme.
pub fn http_scheme(url: &str) -> Option<(&'static str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    ["http", "https"].into_iter().find(|s| scheme.eq_ignore_ascii_case(s)).map(|s| (s, rest))
}

/// Validates that `url` is an `http://` or `https://` URL whose host is not
/// obviously this machine or a private/reserved address. Delivery-time DNS
/// resolution (`Reach::Public`) still vets the final connected addresses.
pub fn check_public_url(url: &str) -> Result<(), String> {
    let local = match http_host(url)? {
        url::Host::Domain(name) => localhost(&name),
        url::Host::Ipv4(ip) => !Reach::Public.allows(IpAddr::V4(ip)),
        url::Host::Ipv6(ip) => !Reach::Public.allows(IpAddr::V6(ip)),
    };
    if local {
        return Err("cannot target this machine or a private network".into());
    }
    Ok(())
}

/// Validates that `url` is an `http://` or `https://` URL an admin may give
/// for something on their own network or the internet: its host is not
/// obviously this machine, nor a [`forbidden_ip`]. A name is still vetted
/// where it resolves ([`Reach::Network`]).
pub fn check_network_url(url: &str) -> Result<(), String> {
    let refused = match http_host(url)? {
        url::Host::Domain(name) => localhost(&name),
        url::Host::Ipv4(ip) => !Reach::Network.allows(IpAddr::V4(ip)),
        url::Host::Ipv6(ip) => !Reach::Network.allows(IpAddr::V6(ip)),
    };
    if refused {
        return Err("cannot target this machine or a link-local address".into());
    }
    Ok(())
}

/// The host of an `http(s)` URL as the request will read it:
/// percent-decoded, mapped to ASCII (fullwidth digits too) and any IPv4
/// shorthand (`127.1`) expanded.
fn http_host(url: &str) -> Result<url::Host, String> {
    let Some((_, rest)) = http_scheme(url) else {
        return Err("must start with http:// or https://".into());
    };
    // No host, a backslash (read as a slash) or a control character: not a
    // URL anyone means.
    if rest.is_empty() || rest.starts_with(['/', '?', '#']) || url.contains('\\') || url.chars().any(char::is_control) {
        return Err("invalid URL".into());
    }
    let parsed = url::Url::parse(url).map_err(|_| "invalid URL".to_owned())?;
    match parsed.host().map(|h| h.to_owned()) {
        Some(url::Host::Domain(name)) if name.trim_end_matches('.').is_empty() => Err("invalid URL".into()),
        Some(host) => Ok(host),
        None => Err("invalid URL".into()),
    }
}

/// Whether a host name names this machine.
fn localhost(name: &str) -> bool {
    let name = name.trim_end_matches('.');
    name == "localhost" || name.ends_with(".localhost")
}

/// An address nothing palantarr fetches may reach: link-local (where cloud
/// metadata lives), "this network" (0/8) or a local NAT64 prefix, however
/// it's written (IPv4-mapped IPv6 too). Private ranges are fine: upstreams
/// live on people's networks.
pub fn forbidden_ip(ip: IpAddr) -> bool {
    match unmapped(ip) {
        IpAddr::V4(v4) => v4.is_link_local() || v4.octets()[0] == 0 || METADATA_V4.contains(&v4),
        IpAddr::V6(v6) => {
            let [a, b, c, ..] = v6.segments();
            v6.is_unspecified() || (a & 0xffc0) == 0xfe80 || v6 == METADATA_V6 || [a, b, c] == LOCAL_NAT64
        }
    }
}

/// Cloud metadata services outside link-local: Alibaba's and Oracle's.
const METADATA_V4: [Ipv4Addr; 2] = [Ipv4Addr::new(100, 100, 100, 200), Ipv4Addr::new(192, 0, 0, 192)];
/// AWS's metadata service over IPv6.
const METADATA_V6: Ipv6Addr = Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254);

/// NAT64's local-use prefix (`64:ff9b:1::/48`): where in it an IPv4 address
/// sits is the network's choice, so none of it can be judged.
const LOCAL_NAT64: [u16; 3] = [0x64, 0xff9b, 1];

/// An IPv6 address carrying an IPv4 one as that IPv4 address: IPv4-mapped
/// (`::ffff:a.b.c.d`), IPv4-compatible (`::a.b.c.d`, but `::` and `::1`
/// are themselves), SIIT-translated (`::ffff:0:a.b.c.d`), through NAT64's
/// well-known prefix (`64:ff9b::/96`) or 6to4 (`2002:aabb:ccdd::/48`); a
/// Teredo address (`2001::/32`) as its client's, inverted in its last 32 bits.
fn unmapped(ip: IpAddr) -> IpAddr {
    let v4 = |hi: u16, lo: u16| IpAddr::V4(Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo)));
    match ip {
        IpAddr::V6(v6) => match v6.segments() {
            [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] | [0x2002, hi, lo, ..] | [0, 0, 0, 0, 0xffff, 0, hi, lo] => v4(hi, lo),
            [0x2001, 0, _, _, _, _, hi, lo] => v4(!hi, !lo),
            [0, 0, 0, 0, 0, 0, hi, lo] if (hi, lo) != (0, 0) && (hi, lo) != (0, 1) => v4(hi, lo),
            _ => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        },
        v4 => v4,
    }
}

/// Reachable from the public internet: not this machine, a private or
/// shared (CGNAT) network, a benchmarking one (198.18/15), multicast or
/// reserved (240/4, broadcast among it); in IPv6, unique-local,
/// site-local (`fec0::/10`, deprecated, still routed locally), discard-only
/// (`100::/64`) or documentation (`2001:db8::/32`).
fn public(ip: IpAddr) -> bool {
    match unmapped(ip) {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (b & 0xfe) == 18)
                || v4.is_multicast()
                || a >= 240)
        }
        IpAddr::V6(v6) => {
            let [first, second, third, fourth, ..] = v6.segments();
            !(v6.is_loopback()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfec0
                || v6.is_multicast()
                || [first, second, third, fourth] == [0x100, 0, 0, 0]
                || [first, second] == [0x2001, 0xdb8])
        }
    }
}

impl Reach {
    /// Every reach, narrowest first.
    pub const ALL: [Reach; 3] = [Reach::Public, Reach::Network, Reach::Upstream];

    /// Its name in [`REACH_HEADER`].
    pub fn name(self) -> &'static str {
        match self {
            Reach::Public => "public",
            Reach::Network => "network",
            Reach::Upstream => "upstream",
        }
    }

    /// The reach `name` names ([`Reach::name`]), in any case; none for one
    /// it doesn't know.
    pub fn named(name: &str) -> Option<Reach> {
        Reach::ALL.into_iter().find(|r| r.name().eq_ignore_ascii_case(name.trim()))
    }

    /// Whether a request with this reach may connect to `ip`.
    pub fn allows(self, ip: IpAddr) -> bool {
        !forbidden_ip(ip)
            && match self {
                Reach::Public => public(ip),
                Reach::Network => !unmapped(ip).is_loopback(),
                Reach::Upstream => true,
            }
    }
}

/// Whether a request with `reach` may go to `url` as it's written: an
/// address written as one is judged here, a name where it resolves.
pub fn url_reaches(url: &url::Url, reach: Reach) -> bool {
    let literal =
        url.host_str().map(|h| h.trim_start_matches('[').trim_end_matches(']')).and_then(|h| h.parse::<IpAddr>().ok());
    literal.is_none_or(|ip| reach.allows(ip))
}

/// `addrs` if every one is allowed: a name that leads anywhere it may not is
/// refused whole.
pub fn vet(host: &str, addrs: Vec<SocketAddr>, reach: Reach) -> Result<Vec<SocketAddr>, String> {
    if addrs.is_empty() {
        return Err(format!("{host} doesn't resolve"));
    }
    match addrs.iter().find(|a| !reach.allows(a.ip())) {
        Some(a) => Err(format!("{host} resolves to {}, which is not allowed", a.ip())),
        None => Ok(addrs),
    }
}

/// Resolves `host` and vets every address it leads to (`vet`).
#[cfg(feature = "plugin")]
pub async fn resolve(host: &str, port: u16, reach: Reach) -> Result<Vec<SocketAddr>, String> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let addrs = tokio::net::lookup_host((host, port)).await.map_err(|e| format!("{host} doesn't resolve: {e}"))?;
    vet(host, addrs.collect(), reach)
}

/// A name resolver for an HTTP client: only to addresses `reach` allows.
#[cfg(feature = "plugin")]
struct Resolver(Reach);

#[cfg(feature = "plugin")]
impl reqwest::dns::Resolve for Resolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let reach = self.0;
        Box::pin(async move {
            let addrs =
                resolve(name.as_str(), 0, reach).await.map_err(Box::<dyn std::error::Error + Send + Sync>::from)?;
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// A failed request's reason, `e` and every cause under it, without its URL
/// (whose query or credentials may hold a key): what's logged and told.
#[cfg(feature = "plugin")]
pub fn failure(e: reqwest::Error) -> (reqwest::Error, String) {
    let e = e.without_url();
    let mut why = e.to_string();
    let mut source = std::error::Error::source(&e);
    while let Some(cause) = source {
        why = format!("{why}: {cause}");
        source = cause.source();
    }
    (e, why)
}

/// An HTTP client that connects to a name only where `reach` allows, to the
/// very addresses it vetted. An address written as one isn't resolved: the
/// caller judges it with [`Reach::allows`].
#[cfg(feature = "plugin")]
pub fn builder(reach: Reach) -> reqwest::ClientBuilder {
    // No proxy from the environment: it would resolve the name, past the guard.
    reqwest::Client::builder().no_proxy().dns_resolver(std::sync::Arc::new(Resolver(reach)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn public_url_check_refuses_non_http_and_local_or_private_hosts() {
        for ok in ["https://example.com/hook", "http://hooks.example.org:8443/a", "https://93.184.216.34/hook"] {
            assert!(check_public_url(ok).is_ok(), "{ok}");
        }
        for bad_scheme in ["ftp://example.com/hook", "javascript:alert(1)", "not-a-url"] {
            let err = check_public_url(bad_scheme).unwrap_err();
            assert!(err.contains("http:// or https://"), "{bad_scheme}: {err}");
        }
        for local in [
            "http://localhost/hook",
            "https://foo.localhost:8080/hook",
            "http://127.0.0.1:8080/hook",
            "http://[::1]:8080/hook",
            "http://10.0.0.5/hook",
            "http://192.168.1.10/hook",
            "http://169.254.169.254/latest/meta-data",
            "http://2130706433/hook",
        ] {
            let err = check_public_url(local).unwrap_err();
            assert!(err.contains("this machine or a private network"), "{local}: {err}");
        }
    }

    #[test]
    fn public_url_check_refuses_a_local_host_however_its_written() {
        for ok in ["https://[2606:2800:220:1::1]/hook", "https://8.8.8.8./hook", "https://1.2.3.example.com/hook"] {
            assert!(check_public_url(ok).is_ok(), "{ok}");
        }
        for local in [
            "http://172.16.0.1/hook",
            "http://100.64.0.1/hook",
            "http://0.0.0.0/hook",
            "http://127.0.0.1./hook",
            "HTTP://LOCALHOST./hook",
            "http://example.com@127.0.0.1/hook",
            "http://[fd00::1]/hook",
            "http://[fe80::1]/hook",
            "http://[::]/hook",
            "http://[::ffff:127.0.0.1]/hook",
            "http://[::ffff:7f00:1]/hook",
            "http://[64:ff9b::a9fe:a9fe]/hook",
            // Shorthand IPv4, as a URL parser (and so the request) reads it.
            "http://127.1/hook",
            "http://0x7f.0.0.1/hook",
            "http://0x7f000001/hook",
            "http://0177.0.0.1/hook",
            "http://10.1/hook",
            "http://192.168.257/hook",
            // Percent-encoded, or fullwidth: decoded and mapped before it's read.
            "http://%31%32%37.1/hook",
            "http://\u{ff11}\u{ff12}\u{ff17}\u{ff0e}\u{ff10}\u{ff0e}\u{ff10}\u{ff0e}\u{ff11}/hook",
        ] {
            let Err(err) = check_public_url(local) else { panic!("{local} was accepted") };
            assert!(err.contains("this machine or a private network"), "{local}: {err}");
        }
        for invalid in ["http:///hook", "http://[::1/hook", "http://[::1]x/hook", "http://a\\b/hook"] {
            assert_eq!(check_public_url(invalid), Err("invalid URL".into()), "{invalid}");
        }
    }

    #[test]
    fn a_network_url_is_anywhere_but_this_machine_or_link_local() {
        for ok in [
            "http://192.168.1.10/favicon.ico",
            "http://nas.lan:5000/icon.png",
            "http://10.0.0.5/a",
            "http://[fd00::1]/a",
            "https://icons.example/a.png",
        ] {
            assert_eq!(check_network_url(ok), Ok(()), "{ok}");
        }
        for refused in [
            "http://localhost/a",
            "http://foo.localhost./a",
            "http://127.0.0.1:8080/a",
            "http://127.1/a",
            "http://[::1]/a",
            "http://[::ffff:127.0.0.1]/a",
            "http://0.0.0.0/a",
            "http://169.254.169.254/latest/meta-data",
            "http://100.100.100.200/a",
            "http://[fe80::1]/a",
        ] {
            let Err(err) = check_network_url(refused) else { panic!("{refused} was accepted") };
            assert!(err.contains("this machine or a link-local address"), "{refused}: {err}");
        }
        assert_eq!(check_network_url("javascript:alert(1)"), Err("must start with http:// or https://".into()));
        assert_eq!(check_network_url("http:///a"), Err("invalid URL".into()));
    }

    #[test]
    fn an_upstream_may_be_anywhere_but_link_local() {
        for ok in ["127.0.0.1", "::1", "192.168.1.10", "10.0.0.5", "fd00::1", "93.184.216.34"] {
            assert!(Reach::Upstream.allows(ip(ok)), "{ok}");
        }
        for no in ["169.254.169.254", "::ffff:169.254.169.254", "fe80::1", "0.0.0.0", "::"] {
            assert!(!Reach::Upstream.allows(ip(no)), "{no}");
            assert!(forbidden_ip(ip(no)), "{no}");
        }
    }

    #[test]
    fn a_network_reach_is_anywhere_but_this_machine_or_link_local() {
        for ok in ["192.168.1.10", "10.0.0.5", "172.16.0.1", "fd00::1", "93.184.216.34", "2606:4700::1111"] {
            assert!(Reach::Network.allows(ip(ok)), "{ok}");
        }
        for no in [
            "127.0.0.1",
            "127.8.9.10",
            "::1",
            "::ffff:127.0.0.1",
            "::127.0.0.1",
            "2002:7f00:1::",
            "169.254.169.254",
            "fd00:ec2::254",
            "fe80::1",
            "0.0.0.0",
            "::",
        ] {
            assert!(!Reach::Network.allows(ip(no)), "{no}");
        }
    }

    #[test]
    fn a_network_name_is_judged_by_where_it_resolves() {
        let at = |s: &str| SocketAddr::new(ip(s), 80);
        assert_eq!(vet("nas.lan", vec![at("192.168.1.10")], Reach::Network), Ok(vec![at("192.168.1.10")]));
        for to in ["127.0.0.1", "::1", "169.254.169.254", "fd00:ec2::254"] {
            let refused = vet("rebound.example", vec![at("192.168.1.10"), at(to)], Reach::Network).unwrap_err();
            assert!(refused.contains("not allowed"), "{to}: {refused}");
        }
    }

    #[test]
    fn a_reach_is_named_and_the_narrower_of_two_holds() {
        for reach in Reach::ALL {
            assert_eq!(Reach::named(reach.name()), Some(reach));
        }
        assert_eq!(Reach::named("Network"), Some(Reach::Network));
        assert_eq!(Reach::named("everywhere"), None);
        assert_eq!(Reach::Upstream.min(Reach::Network), Reach::Network);
        assert_eq!(Reach::Network.min(Reach::Public), Reach::Public);
    }

    #[test]
    fn every_cloud_metadata_address_is_forbidden_however_written() {
        for no in [
            "fd00:ec2::254",      // AWS, over IPv6
            "100.100.100.200",    // Alibaba
            "192.0.0.192",        // Oracle
            "64:ff9b::a9fe:a9fe", // 169.254.169.254 through NAT64
            "64:ff9b::6464:64c8", // 100.100.100.200 through NAT64
        ] {
            assert!(forbidden_ip(ip(no)), "{no}");
        }
        assert!(Reach::Upstream.allows(ip("64:ff9b::c0a8:10a")), "192.168.1.10 through NAT64 is an upstream");
        assert!(!Reach::Public.allows(ip("64:ff9b::c0a8:10a")), "and not public");
    }

    #[test]
    fn this_network_and_local_nat64_are_forbidden() {
        // 0.0.0.0/8 reaches this machine; a local-use NAT64 prefix (64:ff9b:1::/48)
        // embeds an IPv4 address where it likes, so none of it is judged.
        for no in ["0.1.2.3", "0.0.0.1", "64:ff9b:1::a9fe:a9fe", "64:ff9b:1:ffff::1"] {
            assert!(forbidden_ip(ip(no)), "{no}");
        }
    }

    #[test]
    fn reserved_and_benchmark_networks_are_not_public() {
        for no in ["198.18.0.1", "198.19.255.254", "240.0.0.1", "250.1.2.3"] {
            assert!(!Reach::Public.allows(ip(no)), "{no}");
        }
        for ok in ["198.17.255.255", "198.20.0.1", "239.255.255.255"] {
            assert!(!forbidden_ip(ip(ok)), "{ok}");
        }
    }

    #[test]
    fn a_plugin_named_host_is_public_only() {
        for ok in ["93.184.216.34", "2606:4700::1111", "8.8.8.8"] {
            assert!(Reach::Public.allows(ip(ok)), "{ok}");
        }
        for no in [
            "127.0.0.1",
            "127.8.9.10",
            "::1",
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.10",
            "100.64.0.1",
            "fd12:3456::1",
            "fc00::1",
            "::ffff:10.0.0.1",
            "::ffff:127.0.0.1",
            "169.254.169.254",
            "fe80::1",
            "224.0.0.1",
            "ff02::1",
            "255.255.255.255",
            "0.0.0.0",
        ] {
            assert!(!Reach::Public.allows(ip(no)), "{no}");
        }
    }

    #[test]
    fn an_ipv4_address_carried_in_ipv6_is_judged_as_itself() {
        // IPv4-compatible (::a.b.c.d) and 6to4 (2002:aabb:ccdd::/48).
        for no in ["::10.0.0.1", "::127.0.0.1", "2002:a00:1::1", "2002:7f00:1::", "2002:c0a8:10a:1::5"] {
            assert!(!Reach::Public.allows(ip(no)), "{no}");
        }
        for no in ["::169.254.169.254", "2002:a9fe:a9fe::1", "2002:6464:64c8::"] {
            assert!(forbidden_ip(ip(no)), "{no}");
        }
        assert!(Reach::Upstream.allows(ip("2002:c0a8:10a::1")), "192.168.1.10 by 6to4 is an upstream");
        assert!(Reach::Public.allows(ip("2002:5db8:d822::1")), "93.184.216.34 by 6to4 is public");
        assert!(Reach::Upstream.allows(ip("::1")), "loopback isn't 0.0.0.1");
    }

    #[test]
    fn an_ipv4_address_translated_or_tunnelled_is_judged_as_itself() {
        // SIIT (::ffff:0:a.b.c.d), and Teredo (2001::/32) its client's,
        // carried inverted in its last 32 bits.
        for no in ["::ffff:0:a00:1", "::ffff:0:7f00:1", "2001:0:4136:e378:8000:63bf:f5ff:fffe", "2001::80ff:fffe"] {
            assert!(!Reach::Public.allows(ip(no)), "{no}");
        }
        for no in ["::ffff:0:a9fe:a9fe", "2001:0:4136:e378:8000:63bf:5601:5601"] {
            assert!(forbidden_ip(ip(no)), "{no}");
        }
        assert!(Reach::Public.allows(ip("::ffff:0:5db8:d822")), "93.184.216.34 by SIIT is public");
        assert!(Reach::Public.allows(ip("2001:0:4136:e378:8000:63bf:a247:27dd")), "and by Teredo");
    }

    #[test]
    fn discard_and_documentation_ipv6_are_not_public() {
        for no in ["100::1", "100::ffff:ffff:ffff:ffff", "2001:db8::1", "2001:db8:ffff::5"] {
            assert!(!Reach::Public.allows(ip(no)), "{no}");
        }
        for ok in ["100:0:0:1::1", "2001:db9::1", "2001:4860::8888"] {
            assert!(Reach::Public.allows(ip(ok)), "{ok}");
        }
    }

    #[test]
    fn site_local_ipv6_is_not_public() {
        for no in ["fec0::1", "feff:ffff::1"] {
            assert!(!Reach::Public.allows(ip(no)), "{no}");
        }
    }

    #[test]
    fn a_name_leading_anywhere_refused_is_refused_whole() {
        let at = |s: &str| SocketAddr::new(ip(s), 443);
        assert_eq!(vet("api.example", vec![at("93.184.216.34")], Reach::Public), Ok(vec![at("93.184.216.34")]));
        let mixed = vet("api.example", vec![at("93.184.216.34"), at("127.0.0.1")], Reach::Public).unwrap_err();
        assert!(mixed.contains("api.example") && mixed.contains("127.0.0.1"), "{mixed}");
        assert!(vet("nowhere.example", vec![], Reach::Upstream).is_err());
    }
}

#[cfg(all(test, feature = "plugin"))]
mod resolving_tests {
    use super::*;

    /// The chain of an error's causes, as one line.
    fn told(e: &reqwest::Error) -> String {
        let mut why = e.to_string();
        let mut source = std::error::Error::source(e);
        while let Some(cause) = source {
            why = format!("{why}: {cause}");
            source = cause.source();
        }
        why
    }

    #[tokio::test]
    async fn a_client_connects_only_where_a_name_may_lead() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            axum::serve(listener, axum::Router::new().route("/", axum::routing::get(|| async { "ok" }))).await
        });
        // `localhost` is a name: resolved, then judged by its address.
        let url = format!("http://localhost:{port}/");
        let public = builder(Reach::Public).build().unwrap();
        let refused = public.get(&url).send().await.unwrap_err();
        assert!(told(&refused).contains("not allowed"), "{}", told(&refused));
        let upstream = builder(Reach::Upstream).build().unwrap();
        assert_eq!(upstream.get(&url).send().await.unwrap().text().await.unwrap(), "ok");
    }

    #[tokio::test]
    async fn a_network_client_refuses_a_name_leading_here_every_redirect_included() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let back = format!("http://localhost:{port}/");
        let app = axum::Router::new().route("/", axum::routing::get(|| async { "ok" })).route(
            "/go",
            axum::routing::get(move || {
                let to = back.clone();
                async move { axum::response::Redirect::temporary(&to) }
            }),
        );
        tokio::spawn(async move { axum::serve(listener, app).await });
        // `nas.test` stands in for a service on the admin's network: mapped
        // here past the resolver, so the redirect's name is the one judged.
        let network = builder(Reach::Network).resolve("nas.test", ([127, 0, 0, 1], port).into()).build().unwrap();
        assert_eq!(network.get(format!("http://nas.test:{port}/")).send().await.unwrap().text().await.unwrap(), "ok");
        for url in [format!("http://localhost:{port}/"), format!("http://nas.test:{port}/go")] {
            let refused = network.get(&url).send().await.unwrap_err();
            assert!(told(&refused).contains("not allowed"), "{url}: {}", told(&refused));
        }
    }
}
