//! Which certificates are taken from a server, where its owner signed its
//! own: what a user said of that one server ([`Trust`]), beside what the
//! device trusts already, which is always asked first. So one address may
//! show a public authority's certificate away and its owner's at home.
//!
//! One rule ([`Rule`]) for the app's own calls, through a client made by
//! [`Trust::on`], and for its window, which asks [`Rule::takes`] what the
//! system's web view refused. Besides, [`exactly`]: a client for an address
//! whose certificate a server told of, over a connection already trusted.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    sync::{Arc, Mutex},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use palantarr_sdk::sync::Locked as _;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, Error, OtherError, RootCertStore, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use x509_cert::{
    Certificate as X509,
    der::{Decode as _, oid::db::rfc4519::CN},
    ext::pkix::{BasicConstraints, SubjectAltName, name::GeneralName},
    name::Name,
};

#[cfg(any(test, feature = "testing"))]
pub mod testing;

/// How long an address has to take a connection.
const CONNECT: Duration = Duration::from_secs(10);
/// How a PEM certificate begins and ends.
const PEM: (&str, &str) = ("-----BEGIN CERTIFICATE-----", "-----END CERTIFICATE-----");

/// What a user said of one server's certificates: nothing, unless they did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Trust {
    /// The certificate of an authority of its owner's own, as PEM: what it
    /// signed is taken, for its name and while it's good.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authority: Option<String>,
    /// The SHA-256s, in hex, of certificates taken as they are, by the host
    /// (and port) that showed each: a server and its login may be two.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub certificates: BTreeMap<String, String>,
    /// Any certificate is taken, so anyone on the way may be the server.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unchecked: bool,
}

impl Trust {
    /// Whether nothing was said: only what the device trusts is taken.
    pub fn is_none(&self) -> bool {
        *self == Trust::default()
    }

    /// The rule of it; an authority that isn't one refused.
    pub fn rule(&self) -> Result<Rule, String> {
        let provider = Arc::new(aws_lc_rs::default_provider());
        let authority = match &self.authority {
            Some(pem) => Some(signed_by(authority(pem.as_bytes())?.0, &provider)?),
            None => None,
        };
        let certificates = self.certificates.values().map(|c| c.to_lowercase()).collect();
        Ok(Rule { authority, certificates, unchecked: self.unchecked })
    }

    /// `builder` taking what the device trusts, and what this says. What it
    /// refuses is left in `refused`, to be shown.
    pub fn on(
        &self,
        builder: reqwest::ClientBuilder,
        refused: Option<&Refused>,
    ) -> Result<reqwest::ClientBuilder, String> {
        if self.is_none() && refused.is_none() {
            return Ok(builder);
        }
        let provider = Arc::new(aws_lc_rs::default_provider());
        let device = rustls_platform_verifier::Verifier::new(provider.clone()).map_err(|e| e.to_string())?;
        let refused = refused.cloned().unwrap_or_default();
        with(builder, Checks { device: Some(Arc::new(device)), rule: self.rule()?, refused, provider })
    }
}

/// The certificate last refused, as it was shown.
#[derive(Clone, Debug, Default)]
pub struct Refused(Arc<Mutex<Option<Vec<u8>>>>);

impl Refused {
    /// What a page is told of it.
    pub fn shown(&self) -> Option<Shown> {
        let der = self.0.locked().clone()?;
        // told: one that can't be read is refused all the same, by its print.
        Some(shown(&der).unwrap_or_else(|_| Shown { sha256: print(&der), ..Shown::default() }))
    }
}

/// A certificate, as a person tells it from another.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Shown {
    /// Its own name, else the first address it's for.
    pub name: String,
    /// Who signed it.
    pub issuer: String,
    /// Its last moment, as RFC 3339 has it.
    pub expires: String,
    /// In lower-case hex.
    pub sha256: String,
}

/// What's taken beyond what the device trusts.
#[derive(Clone, Debug)]
pub struct Rule {
    authority: Option<Arc<WebPkiServerVerifier>>,
    certificates: Vec<String>,
    unchecked: bool,
}

impl Rule {
    /// Whether any certificate is taken.
    pub fn checks_nothing(&self) -> bool {
        self.unchecked
    }

    /// Whether `leaf`, shown by `host` with `rest` of its chain, is taken.
    /// A web view asks once the device has refused it.
    pub fn takes(&self, host: &str, leaf: &[u8], rest: &[Vec<u8>]) -> bool {
        let Ok(name) = ServerName::try_from(host.trim_start_matches('[').trim_end_matches(']').to_owned()) else {
            return false;
        };
        let rest: Vec<_> = rest.iter().map(|c| CertificateDer::from(c.as_slice())).collect();
        self.check(&CertificateDer::from(leaf), &rest, &name, UnixTime::now()).is_ok()
    }

