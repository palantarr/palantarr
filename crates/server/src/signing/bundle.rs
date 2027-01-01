//! Sigstore bundles: a cosign layer or an OCI referrer's bundle, verified
//! against Sigstore's trusted root and the expected signer.

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use base64::Engine as _;
use palantarr_sdk::ExpectedSigner;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sigstore_verify::{
    VerificationPolicy, Verifier,
    crypto::CertificateInfo,
    types::{Artifact, Bundle, Sha256Hash},
};
use x509_cert::{
    Certificate,
    der::{DecodePem, Encode},
};

use super::VerifiedSignature;

/// The annotation a keyless cosign layer carries its certificate in.
pub(super) const COSIGN_CERTIFICATE: &str = "dev.sigstore.cosign/certificate";

/// The annotation a signer binds a version with (`cosign sign -a
/// org.opencontainers.image.version=<version>`).
pub(super) const VERSION_ANNOTATION: &str = "org.opencontainers.image.version";

/// How long a fetched trusted root is used before it's fetched again.
const ROOT_TTL: Duration = Duration::from_secs(24 * 60 * 60);
/// How soon a failed fetch is tried again.
const ROOT_RETRY: Duration = Duration::from_secs(60 * 60);
/// How long its fetch may take: whatever is being verified waits for it.
const ROOT_WAIT: Duration = Duration::from_secs(15);

/// Sigstore's trust material (Fulcio's certificates, the logs' keys): what a
/// signature is proven against.
#[derive(Clone)]
pub struct TrustedRoot(Arc<sigstore_verify::trust_root::TrustedRoot>);

impl TrustedRoot {
    /// The production root as this build carries it, for offline use and as
    /// the fallback when it can't be refreshed.
    pub fn production_embedded() -> Self {
        let root = sigstore_verify::trust_root::TrustedRoot::from_json(
            sigstore_verify::trust_root::SIGSTORE_PRODUCTION_TRUSTED_ROOT,
        )
        .expect("the embedded Sigstore root parses");
        TrustedRoot(Arc::new(root))
    }

    /// The production root, fetched and checked through Sigstore's TUF
    /// repository, and how long to keep it; the embedded one, for a shorter
    /// while, if that fails.
    async fn production() -> (Self, Duration) {
        let config = sigstore_verify::trust_root::TufConfig::production().without_cache();
        Self::fetched(sigstore_verify::trust_root::TrustedRoot::from_tuf(config), ROOT_WAIT).await
    }

    /// The root `fetch` brings within `wait`, else the embedded one, and how
    /// long to keep it.
    async fn fetched<E: std::fmt::Display>(
        fetch: impl Future<Output = Result<sigstore_verify::trust_root::TrustedRoot, E>>,
        wait: Duration,
    ) -> (Self, Duration) {
        let fetched = tokio::time::timeout(wait, fetch).await;
        match fetched.map_err(|_| "no answer in time".to_owned()).and_then(|r| r.map_err(|e| e.to_string())) {
            Ok(root) => (TrustedRoot(Arc::new(root)), ROOT_TTL),
            Err(e) => {
                tracing::warn!(error = %e, "couldn't refresh Sigstore's trusted root; using the one built in");
                (Self::production_embedded(), ROOT_RETRY)
            }
        }
    }
}

