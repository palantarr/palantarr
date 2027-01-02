//! Real cosign signatures (`tests/signatures/cosign.json`), each layer of a
//! `.sig` manifest as a registry serves it: verified against Sigstore's
//! production trusted root, offline. The tampered cases are the real ones
//! with one thing changed; each must fail. `tests/signatures/blob.json` is a
//! file's (`cosign sign-blob`), as a release's listing of its apps has.

use std::collections::BTreeMap;

use base64::Engine as _;
use palantarr_sdk::ExpectedSigner;
use palantarr_server::signing::{self, TrustedRoot};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    name: String,
    digest: String,
    payload: String,
    annotations: BTreeMap<String, String>,
    signer: ExpectedSigner,
    verified: bool,
}

#[test]
fn real_signatures_verify_and_tampered_ones_dont() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("signatures/cosign.json")).unwrap();
    let root = TrustedRoot::production_embedded();
    let mut wrong = vec![];
    for c in &cases {
        let payload = base64::engine::general_purpose::STANDARD.decode(&c.payload).unwrap();
        let got = signing::verify_cosign_layer(&payload, &c.annotations, &c.digest, &c.signer, &root);
        match (&got, c.verified) {
            (Ok(v), true) => {
                assert_eq!(v.digest, c.digest, "{}", c.name);
                assert_eq!(v.issuer, c.signer.issuer, "{}", c.name);
            }
            (Err(_), false) => {}
            _ => wrong.push(format!("{}: {got:?}", c.name)),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_signed_files_bundle_verifies_for_that_file_and_signer_alone() {
    #[derive(Deserialize)]
    struct Blob {
        digest: String,
        signer: ExpectedSigner,
        bundle: serde_json::Value,
    }
    let Blob { digest, signer, bundle } = serde_json::from_str(include_str!("signatures/blob.json")).unwrap();
    let (bundle, root) = (bundle.to_string().into_bytes(), TrustedRoot::production_embedded());
    signing::verify_sigstore_bundle(&bundle, &digest, &signer, &root).unwrap();
    let another = format!("sha256:{}", "0".repeat(64));
    assert!(signing::verify_sigstore_bundle(&bundle, &another, &signer, &root).is_err());
    let palantarrs = palantarr_server::clients::signer("1.2.0");
    assert!(signing::verify_sigstore_bundle(&bundle, &digest, &palantarrs, &root).is_err());
}