    fn check(
        &self,
        leaf: &CertificateDer<'_>,
        rest: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        now: UnixTime,
    ) -> Result<(), Error> {
        if self.unchecked || self.certificates.contains(&print(leaf)) {
            return Ok(());
        }
        match &self.authority {
            Some(authority) => authority.verify_server_cert(leaf, rest, name, &[], now).map(|_| ()),
            None => Err(CertificateError::Other(OtherError(Arc::new(Another { shown: print(leaf) }))).into()),
        }
    }
}

/// It shows a certificate other than those it was told of.
#[derive(Debug)]
struct Another {
    shown: String,
}

impl std::fmt::Display for Another {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "it shows a certificate that isn't trusted (SHA-256 {})", self.shown)
    }
}

impl std::error::Error for Another {}

/// A connection's checks: the device's, where it's asked, then the rule's.
/// Whoever shows a certificate holds its key, whatever else is taken.
#[derive(Debug)]
struct Checks {
    device: Option<Arc<dyn ServerCertVerifier>>,
    rule: Rule,
    refused: Refused,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Checks {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        rest: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let device = self.device.as_ref().map(|d| d.verify_server_cert(leaf, rest, name, ocsp, now));
        if let Some(Ok(trusted)) = device {
            return Ok(trusted);
        }
        let Err(why) = self.rule.check(leaf, rest, name, now) else { return Ok(ServerCertVerified::assertion()) };
        *self.refused.0.locked() = Some(leaf.to_vec());
        // The device's reason is the plainer, unless an authority was given.
        Err(device.and_then(Result::err).filter(|_| self.rule.authority.is_none()).unwrap_or(why))
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, signed, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, signed, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// The authority whose certificate is in `file` (PEM, with whatever else is
/// in it, or DER), as PEM, and what to show of it. A server's own
/// certificate isn't one, nor is one that ran out.
pub fn read_authority(file: &[u8]) -> Result<(String, Shown), String> {
    let (der, shown) = authority(file)?;
    Ok((pem(&der), shown))
}

fn pem(der: &[u8]) -> String {
    let mut pem = format!("{}\n", PEM.0);
    for line in STANDARD.encode(der).as_bytes().chunks(64) {
        let _ = writeln!(pem, "{}", String::from_utf8_lossy(line)); // told: a string takes it
    }
    format!("{pem}{}\n", PEM.1)
}

fn authority(file: &[u8]) -> Result<(Vec<u8>, Shown), String> {
    let found = in_file(file)?;
    let signs = |der: &Vec<u8>| {
        let cert = X509::from_der(der).ok()?;
        let (_, can) = cert.tbs_certificate.get::<BasicConstraints>().ok()??;
        can.ca.then_some(())
    };
    let der = found
        .into_iter()
        .find(|der| signs(der).is_some())
        .ok_or("that's a server's own certificate, not an authority's: nothing else is signed by it")?;
    let shown = shown(&der)?;
    if chrono::DateTime::parse_from_rfc3339(&shown.expires).is_ok_and(|until| until < chrono::Utc::now()) {
        return Err(format!("{} ran out on {}", shown.name, shown.expires.split('T').next().unwrap_or_default()));
    }
    Ok((der, shown))
}

/// The certificates in `file` (PEM, or one as DER), as DER.
pub fn in_file(file: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    const PART: &str = "the certificate in that isn't whole";
    let text = String::from_utf8_lossy(file);
    if !text.contains(PEM.0) {
        return X509::from_der(file)
            .map(|_| vec![file.to_vec()])
            .map_err(|_| "there's no certificate in that".to_owned());
    }
    let inside = text.split(PEM.0).skip(1).filter_map(|after| after.split_once(PEM.1)).map(|(inside, _)| {
        let inside: String = inside.split_whitespace().collect();
        STANDARD.decode(inside).map_err(|_| PART.to_owned())
    });
    let found = inside.collect::<Result<Vec<_>, _>>()?;
    if found.is_empty() { Err(PART.into()) } else { Ok(found) }
}

/// The SHA-256 of the certificate `file` begins with: whose it is, its
/// authorities' after it.
pub(crate) fn first_print(file: &[u8]) -> Result<String, String> {
    in_file(file)?.first().map(|der| print(der)).ok_or_else(|| "there's no certificate in that".to_owned())
}

fn shown(der: &[u8]) -> Result<Shown, String> {
    let cert = X509::from_der(der).map_err(|e| format!("it can't be read: {e}"))?.tbs_certificate;
    let address = || {
        let (_, names) = cert.get::<SubjectAltName>().ok()??;
        names.0.iter().find_map(|name| match name {
            GeneralName::DnsName(name) => Some(name.to_string()),
            GeneralName::IpAddress(ip) => match ip.as_bytes().len() {
                4 => <[u8; 4]>::try_from(ip.as_bytes()).ok().map(|ip| std::net::Ipv4Addr::from(ip).to_string()),
                _ => <[u8; 16]>::try_from(ip.as_bytes()).ok().map(|ip| std::net::Ipv6Addr::from(ip).to_string()),
            },
            _ => None,
        })
    };
    let until = cert.validity.not_after.to_unix_duration().as_secs();
    let expires = i64::try_from(until).ok().and_then(|at| chrono::DateTime::from_timestamp(at, 0));
    Ok(Shown {
        name: called(&cert.subject).or_else(address).unwrap_or_default(),
        issuer: called(&cert.issuer).unwrap_or_default(),
        expires: expires.map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)).unwrap_or_default(),
        sha256: print(der),
    })
}

