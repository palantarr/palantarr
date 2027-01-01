//! A signature fetched from the registry an artifact is in: among its OCI
//! 1.1 referrers, or in its classic cosign `.sig` tag manifest.

use std::time::Duration;

use palantarr_sdk::ExpectedSigner;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{
    VerifiedSignature,
    bundle::{COSIGN_CERTIFICATE, TrustedRoot, trusted_root, verify_cosign_layer, verify_sigstore_bundle},
};
use crate::oci;

/// How long one request to a registry may take.
const TIMEOUT: Duration = Duration::from_secs(20);

/// What a manifest is asked for as: any image or index format.
const MANIFEST_ACCEPT: &str = "application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json, application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json";

/// A repository on a registry, to fetch from.
struct Repo<'a> {
    http: &'a reqwest::Client,
    base: &'a str,
    repo: &'a str,
}

impl Repo<'_> {
    fn url(&self, kind: &str, name: &str) -> String {
        format!("{}/v2/{}/{kind}/{name}", self.base, self.repo)
    }
}

/// What a signature must be: over this digest, by this signer, chaining to
/// this root.
struct Wanted<'a> {
    digest: &'a str,
    signer: &'a ExpectedSigner,
    root: &'a TrustedRoot,
}

impl Wanted<'_> {
    /// A cosign layer's signature, if it's the one wanted.
    fn cosign_layer(
        &self,
        payload: &[u8],
        annotations: &std::collections::BTreeMap<String, String>,
    ) -> Result<VerifiedSignature, String> {
        verify_cosign_layer(payload, annotations, self.digest, self.signer, self.root)
    }
}

/// Verifies a remote OCI artifact's keyless cosign signature over HTTPS, by
/// `expected`: with the version it binds, for the caller to hold it to.
pub async fn verify_oci_signature(
    http: &reqwest::Client,
    reference: &str,
    expected: &ExpectedSigner,
) -> Result<VerifiedSignature, String> {
    verify_oci_signature_with_scheme(http, "https", &trusted_root().await, reference, expected).await
}

/// Same as [`verify_oci_signature`], allowing `"http"` for local mock registry tests.
pub async fn verify_oci_signature_with_scheme(
    http: &reqwest::Client,
    scheme: &str,
    root: &TrustedRoot,
    reference: &str,
    expected: &ExpectedSigner,
) -> Result<VerifiedSignature, String> {
    let (registry, repo, tag_or_digest) = crate::oci::split_ref(reference)?;
    let base = format!("{scheme}://{registry}");
    let at = Repo { http, base: &base, repo };
    let (target_digest, token) = manifest_digest(&at, reference, tag_or_digest).await?;
    let Some(hex_digest) = target_digest.strip_prefix("sha256:") else {
        return Err(format!("unsupported OCI digest format '{target_digest}'"));
    };
    let wanted = Wanted { digest: &target_digest, signer: expected, root };

    // 1. Try OCI 1.1 referrers first (cosign v3 / Sigstore v0.3 bundles),
    // 2. then the classic cosign `.sig` tag manifest (`sha256-<hex>.sig`).
    let mut errors = Vec::new();
    if let Some(v) = from_referrers(&at, &wanted, token.as_deref(), &mut errors).await {
        return Ok(v);
    }
    if let Some(v) = from_sig_tag(&at, &wanted, hex_digest, token.as_deref(), &mut errors).await? {
        return Ok(v);
    }
    Err(format!(
        "cosign signature verification failed for {reference} ({target_digest}): {}",
        if errors.is_empty() { "no matching signature found".to_owned() } else { errors.join("; ") }
    ))
}