/// Verifies one layer of a classic cosign `.sig` manifest: the SimpleSigning
/// `payload`, with its signature, Fulcio certificate and Rekor entry in the
/// layer's `annotations`. It's verified as cosign does, as a v0.1 Sigstore
/// bundle: the certificate chains to the trusted root's Fulcio, the log's
/// signed entry timestamp proves the entry, the signature fell within the
/// certificate's validity, and the payload names the artifact's digest.
pub fn verify_cosign_layer(
    payload: &[u8],
    annotations: &BTreeMap<String, String>,
    expected_digest: &str,
    expected: &ExpectedSigner,
    root: &TrustedRoot,
) -> Result<VerifiedSignature, String> {
    let bundle = cosign_layer_bundle(payload, annotations)?;
    let verified = verify_bundle(Artifact::from_blob(payload), &bundle, expected, root)?;
    let doc: Value = serde_json::from_slice(payload).map_err(|e| format!("invalid SimpleSigning payload JSON: {e}"))?;
    let signed_digest = doc["critical"]["image"]["docker-manifest-digest"]
        .as_str()
        .ok_or_else(|| "SimpleSigning payload missing critical.image.docker-manifest-digest".to_owned())?;
    if signed_digest != expected_digest {
        return Err(format!("signed digest '{signed_digest}' does not match artifact digest '{expected_digest}'"));
    }
    Ok(VerifiedSignature { digest: expected_digest.to_owned(), version: payload_version(&doc), ..verified })
}

/// The version a SimpleSigning payload binds: [`VERSION_ANNOTATION`] among
/// its optional claims, where `cosign sign -a` puts it.
fn payload_version(doc: &Value) -> Option<String> {
    doc["optional"][VERSION_ANNOTATION].as_str().map(str::to_owned)
}

/// The version a bundle's DSSE statement binds for its subject `hex`:
/// [`VERSION_ANNOTATION`] among that subject's annotations, where `cosign
/// sign -a` puts it. A bundle signing a message digest binds none.
fn statement_version(bundle: &Value, hex: &str) -> Option<String> {
    let payload = bundle["dsseEnvelope"]["payload"].as_str()?;
    let payload = base64::engine::general_purpose::STANDARD.decode(payload).ok()?;
    let statement: Value = serde_json::from_slice(&payload).ok()?;
    let subject = statement["subject"]
        .as_array()?
        .iter()
        .find(|s| s["digest"]["sha256"].as_str().is_some_and(|d| d.eq_ignore_ascii_case(hex)))?;
    subject["annotations"][VERSION_ANNOTATION].as_str().map(str::to_owned)
}

/// Verifies a Sigstore bundle (an OCI referrer's) for the artifact with
/// `expected_digest`: a DSSE statement naming it, or a signature over it.
pub fn verify_sigstore_bundle(
    bundle_json: &[u8],
    expected_digest: &str,
    expected: &ExpectedSigner,
    root: &TrustedRoot,
) -> Result<VerifiedSignature, String> {
    let text = std::str::from_utf8(bundle_json).map_err(|e| format!("Sigstore bundle isn't UTF-8: {e}"))?;
    let bundle = Bundle::from_json(text).map_err(|e| format!("invalid Sigstore bundle: {e}"))?;
    let hex =
        expected_digest.strip_prefix("sha256:").ok_or_else(|| format!("unsupported digest '{expected_digest}'"))?;
    let digest = Sha256Hash::from_hex(hex).map_err(|e| format!("invalid digest '{expected_digest}': {e}"))?;
    let verified = verify_bundle(Artifact::from_digest(digest), &bundle, expected, root)?;
    // What's verified is the envelope's payload, read again as JSON.
    let doc: Value = serde_json::from_str(text).map_err(|e| format!("invalid Sigstore bundle: {e}"))?;
    Ok(VerifiedSignature { digest: expected_digest.to_owned(), version: statement_version(&doc, hex), ..verified })
}

/// The production trusted root, refreshed daily.
pub async fn trusted_root() -> TrustedRoot {
    static ROOT: tokio::sync::Mutex<Option<(TrustedRoot, Instant)>> = tokio::sync::Mutex::const_new(None);
    let mut held = ROOT.lock().await;
    if let Some((root, until)) = held.as_ref()
        && Instant::now() < *until
    {
        return root.clone();
    }
    let (root, keep) = TrustedRoot::production().await;
    *held = Some((root.clone(), Instant::now() + keep));
    root
}

