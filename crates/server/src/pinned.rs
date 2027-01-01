//! A client for an address whose certificate nobody public signed: it
//! trusts the certificates it was told of by their SHA-256, over a
//! connection already trusted, and no other, whoever signed that.
//!
//! What's checked is which certificate it is, and that whoever shows it
//! holds its key. Its name and dates aren't: being that one is the proof.

use std::{sync::Arc, time::Duration};

use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, Error, OtherError, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use sha2::{Digest as _, Sha256};

/// How long an address has to take a connection.
const CONNECT: Duration = Duration::from_secs(10);

/// It shows a certificate other than those it was told of.
#[derive(Debug)]
struct Another {
    shown: String,
}

impl std::fmt::Display for Another {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "it shows a certificate the server didn't say it has (SHA-256 {})", self.shown)
    }
}

impl std::error::Error for Another {}

/// Takes the certificates of these SHA-256s, in lower-case hex.
#[derive(Debug)]
struct Pins {
    certificates: Vec<String>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pins {
    fn verify_server_cert(
        &self,
        shown: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let shown = hex::encode(Sha256::digest(shown));
        if self.certificates.contains(&shown) {
            return Ok(ServerCertVerified::assertion());
        }
        Err(CertificateError::Other(OtherError(Arc::new(Another { shown }))).into())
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

/// A client for one address, showing one of `certificates`; none told of,
/// whatever this device trusts. It's sent nowhere else.
pub(crate) fn client(certificates: &[String]) -> Result<reqwest::Client, String> {
    let builder = reqwest::Client::builder().connect_timeout(CONNECT).redirect(reqwest::redirect::Policy::none());
    let builder = if certificates.is_empty() {
        builder
    } else {
        let provider = Arc::new(aws_lc_rs::default_provider());
        let pins = Pins { certificates: certificates.to_vec(), provider: provider.clone() };
        let tls = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(pins))
            .with_no_client_auth();
        builder.tls_backend_preconfigured(tls)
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