/// The digest `tag_or_digest` names, with the registry's token: a digest
/// as it is, a tag by what the registry says it is (or its manifest's hash).
async fn manifest_digest(
    at: &Repo<'_>,
    reference: &str,
    tag_or_digest: &str,
) -> Result<(String, Option<String>), String> {
    let (resp, token) =
        oci::get(at.http, &at.url("manifests", tag_or_digest), Some(MANIFEST_ACCEPT), None, TIMEOUT).await?;
    if !resp.status().is_success() {
        return Err(format!("OCI manifest {reference} returned {}", resp.status()));
    }
    let header_digest = resp.headers().get("docker-content-digest").and_then(|v| v.to_str().ok()).map(str::to_owned);
    let body_bytes =
        crate::body::read(resp, crate::body::OCI_DOCUMENT_MAX).await.map_err(|e| format!("read OCI manifest: {e}"))?;
    let digest = if tag_or_digest.starts_with("sha256:") {
        tag_or_digest.to_owned()
    } else {
        header_digest.unwrap_or_else(|| format!("sha256:{:x}", Sha256::digest(&body_bytes)))
    };
    Ok((digest, token))
}

/// A signature among the artifact's OCI 1.1 referrers, noting in `errors`
/// why each bundle that isn't one isn't.
async fn from_referrers(
    at: &Repo<'_>,
    wanted: &Wanted<'_>,
    token: Option<&str>,
    errors: &mut Vec<String>,
) -> Option<VerifiedSignature> {
    let url = at.url("referrers", wanted.digest);
    let asked = oci::get(at.http, &url, Some("application/vnd.oci.image.index.v1+json"), token, TIMEOUT).await;
    let (r, tok) = asked.map_err(|e| errors.push(format!("its referrers: {e}"))).ok()?;
    if !r.status().is_success() {
        return None;
    }
    let read = crate::body::json::<oci::Index>(r, crate::body::OCI_DOCUMENT_MAX).await;
    let index = read.map_err(|e| errors.push(format!("its referrers: {e}"))).ok()?;
    for desc in index.manifests {
        let is_bundle =
            desc.artifact_type.as_deref().is_some_and(|t| t.contains("sigstore.bundle") || t.contains("cosign"));
        if !is_bundle {
            continue;
        }
        match verify_referrer_manifest(at, &desc.digest, wanted, tok.as_deref()).await {
            Ok(v) => return Some(v),
            Err(e) => errors.push(e),
        }
    }
    None
}

/// A signature in the classic cosign `.sig` tag manifest, noting in
/// `errors` why each keyless layer isn't one.
async fn from_sig_tag(
    at: &Repo<'_>,
    wanted: &Wanted<'_>,
    hex_digest: &str,
    token: Option<&str>,
    errors: &mut Vec<String>,
) -> Result<Option<VerifiedSignature>, String> {
    let sig_tag = format!("sha256-{hex_digest}.sig");
    let (r, tok) = match oci::get(at.http, &at.url("manifests", &sig_tag), Some(MANIFEST_ACCEPT), token, TIMEOUT).await
    {
        Ok((r, tok)) if r.status().is_success() => (r, tok),
        Ok((r, _)) => {
            errors.push(format!("no cosign signature manifest ({sig_tag}: HTTP {})", r.status()));
            return Ok(None);
        }
        Err(e) => {
            errors.push(e);
            return Ok(None);
        }
    };
    let sig_manifest: oci::Manifest = crate::body::json(r, crate::body::OCI_DOCUMENT_MAX)
        .await
        .map_err(|e| format!("invalid cosign .sig manifest: {e}"))?;
    for layer in sig_manifest.layers {
        // Key-signed layers (no certificate) aren't keyless signatures.
        if !layer.annotations.contains_key(COSIGN_CERTIFICATE) {
            continue;
        }
        let (blob_resp, _) = oci::get(at.http, &at.url("blobs", &layer.digest), None, tok.as_deref(), TIMEOUT).await?;
        if !blob_resp.status().is_success() {
            errors.push(format!("cosign payload blob returned {}", blob_resp.status()));
            continue;
        }
        let payload = crate::body::read(blob_resp, crate::body::OCI_DOCUMENT_MAX)
            .await
            .map_err(|e| format!("read cosign payload: {e}"))?;
        match wanted.cosign_layer(&payload, &layer.annotations) {
            Ok(v) => return Ok(Some(v)),
            Err(e) => errors.push(e),
        }
    }
    Ok(None)
}

