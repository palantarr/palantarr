//! An authority made on the spot, and servers showing what it signed.

// Tests' own: what fails here fails them.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, date_time_ymd};
use rustls::{ServerConfig, pki_types::PrivateKeyDer};
use tokio::net::{TcpListener, TcpStream};

use super::pem;

/// An authority of someone's own.
pub struct Authority {
    made: rcgen::Certificate,
    signs: Issuer<'static, KeyPair>,
}

impl Authority {
    pub fn new(name: &str) -> Authority {
        Authority::made(name, |_| {})
    }

    /// One that ran out.
    pub fn old(name: &str) -> Authority {
        Authority::made(name, ran_out)
    }

    fn made(name: &str, change: impl Fn(&mut CertificateParams)) -> Authority {
        let mut of = params(name, vec![]);
        of.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        change(&mut of);
        let key = KeyPair::generate().unwrap();
        Authority { made: of.self_signed(&key).unwrap(), signs: Issuer::new(of, key) }
    }

    pub fn pem(&self) -> String {
        pem(self.made.der())
    }

    pub fn der(&self) -> &[u8] {
        self.made.der()
    }

    /// A certificate for `name`, and its key.
    pub fn signs(&self, name: &str) -> (Vec<u8>, KeyPair) {
        let (cert, key) = self.signed(name, |_| {});
        (cert.der().to_vec(), key)
    }

    /// As [`Authority::signs`], both as PEM.
    pub fn signs_pem(&self, name: &str) -> (String, String) {
        let (cert, key) = self.signed(name, |_| {});
        (pem(cert.der()), pem(&key.serialize_der()).replace("CERTIFICATE", "PRIVATE KEY"))
    }

    fn signed(&self, name: &str, change: impl Fn(&mut CertificateParams)) -> (rcgen::Certificate, KeyPair) {
        let key = KeyPair::generate().unwrap();
        let mut of = params(name, vec![name.to_owned()]);
        change(&mut of);
        (of.signed_by(&key, &self.signs).unwrap(), key)
    }

    /// `app` over TLS on this machine, showing a certificate for `name`: its address.
    pub async fn server(&self, name: &str, app: axum::Router) -> String {
        serve(self.signed(name, |_| {}), app).await
    }

    /// As [`Authority::server`], its certificate's time over.
    pub async fn ran_out(&self, name: &str, app: axum::Router) -> String {
        serve(self.signed(name, ran_out), app).await
    }
}

fn params(name: &str, names: Vec<String>) -> CertificateParams {
    let mut of = CertificateParams::new(names).unwrap();
    of.distinguished_name.push(DnType::CommonName, name);
    of.not_before = date_time_ymd(2020, 1, 1);
    of.not_after = date_time_ymd(2090, 1, 1);
    of
}

fn ran_out(of: &mut CertificateParams) {
    of.not_after = date_time_ymd(2021, 1, 1);
}

async fn serve((cert, key): (rcgen::Certificate, KeyPair), app: axum::Router) -> String {
    let key = PrivateKeyDer::try_from(key.serialize_der()).unwrap();
    let tls = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], key)
        .unwrap();
    let (port, plain) =
        (TcpListener::bind("127.0.0.1:0").await.unwrap(), TcpListener::bind("127.0.0.1:0").await.unwrap());
    let (at, behind) = (port.local_addr().unwrap(), plain.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(plain, app).await });
    tokio::spawn(async move {
        let tls = tokio_rustls::TlsAcceptor::from(Arc::new(tls));
        while let Ok((socket, _)) = port.accept().await {
            let tls = tls.clone();
            tokio::spawn(async move {
                let Ok(mut theirs) = tls.accept(socket).await else { return };
                let mut ours = TcpStream::connect(behind).await.unwrap();
                let _ = tokio::io::copy_bidirectional(&mut theirs, &mut ours).await;
            });
        }
    });
    format!("https://{at}")
}