/// What a name's called: its common name, else all of it.
fn called(name: &Name) -> Option<String> {
    let common = name.0.iter().flat_map(|part| part.0.iter()).find(|part| part.oid == CN);
    let text = common.map(|part| String::from_utf8_lossy(part.value.value()).into_owned());
    text.or_else(|| Some(name.to_string())).filter(|text| !text.trim().is_empty())
}

fn print(der: &[u8]) -> String {
    hex::encode(Sha256::digest(der))
}

/// Takes what the authority `der` signed.
fn signed_by(der: Vec<u8>, provider: &Arc<CryptoProvider>) -> Result<Arc<WebPkiServerVerifier>, String> {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(der)).map_err(|e| format!("the authority's certificate can't be used: {e}"))?;
    WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone()).build().map_err(|e| e.to_string())
}

fn with(builder: reqwest::ClientBuilder, checks: Checks) -> Result<reqwest::ClientBuilder, String> {
    let tls = ClientConfig::builder_with_provider(checks.provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(checks))
        .with_no_client_auth();
    Ok(builder.tls_backend_preconfigured(tls))
}

/// A client for one address, showing one of `certificates`; none told of,
/// whatever this device and `trust` take. It's sent nowhere else.
pub(crate) fn exactly(certificates: &[String], trust: &Trust) -> Result<reqwest::Client, String> {
    let builder = reqwest::Client::builder().connect_timeout(CONNECT).redirect(reqwest::redirect::Policy::none());
    let builder = if certificates.is_empty() {
        trust.on(builder, None)?
    } else {
        let rule = Rule { authority: None, certificates: certificates.to_vec(), unchecked: false };
        let provider = Arc::new(aws_lc_rs::default_provider());
        with(builder, Checks { device: None, rule, refused: Refused::default(), provider })?
    };
    builder.build().map_err(|e| format!("no client for it: {e}"))
}

/// Why there was no answer, down to its cause, without the address asked:
/// it has a grant in it.
pub(crate) fn why(e: reqwest::Error) -> String {
    let e = e.without_url();
    let mut cause: &dyn std::error::Error = &e;
    while let Some(deeper) = cause.source() {
        cause = deeper;
    }
    cause.to_string()
}

#[cfg(test)]
mod tests {
    use super::{testing::Authority, *};

    /// What asking `at` with `trust` came to, and what it showed if refused.
    async fn asked(at: &str, trust: &Trust) -> (bool, Option<Shown>) {
        let refused = Refused::default();
        let http = trust.on(reqwest::Client::builder(), Some(&refused)).unwrap().build().unwrap();
        (http.get(at).send().await.is_ok(), refused.shown())
    }

    fn of(authority: &Authority) -> Trust {
        Trust { authority: Some(authority.pem()), ..Trust::default() }
    }

    fn app() -> axum::Router {
        axum::Router::new().fallback(|| async { "here" })
    }