/// A cosign layer's annotations as the v0.1 bundle they amount to.
fn cosign_layer_bundle(payload: &[u8], annotations: &BTreeMap<String, String>) -> Result<Bundle, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct RekorBundle {
        signed_entry_timestamp: String,
        payload: RekorPayload,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RekorPayload {
        body: String,
        integrated_time: i64,
        log_index: i64,
        #[serde(rename = "logID")]
        log_id: String,
    }

    let b64 = base64::engine::general_purpose::STANDARD;
    let sig = annotations.get("dev.cosignproject.cosign/signature").ok_or("cosign layer has no signature")?;
    let cert_pem = annotations
        .get(COSIGN_CERTIFICATE)
        .ok_or("cosign layer has no certificate (a key-signed layer, not keyless)")?;
    let rekor = annotations
        .get("dev.sigstore.cosign/bundle")
        .ok_or("cosign layer has no transparency log entry (dev.sigstore.cosign/bundle)")?;
    let cert = Certificate::from_pem(cert_pem).map_err(|e| format!("invalid signing certificate PEM: {e}"))?;
    let cert_der = cert.to_der().map_err(|e| format!("invalid signing certificate: {e}"))?;
    let rekor: RekorBundle = serde_json::from_str(rekor).map_err(|e| format!("invalid cosign Rekor bundle: {e}"))?;
    let body: Value =
        serde_json::from_slice(&b64.decode(&rekor.payload.body).map_err(|e| format!("invalid Rekor entry body: {e}"))?)
            .map_err(|e| format!("invalid Rekor entry body: {e}"))?;
    let log_id = (0..rekor.payload.log_id.len())
        .step_by(2)
        .map(|i| rekor.payload.log_id.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
        .collect::<Option<Vec<u8>>>()
        .ok_or("invalid Rekor log ID")?;

    let bundle = serde_json::json!({
        "mediaType": "application/vnd.dev.sigstore.bundle+json;version=0.1",
        "verificationMaterial": {
            "x509CertificateChain": { "certificates": [{ "rawBytes": b64.encode(&cert_der) }] },
            "tlogEntries": [{
                "logIndex": rekor.payload.log_index.to_string(),
                "logId": { "keyId": b64.encode(&log_id) },
                "kindVersion": { "kind": body["kind"], "version": body["apiVersion"] },
                "integratedTime": rekor.payload.integrated_time.to_string(),
                "inclusionPromise": { "signedEntryTimestamp": rekor.signed_entry_timestamp },
                "canonicalizedBody": rekor.payload.body,
            }],
        },
        "messageSignature": {
            "messageDigest": { "algorithm": "SHA2_256", "digest": b64.encode(Sha256::digest(payload)) },
            "signature": sig.trim(),
        },
    });
    Bundle::from_json(&bundle.to_string()).map_err(|e| format!("cosign layer as a bundle: {e}"))
}

/// The bundle, verified against the trusted root, then its certificate
/// against what's expected ([`signed_by`]).
fn verify_bundle(
    artifact: Artifact<'_>,
    bundle: &Bundle,
    expected: &ExpectedSigner,
    root: &TrustedRoot,
) -> Result<VerifiedSignature, String> {
    let policy = VerificationPolicy::any_identity().require_issuer(expected.issuer.clone());
    let result = Verifier::new(&root.0)
        .and_then(|v| v.verify(artifact, bundle, &policy))
        .map_err(|e| format!("signature not verified: {e}"))?;
    signed_by(result.certificate().ok_or("verified signature carries no certificate")?, expected)
}

/// What a verified certificate says of its signer: its issuer, its
/// identity, and the repository and ref it was built from; refused unless
/// that's `expected`'s ([`VerifiedSignature::signed_by`]).
fn signed_by(cert: &CertificateInfo, expected: &ExpectedSigner) -> Result<VerifiedSignature, String> {
    let signed = VerifiedSignature {
        issuer: cert.issuer.clone().ok_or("verified signature names no issuer")?,
        identity: cert
            .identity
            .as_ref()
            .map(|i| i.as_str().to_owned())
            .ok_or("verified signature names no identity")?,
        source_repository: cert.ci_claims.source_repository_uri.clone(),
        source_ref: cert.ci_claims.source_repository_ref.clone(),
        digest: String::new(),
        version: None,
    };
    signed.signed_by(expected)?;
    Ok(signed)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ring::{
        rand::SystemRandom,
        signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair},
    };
    use serde_json::json;
    use x509_cert::{
        Certificate, TbsCertificate, Version,
        der::{
            Any, Encode, EncodePem,
            asn1::{BitString, Ia5String, OctetString, Utf8StringRef},
            pem::LineEnding,
        },
        ext::Extension,
        name::Name,
        spki::{AlgorithmIdentifierOwned, SubjectPublicKeyInfoOwned},
        time::Validity,
    };
    use x509_cert::{
        der::asn1::ObjectIdentifier,
        ext::pkix::{SubjectAltName, name::GeneralName},
    };

    use super::{super::tests::real_case, *};

    #[tokio::test]
    async fn a_trusted_root_that_never_comes_is_the_one_built_in() {
        let never = std::future::pending::<Result<_, String>>();
        let (_, keep) = TrustedRoot::fetched(never, Duration::from_millis(10)).await;
        assert_eq!(keep, ROOT_RETRY, "and it's asked for again sooner");
    }

    const OID_FULCIO_ISSUER_V1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.4.1.57264.1.1");
    const OID_SAN: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.17");

    /// Mints a real ECDSA P-256 X.509 certificate with Fulcio OIDC issuer + SAN URI,
    /// and any of Fulcio's later claims (`oid`, value), each a DER UTF8String.
    fn test_cert_and_key(issuer: &str, san_uri: &str, claims: &[(&str, &str)]) -> (EcdsaKeyPair, String, Vec<u8>) {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        let p256_oid = ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7");
        let spki = SubjectPublicKeyInfoOwned {
            algorithm: AlgorithmIdentifierOwned {
                oid: ObjectIdentifier::new_unwrap("1.2.840.10045.2.1"),
                parameters: Some(Any::encode_from(&p256_oid).unwrap()),
            },
            subject_public_key: BitString::from_bytes(kp.public_key().as_ref()).unwrap(),
        };
        let san = SubjectAltName(vec![GeneralName::UniformResourceIdentifier(Ia5String::new(san_uri).unwrap())]);
        let mut exts = vec![
            Extension {
                extn_id: OID_FULCIO_ISSUER_V1,
                critical: false,
                extn_value: OctetString::new(issuer.as_bytes()).unwrap(),
            },
            Extension {
                extn_id: OID_SAN,
                critical: false,
                extn_value: OctetString::new(san.to_der().unwrap()).unwrap(),
            },
        ];
        for (oid, value) in claims {
            exts.push(Extension {
                extn_id: ObjectIdentifier::new_unwrap(oid),
                critical: false,
                extn_value: OctetString::new(Utf8StringRef::new(value).unwrap().to_der().unwrap()).unwrap(),
            });
        }
        let sig_alg = AlgorithmIdentifierOwned {
            oid: ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.2"), // ecdsa-with-SHA256
            parameters: None,
        };
        let tbs = TbsCertificate {
            version: Version::V3,
            serial_number: x509_cert::serial_number::SerialNumber::from(1u32),
            signature: sig_alg.clone(),
            issuer: Name::default(),
            validity: Validity::from_now(Duration::from_secs(600)).unwrap(),
            subject: Name::default(),
            subject_public_key_info: spki,
            issuer_unique_id: None,
            subject_unique_id: None,
            extensions: Some(exts),
        };
        let tbs_der = tbs.to_der().unwrap();
        let sig = kp.sign(&rng, &tbs_der).unwrap();
        let cert = Certificate {
            tbs_certificate: tbs,
            signature_algorithm: sig_alg,
            signature: BitString::from_bytes(sig.as_ref()).unwrap(),
        };
        let pem = cert.to_pem(LineEnding::LF).unwrap();
        let der = cert.to_der().unwrap();
        (kp, pem, der)
    }

    #[test]
    fn a_signature_binds_the_version_cosign_annotates_it_with() {
        // A classic layer's SimpleSigning payload: among its optional claims.
        let payload =
            |v: Option<&str>| json!({ "critical": {}, "optional": v.map(|v| json!({ VERSION_ANNOTATION: v })) });
        assert_eq!(payload_version(&payload(Some("main-0123abc"))).as_deref(), Some("main-0123abc"));
        assert_eq!(payload_version(&payload(None)), None);
        let real: Value = serde_json::from_slice(&real_case().0).unwrap();
        assert_eq!(payload_version(&real), None, "a real signature's own annotations aren't a version");

        // A bundle's DSSE statement: on the subject that's this artifact.
        let (ours, theirs) = ("ab".repeat(32), "cd".repeat(32));
        let bundle = |subjects: Value| {
            let statement = json!({ "_type": "https://in-toto.io/Statement/v1", "subject": subjects,
                "predicateType": "https://sigstore.dev/cosign/sign/v1", "predicate": {} });
            let b64 = base64::engine::general_purpose::STANDARD.encode(statement.to_string());
            json!({ "dsseEnvelope": { "payloadType": "application/vnd.in-toto+json", "payload": b64 } })
        };
        let at = |hex: &str, v: &str| json!({ "digest": { "sha256": hex }, "annotations": { VERSION_ANNOTATION: v } });
        let both = bundle(json!([at(&theirs, "9.9.9"), at(&ours, "1.2.0")]));
        assert_eq!(statement_version(&both, &ours).as_deref(), Some("1.2.0"));
        assert_eq!(statement_version(&both, &ours.to_uppercase()).as_deref(), Some("1.2.0"));
        let only_theirs = bundle(json!([at(&theirs, "9.9.9")]));
        assert_eq!(statement_version(&only_theirs, &ours), None, "another subject's version isn't this one's");
        let unannotated = bundle(json!([{ "digest": { "sha256": ours } }]));
        assert_eq!(statement_version(&unannotated, &ours), None);
        let message = json!({ "messageSignature": { "signature": "c2ln" } });
        assert_eq!(statement_version(&message, &ours), None, "a message signature binds nothing");
    }

    #[test]
    fn a_self_signed_certificate_with_fulcios_fields_is_refused() {
        // What the old check accepted: the right issuer and identity
        // extensions, a valid signature under the certificate's own key, but
        // a certificate nobody trusted issued.
        let (payload, mut annotations, digest, signer) = real_case();
        let (sk, cert_pem, _) = test_cert_and_key(&signer.issuer, &signer.identity, &[]);
        let sig = sk.sign(&SystemRandom::new(), &payload).unwrap();
        annotations
            .insert("dev.cosignproject.cosign/signature".into(), base64::engine::general_purpose::STANDARD.encode(sig));
        annotations.insert("dev.sigstore.cosign/certificate".into(), cert_pem);
        let root = TrustedRoot::production_embedded();
        assert!(verify_cosign_layer(&payload, &annotations, &digest, &signer, &root).is_err());
        annotations.remove("dev.sigstore.cosign/bundle");
        assert!(verify_cosign_layer(&payload, &annotations, &digest, &signer, &root).is_err());
    }

    #[test]
    fn a_forged_dsse_bundle_is_refused() {
        let issuer = "https://token.actions.githubusercontent.com";
        let identity = "https://github.com/palantarr/palantarr/.github/workflows/ci.yml@refs/tags/v0.1.0";
        let (sk, _, cert_der) = test_cert_and_key(issuer, identity, &[]);
        let hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let payload_type = "application/vnd.in-toto+json";
        let stmt = serde_json::to_vec(&json!({
            "_type": "https://in-toto.io/Statement/v1",
            "subject": [{ "name": "ghcr.io/palantarr/demo", "digest": { "sha256": hex } }],
            "predicateType": "https://sigstore.dev/cosign/sign/v1",
            "predicate": {}
        }))
        .unwrap();
        let mut pae = format!("DSSEv1 {} {} {} ", payload_type.len(), payload_type, stmt.len()).into_bytes();
        pae.extend_from_slice(&stmt);
        let sig = sk.sign(&SystemRandom::new(), &pae).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD;
        let bundle = json!({
            "mediaType": "application/vnd.dev.sigstore.bundle.v0.3+json",
            "verificationMaterial": { "certificate": { "rawBytes": b64.encode(&cert_der) }, "tlogEntries": [] },
            "dsseEnvelope": {
                "payloadType": payload_type,
                "payload": b64.encode(&stmt),
                "signatures": [{ "sig": b64.encode(sig.as_ref()) }]
            }
        });
        let expected =
            ExpectedSigner::new(issuer, "https://github.com/palantarr/palantarr/.github/workflows/ci.yml@refs/tags/*");
        let got = verify_sigstore_bundle(
            bundle.to_string().as_bytes(),
            &format!("sha256:{hex}"),
            &expected,
            &TrustedRoot::production_embedded(),
        );
        assert!(got.is_err(), "{got:?}");
    }

    #[test]
    fn a_signer_whose_workflow_another_repository_ran_is_refused() {
        // A reusable workflow signs for whichever repository calls it, and
        // the certificate's identity names the workflow either way: only
        // its source claims say whose build it was.
        let issuer = "https://issuer.example";
        let identity = "https://ci.example/org/repo/.github/workflows/images.yml@refs/heads/main";
        let ours = "https://ci.example/org/repo";
        let cert = |repository: Option<&str>, git_ref: Option<&str>| {
            let claims: Vec<(&str, &str)> =
                [("1.3.6.1.4.1.57264.1.12", repository), ("1.3.6.1.4.1.57264.1.14", git_ref)]
                    .into_iter()
                    .filter_map(|(oid, v)| v.map(|v| (oid, v)))
                    .collect();
            let (_, _, der) = test_cert_and_key(issuer, identity, &claims);
            sigstore_verify::crypto::parse_certificate_info(&sigstore_verify::types::DerCertificate::new(der)).unwrap()
        };
        let pinned = ExpectedSigner {
            source_repository: Some(ours.into()),
            source_ref: Some("refs/{heads/main,tags/v*}".into()),
            ..ExpectedSigner::new(issuer, identity)
        };
        let signed = signed_by(&cert(Some(ours), Some("refs/heads/main")), &pinned).unwrap();
        assert_eq!(signed.source_repository.as_deref(), Some(ours));
        assert_eq!(signed.source_ref.as_deref(), Some("refs/heads/main"));
        for (repository, git_ref, why) in [
            (Some("https://ci.example/elsewhere/repo"), Some("refs/heads/main"), "another repository's build"),
            (Some("https://ci.example/org/repo-fork"), Some("refs/heads/main"), "a name that starts the same"),
            (Some(ours), Some("refs/heads/feature"), "a branch's build"),
            (Some(ours), Some("refs/pull/7/merge"), "a pull request's build"),
            (None, Some("refs/heads/main"), "no repository named"),
            (Some(ours), None, "no ref named"),
        ] {
            let got = signed_by(&cert(repository, git_ref), &pinned);
            assert!(got.is_err(), "{why}: {got:?}");
        }
        // A signer that pins no source is held to its issuer and identity.
        assert!(signed_by(&cert(None, None), &ExpectedSigner::new(issuer, identity)).is_ok());
        assert!(signed_by(&cert(None, None), &ExpectedSigner::new("https://other.example", identity)).is_err());
    }
}