async fn verify_referrer_manifest(
    at: &Repo<'_>,
    manifest_digest: &str,
    wanted: &Wanted<'_>,
    token: Option<&str>,
) -> Result<VerifiedSignature, String> {
    let url = at.url("manifests", manifest_digest);
    let (resp, tok) =
        oci::get(at.http, &url, Some("application/vnd.oci.image.manifest.v1+json"), token, TIMEOUT).await?;
    if !resp.status().is_success() {
        return Err(format!("referrer manifest {manifest_digest} returned {}", resp.status()));
    }
    let manifest: oci::Manifest = crate::body::json(resp, crate::body::OCI_DOCUMENT_MAX)
        .await
        .map_err(|e| format!("invalid referrer manifest: {e}"))?;
    for layer in manifest.layers {
        let (blob_resp, _) = oci::get(at.http, &at.url("blobs", &layer.digest), None, tok.as_deref(), TIMEOUT).await?;
        if !blob_resp.status().is_success() {
            continue;
        }
        let bytes = crate::body::read(blob_resp, crate::body::OCI_DOCUMENT_MAX)
            .await
            .map_err(|e| format!("read bundle blob: {e}"))?;
        if layer.annotations.contains_key(COSIGN_CERTIFICATE) {
            return wanted.cosign_layer(&bytes, &layer.annotations);
        }
        if serde_json::from_slice::<Value>(&bytes).is_ok() {
            return verify_sigstore_bundle(&bytes, wanted.digest, wanted.signer, wanted.root);
        }
    }
    Err(format!("referrer {manifest_digest} contained no verifiable cosign signature"))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use palantarr_sdk::testing::Answer;
    use serde_json::json;

    use super::{super::tests::real_case, *};

    #[tokio::test]
    async fn verifies_a_real_signature_from_a_registry() {
        let (payload, annotations, digest, signer) = real_case();
        let hex = digest.strip_prefix("sha256:").unwrap().to_owned();
        let payload_digest = format!("sha256:{:x}", Sha256::digest(&payload));
        let at = registry(vec![
            ("/v2/sigstore/cosign/manifests/v3.0.2".into(), tagged(&digest)),
            (
                format!("/v2/sigstore/cosign/manifests/sha256-{hex}.sig"),
                json_answer(
                    json!({ "schemaVersion": 2, "layers": [{ "digest": payload_digest, "annotations": annotations }] }),
                ),
            ),
            (format!("/v2/sigstore/cosign/blobs/{payload_digest}"), Answer::text("application/octet-stream", payload)),
        ])
        .await;
        let reference = "sigstore/cosign:v3.0.2";
        let verified = verify(&at, reference, &signer).await.unwrap();
        assert_eq!(verified.issuer, signer.issuer);
        assert_eq!(verified.identity, signer.identity);
        assert_eq!(verified.digest, digest);
        assert_eq!(verified.version, None, "it binds no version");

        let other_issuer = ExpectedSigner { issuer: "https://evil.example".into(), ..signer.clone() };
        assert!(verify(&at, reference, &other_issuer).await.is_err());
        let other_identity = ExpectedSigner { identity: "someone@example.com".into(), ..signer };
        assert!(verify(&at, reference, &other_identity).await.is_err());
    }

    #[tokio::test]
    async fn a_signatures_documents_are_read_under_a_cap() {
        // A registry that answers a signature's referrer with more than any
        // signature is: refused by its size, not read whole.
        let (_, _, digest, signer) = real_case();
        let big = "x".repeat(crate::body::OCI_DOCUMENT_MAX + 1);
        let (manifest, blob) = (digest_of('1'), digest_of('2'));
        let index = json!({ "manifests": [{ "digest": manifest, "artifactType": "application/vnd.dev.sigstore.bundle.v0.3+json" }] });
        let at = registry(vec![
            ("/v2/sigstore/cosign/manifests/v3.0.2".into(), tagged(&digest)),
            (format!("/v2/sigstore/cosign/referrers/{digest}"), json_answer(index)),
            (
                format!("/v2/sigstore/cosign/manifests/{manifest}"),
                json_answer(json!({ "layers": [{ "digest": blob }] })),
            ),
            (format!("/v2/sigstore/cosign/blobs/{blob}"), Answer::text("text/plain", big)),
        ])
        .await;
        let err = verify(&at, "sigstore/cosign:v3.0.2", &signer).await.err().unwrap_or_default();
        assert!(err.contains("over 4 MiB"), "{err}");
    }

    /// A registry answering each path as given, anything else `404`; its
    /// address, as a reference names it.
    async fn registry(paths: Vec<(String, Answer)>) -> String {
        use palantarr_sdk::testing::Upstream;
        let paths: BTreeMap<String, Answer> = paths.into_iter().collect();
        let up =
            Upstream::start(move |asked| paths.get(&asked.path).cloned().unwrap_or_else(|| Answer::status(404))).await;
        up.url().trim_start_matches("http://").to_owned()
    }

    fn tagged(digest: &str) -> palantarr_sdk::testing::Answer {
        palantarr_sdk::testing::Answer::text("application/json", "{}").with_header("docker-content-digest", digest)
    }

    fn json_answer(v: Value) -> palantarr_sdk::testing::Answer {
        palantarr_sdk::testing::Answer::json(v)
    }

    async fn verify(at: &str, reference: &str, signer: &ExpectedSigner) -> Result<VerifiedSignature, String> {
        let root = TrustedRoot::production_embedded();
        let reference = format!("{at}/{reference}");
        verify_oci_signature_with_scheme(&reqwest::Client::new(), "http", &root, &reference, signer).await
    }

    fn digest_of(n: char) -> String {
        format!("sha256:{}", n.to_string().repeat(64))
    }

    #[tokio::test]
    async fn a_signature_is_found_among_the_referrers_past_those_that_arent() {
        let (payload, annotations, digest, signer) = real_case();
        let (sbom, missing, good) = (digest_of('a'), digest_of('b'), digest_of('c'));
        let (no_blob, blob) = (digest_of('d'), format!("sha256:{:x}", Sha256::digest(&payload)));
        let at = registry(vec![
            ("/v2/s/c/manifests/v1".into(), tagged(&digest)),
            (
                format!("/v2/s/c/referrers/{digest}"),
                json_answer(json!({ "manifests": [
                    { "digest": sbom, "artifactType": "application/spdx+json" },
                    { "digest": missing, "artifactType": "application/vnd.dev.sigstore.bundle.v0.3+json" },
                    { "digest": good, "artifactType": "application/vnd.dev.cosign.simplesigning.v1+json" },
                ] })),
            ),
            (
                format!("/v2/s/c/manifests/{good}"),
                json_answer(json!({ "layers": [
                    { "digest": no_blob },
                    { "digest": blob, "annotations": annotations },
                ] })),
            ),
            (
                format!("/v2/s/c/blobs/{blob}"),
                palantarr_sdk::testing::Answer::text("application/octet-stream", payload),
            ),
        ])
        .await;
        let v = verify(&at, "s/c:v1", &signer).await.unwrap();
        assert_eq!((v.digest, v.issuer), (digest, signer.issuer));
    }

    #[tokio::test]
    async fn a_referrer_without_a_signature_says_so_and_the_sig_tag_is_tried() {
        let (_, _, digest, signer) = real_case();
        let (bundle, plain) = (digest_of('a'), digest_of('b'));
        let (json_blob, text_blob) = (digest_of('c'), digest_of('d'));
        let at = registry(vec![
            ("/v2/s/c/manifests/v1".into(), tagged(&digest)),
            (
                format!("/v2/s/c/referrers/{digest}"),
                json_answer(json!({ "manifests": [
                    { "digest": bundle, "artifactType": "application/vnd.dev.sigstore.bundle.v0.3+json" },
                    { "digest": plain, "artifactType": "application/vnd.dev.sigstore.bundle.v0.3+json" },
                ] })),
            ),
            (format!("/v2/s/c/manifests/{bundle}"), json_answer(json!({ "layers": [{ "digest": json_blob }] }))),
            (format!("/v2/s/c/manifests/{plain}"), json_answer(json!({ "layers": [{ "digest": text_blob }] }))),
            (format!("/v2/s/c/blobs/{json_blob}"), json_answer(json!({ "not": "a bundle" }))),
            (format!("/v2/s/c/blobs/{text_blob}"), palantarr_sdk::testing::Answer::text("text/plain", "plain text")),
        ])
        .await;
        let err = verify(&at, "s/c:v1", &signer).await.unwrap_err();
        assert!(err.contains(&format!("referrer {plain} contained no verifiable cosign signature")), "{err}");
        let hex = digest.trim_start_matches("sha256:");
        assert!(err.contains(&format!("no cosign signature manifest (sha256-{hex}.sig: HTTP 404")), "{err}");
    }

    #[tokio::test]
    async fn a_sig_tag_without_a_keyless_signature_says_why() {
        let (_, annotations, digest, signer) = real_case();
        let hex = digest.trim_start_matches("sha256:").to_owned();
        let mut key_signed = annotations.clone();
        key_signed.remove(COSIGN_CERTIFICATE);
        let (gone, other) = (digest_of('a'), digest_of('b'));
        let at = registry(vec![
            ("/v2/s/c/manifests/v1".into(), tagged(&digest)),
            (
                format!("/v2/s/c/manifests/sha256-{hex}.sig"),
                json_answer(json!({ "layers": [
                    { "digest": digest_of('f'), "annotations": key_signed },
                    { "digest": gone, "annotations": annotations },
                    { "digest": other, "annotations": annotations },
                ] })),
            ),
            (format!("/v2/s/c/blobs/{other}"), palantarr_sdk::testing::Answer::text("text/plain", "another payload")),
        ])
        .await;
        let err = verify(&at, "s/c:v1", &signer).await.unwrap_err();
        assert_eq!(
            err.matches("cosign payload blob returned 404").count(),
            1,
            "the key-signed layer isn't tried: {err}"
        );

        let bad = registry(vec![
            ("/v2/s/c/manifests/v1".into(), tagged(&digest)),
            (format!("/v2/s/c/manifests/sha256-{hex}.sig"), palantarr_sdk::testing::Answer::text("text/plain", "{")),
        ])
        .await;
        let err = verify(&bad, "s/c:v1", &signer).await.unwrap_err();
        assert!(err.starts_with("invalid cosign .sig manifest"), "{err}");
    }

    #[tokio::test]
    async fn the_artifact_is_the_digest_its_reference_or_registry_names() {
        let (_, _, digest, signer) = real_case();
        let at = registry(vec![
            (format!("/v2/s/c/manifests/{digest}"), palantarr_sdk::testing::Answer::text("application/json", "{}")),
            (
                "/v2/s/c/manifests/untagged".into(),
                palantarr_sdk::testing::Answer::text("application/json", "{\"a\":1}"),
            ),
            ("/v2/s/c/manifests/odd".into(), tagged("md5:abc")),
        ])
        .await;

        let err = verify(&at, &format!("s/c@{digest}"), &signer).await.unwrap_err();
        assert!(err.contains(&format!("({digest})")), "a digest as it is: {err}");
        let err = verify(&at, "s/c:untagged", &signer).await.unwrap_err();
        let hashed = format!("sha256:{:x}", Sha256::digest(b"{\"a\":1}"));
        assert!(err.contains(&format!("({hashed})")), "no digest said: the manifest's hash: {err}");
        let err = verify(&at, "s/c:odd", &signer).await.unwrap_err();
        assert_eq!(err, "unsupported OCI digest format 'md5:abc'");
        let err = verify(&at, "s/c:missing", &signer).await.unwrap_err();
        assert!(err.starts_with("OCI manifest") && err.ends_with("returned 404 Not Found"), "{err}");
    }
}