    #[tokio::test]
    async fn what_an_authority_signed_is_taken_once_its_given_and_not_before() {
        let (home, other) = (Authority::new("Home"), Authority::new("Other"));
        let at = home.server("127.0.0.1", app()).await;
        let (reached, shown) = asked(&at, &Trust::default()).await;
        let shown = shown.unwrap();
        assert!(!reached);
        assert_eq!((shown.name.as_str(), shown.issuer.as_str()), ("127.0.0.1", "Home"));
        assert!(shown.expires.contains('T') && shown.sha256.len() == 64, "{shown:?}");

        assert_eq!(asked(&at, &of(&home)).await, (true, None));
        assert!(!asked(&at, &of(&other)).await.0, "another's");
    }

    #[tokio::test]
    async fn an_authority_vouches_for_the_name_and_the_dates_too() {
        let home = Authority::new("Home");
        let elsewhere = home.server("nas.example.com", app()).await;
        assert!(!asked(&elsewhere, &of(&home)).await.0, "it's for another name");
        let old = home.ran_out("127.0.0.1", app()).await;
        assert!(!asked(&old, &of(&home)).await.0, "it ran out");
    }

    #[tokio::test]
    async fn one_certificate_is_taken_as_it_is_and_no_other_in_its_place() {
        let home = Authority::new("Home");
        let (first, second) = (home.server("nas.example.com", app()).await, home.server("127.0.0.1", app()).await);
        let shown = asked(&first, &Trust::default()).await.1.unwrap();
        let this = Trust { certificates: [("nas".to_owned(), shown.sha256.to_uppercase())].into(), ..Trust::default() };
        assert!(asked(&first, &this).await.0, "whatever it says of itself");
        let (reached, other) = asked(&second, &this).await;
        assert!(!reached && other.unwrap().sha256 != shown.sha256, "it changed");
    }

    #[tokio::test]
    async fn unchecked_takes_any() {
        let any = Trust { unchecked: true, ..Trust::default() };
        let home = Authority::new("Home");
        assert!(asked(&home.server("nas.example.com", app()).await, &any).await.0);
        assert!(asked(&home.ran_out("nas.example.com", app()).await, &any).await.0);
    }

    /// A web view asks of what it was shown, and the answer is the calls'.
    #[test]
    fn the_windows_rule_is_the_same() {
        let (home, other) = (Authority::new("Home"), Authority::new("Other"));
        let leaf = home.signs("nas.example.com").0;
        let takes = |trust: &Trust, host: &str| trust.rule().unwrap().takes(host, &leaf, &[]);
        assert!(takes(&of(&home), "nas.example.com"));
        assert!(!takes(&of(&home), "other.example.com"));
        assert!(!takes(&of(&other), "nas.example.com"));
        assert!(!takes(&Trust::default(), "nas.example.com"));
        assert!(!of(&home).rule().unwrap().takes("nas.example.com", b"not one", &[]));
        assert!(!of(&home).rule().unwrap().takes("", &leaf, &[]));
        let v6 = home.signs("::1").0;
        assert!(of(&home).rule().unwrap().takes("[::1]", &v6, &[]));
    }

    #[test]
    fn only_an_authority_is_kept_as_one() {
        let home = Authority::new("Home");
        let (pem, shown) = read_authority(home.pem().as_bytes()).unwrap();
        assert_eq!((shown.name.as_str(), pem.clone()), ("Home", read_authority(home.der()).unwrap().0));
        // Whatever else a file holds, a key above all, isn't kept.
        let (leaf, key) = home.signs_pem("nas.example.com");
        let bundle = format!("{key}{leaf}some words\r\n{}", home.pem());
        assert_eq!(read_authority(bundle.as_bytes()).unwrap(), (pem, shown));

        for (file, why) in [
            (leaf.as_bytes(), "a server's own certificate"),
            (key.as_bytes(), "no certificate"),
            (b"".as_slice(), "no certificate"),
            (b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----".as_slice(), "a server's own"),
            (b"-----BEGIN CERTIFICATE-----\nAAAA".as_slice(), "isn't whole"),
            (b"-----BEGIN CERTIFICATE-----\n!\n-----END CERTIFICATE-----".as_slice(), "isn't whole"),
        ] {
            let said = read_authority(file).unwrap_err();
            assert!(said.contains(why), "{said}");
        }
        assert!(read_authority(Authority::old("Before").pem().as_bytes()).unwrap_err().contains("ran out"));
        let not_one = Trust { authority: Some(leaf), ..Trust::default() };
        assert!(not_one.rule().is_err());
    }

    #[test]
    fn nothing_said_is_kept_as_nothing() {
        assert_eq!(serde_json::to_value(Trust::default()).unwrap(), serde_json::json!({}));
        assert!(serde_json::from_str::<Trust>("{}").unwrap().is_none());
    }
}
