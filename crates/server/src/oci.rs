//! The core's one OCI Distribution v2 client: reference parsing, GETs that
//! answer a registry's bearer challenge, and the documents both the
//! signature check and the Wasm host read.

use std::{collections::BTreeMap, time::Duration};

use palantarr_sdk::outbound::Reach;
use serde::Deserialize;

/// The manifest types a tag may name.
pub const MANIFEST_ACCEPT: &str =
    "application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json";

/// Parses an OCI reference (`[oci://]<registry>/<repo>[:<tag>][@sha256:<hex>]`)
/// into its registry, repository and tag or digest.
pub fn split_ref(reference: &str) -> Result<(&str, &str, &str), String> {
    let clean = reference.trim().strip_prefix("oci://").unwrap_or(reference.trim());
    let (registry, rest) =
        clean.split_once('/').ok_or_else(|| format!("invalid OCI reference '{reference}': missing registry/repo"))?;
    if let Some((before_digest, digest)) = rest.split_once('@') {
        let repo = before_digest.split_once(':').map_or(before_digest, |(r, _)| r);
        return Ok((registry, repo, digest));
    }
    let (repo, tag) = match rest.rsplit_once(':') {
        Some((r, t)) if !t.contains('/') => (r, t),
        _ => (rest, "latest"),
    };
    Ok((registry, repo, tag))
}

/// The tag a reference names, if it names one (`repo:1.2.0`, or
/// `repo:1.2.0@sha256:…`): never a registry's port, a digest or the
/// `latest` a bare name implies.
pub fn tag(reference: &str) -> Option<&str> {
    let name = reference.trim().split('@').next().unwrap_or_default();
    let last = name.rsplit('/').next().unwrap_or(name);
    last.split_once(':').map(|(_, tag)| tag).filter(|tag| !tag.is_empty())
}

#[derive(Deserialize)]
pub struct Index {
    #[serde(default)]
    pub manifests: Vec<Descriptor>,
}

#[derive(Deserialize)]
pub struct Descriptor {
    pub digest: String,
    #[serde(rename = "artifactType")]
    pub artifact_type: Option<String>,
}

#[derive(Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub layers: Vec<Layer>,
}

#[derive(Deserialize)]
pub struct Layer {
    #[serde(rename = "mediaType", default)]
    pub media_type: String,
    pub digest: String,
    #[serde(default)]
    pub annotations: BTreeMap<String, String>,
}

/// GETs `url` with `token`; on a 401 bearer challenge, fetches a token and
/// retries once. Returns the answer and the token to carry on with.
pub async fn get(
    http: &reqwest::Client,
    url: &str,
    accept: Option<&str>,
    token: Option<&str>,
    timeout: Duration,
) -> Result<(reqwest::Response, Option<String>), String> {
    let build = |tok: Option<&str>| {
        let mut r = http.get(url).timeout(timeout);
        if let Some(a) = accept {
            r = r.header(reqwest::header::ACCEPT, a);
        }
        if let Some(t) = tok {
            r = r.bearer_auth(t);
        }
        r
    };
    let resp = build(token).send().await.map_err(|e| format!("OCI GET {url}: {e}"))?;
    if resp.status() == reqwest::StatusCode::UNAUTHORIZED
        && let Some(www) = resp.headers().get(reqwest::header::WWW_AUTHENTICATE).and_then(|v| v.to_str().ok())
    {
        let fresh = fetch_token(www, url, http).await?;
        let retry = build(fresh.as_deref()).send().await.map_err(|e| format!("OCI GET {url}: {e}"))?;
        return Ok((retry, fresh));
    }
    Ok((resp, token.map(str::to_owned)))
}

/// A token from the realm a bearer challenge to `challenged` names. A realm
/// on the registry's own origin is asked as the registry is; one elsewhere
/// only over the registry's scheme and on the public internet, so a
/// registry can't send the server to this machine, a private network or
/// cloud metadata.
async fn fetch_token(www_auth: &str, challenged: &str, http: &reqwest::Client) -> Result<Option<String>, String> {
    #[derive(Deserialize)]
    struct TokenBody {
        token: Option<String>,
        access_token: Option<String>,
    }

    let Some(params) = www_auth.strip_prefix("Bearer ").or_else(|| www_auth.strip_prefix("bearer ")) else {
        return Ok(None);
    };
    let (mut realm, mut service, mut scope) = (None, None, None);
    for part in params.split(',') {
        let Some((k, v)) = part.trim().split_once('=') else { continue };
        let v = v.trim_matches('"');
        match k {
            "realm" => realm = Some(v),
            "service" => service = Some(v),
            "scope" => scope = Some(v),
            _ => {}
        }
    }
    let Some(realm) = realm else { return Ok(None) };
    let mut url = reqwest::Url::parse(realm).map_err(|e| format!("OCI auth realm: {e}"))?;
    let http = realm_client(&url, challenged, http)?;
    {
        let mut q = url.query_pairs_mut();
        if let Some(s) = service {
            q.append_pair("service", s);
        }
        if let Some(sc) = scope {
            q.append_pair("scope", sc);
        }
    }
    let resp = http.get(url).timeout(Duration::from_secs(15)).send().await.map_err(|e| format!("OCI auth: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("OCI auth returned {}", resp.status()));
    }
    let body: TokenBody =
        crate::body::json(resp, crate::body::OCI_DOCUMENT_MAX).await.map_err(|e| format!("OCI auth body: {e}"))?;
    Ok(body.token.or(body.access_token))
}

/// The client an install fetches its artifact with: an index's (`listed`)
/// from the public internet only; any other, as `own` reaches.
pub fn client_for(listed: bool, own: &reqwest::Client) -> &reqwest::Client {
    if listed { public() } else { own }
}

/// A client to the public internet only: a name where it leads, and an
/// address written as one, every redirect's included.
pub(crate) fn public() -> &'static reqwest::Client {
    static PUBLIC: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
        let hops = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 10 {
                attempt.error("too many redirects")
            } else if !palantarr_sdk::outbound::url_reaches(attempt.url(), Reach::Public) {
                attempt.error("a redirect to an address that's not allowed")
            } else {
                attempt.follow()
            }
        });
        palantarr_sdk::outbound::builder(Reach::Public).redirect(hops).build().expect("the public client builds")
    });
    &PUBLIC
}

/// The client to ask `realm` with ([`fetch_token`]): the registry's own
/// for its origin, else a public-only one, over the registry's scheme.
fn realm_client<'a>(
    realm: &reqwest::Url,
    challenged: &str,
    http: &'a reqwest::Client,
) -> Result<&'a reqwest::Client, String> {
    let registry = reqwest::Url::parse(challenged).map_err(|e| format!("OCI auth: {e}"))?;
    if realm.origin() == registry.origin() {
        return Ok(http);
    }
    if realm.scheme() != registry.scheme() {
        return Err(format!("OCI auth realm isn't {} like its registry", registry.scheme()));
    }
    if !palantarr_sdk::outbound::url_reaches(realm, Reach::Public) {
        return Err("OCI auth realm is elsewhere and not on the public internet".into());
    }
    Ok(public())
}

/// Pulls the `.wasm` layer of `reference` over `scheme` (`https`, or `http`
/// for a local registry), checking the manifest against a pinned digest and
/// the layer against its own.
pub async fn pull_wasm(http: &reqwest::Client, scheme: &str, reference: &str) -> Result<Vec<u8>, String> {
    let (registry, repo, tag) = split_ref(reference)?;
    let base = format!("{scheme}://{registry}/v2/{repo}");
    let (resp, token) =
        get(http, &format!("{base}/manifests/{tag}"), Some(MANIFEST_ACCEPT), None, Duration::from_secs(30))
            .await
            .map_err(|e| format!("OCI manifest {reference}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("OCI manifest {reference} returned {}", resp.status()));
    }
    let raw = crate::body::read(resp, crate::body::OCI_DOCUMENT_MAX)
        .await
        .map_err(|e| format!("OCI manifest {reference}: {e}"))?;
    // Pinned by digest: the manifest has to be that one.
    if tag.starts_with("sha256:") && !crate::signing::matches_digest(&raw, tag) {
        return Err(format!("OCI manifest for {reference} doesn't match its digest"));
    }
    let manifest: Manifest =
        serde_json::from_slice(&raw).map_err(|e| format!("invalid OCI manifest for {reference}: {e}"))?;
    let layer = manifest
        .layers
        .iter()
        .find(|l| l.media_type.contains("wasm"))
        .ok_or_else(|| format!("OCI manifest for {reference} has no wasm layer"))?;

    let (blob_resp, _) =
        get(http, &format!("{base}/blobs/{}", layer.digest), None, token.as_deref(), Duration::from_secs(60))
            .await
            .map_err(|e| format!("OCI blob {reference}: {e}"))?;
    if !blob_resp.status().is_success() {
        return Err(format!("OCI blob {reference} returned {}", blob_resp.status()));
    }
    let blob = crate::body::read(blob_resp, crate::body::WASM_MAX)
        .await
        .map_err(|e| format!("OCI blob read {reference}: {e}"))?;
    if !crate::signing::matches_digest(&blob, &layer.digest) {
        return Err(format!("OCI blob for {reference} doesn't match its digest"));
    }
    Ok(blob)
}

#[cfg(test)]
mod tests {
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode, header},
        response::{IntoResponse, Response},
        routing::get as route_get,
    };
    use serde_json::json;
    use sha2::{Digest, Sha256};

    use super::*;

    fn sha(bytes: &[u8]) -> String {
        format!("sha256:{:x}", Sha256::digest(bytes))
    }

    /// A registry that answers only a bearer token from its realm, as GHCR
    /// does, serving `blob` for any digest.
    async fn registry(manifest: String, blob: &'static [u8]) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let authed = |h: &HeaderMap| h.get(header::AUTHORIZATION).is_some_and(|v| v == "Bearer t0k");
        let challenge = move || -> Response {
            let www = format!(r#"Bearer realm="http://{addr}/token",service="test",scope="repository:p/w:pull""#);
            (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, www)]).into_response()
        };
        let app = Router::new()
            .route("/token", route_get(|| async { Json(json!({ "token": "t0k" })) }))
            .route(
                "/v2/p/w/manifests/{tag}",
                route_get(move |h: HeaderMap| async move {
                    if authed(&h) { manifest.clone().into_response() } else { challenge() }
                }),
            )
            .route(
                "/v2/p/w/blobs/{digest}",
                route_get(
                    move |h: HeaderMap| async move { if authed(&h) { blob.into_response() } else { challenge() } },
                ),
            );
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        addr.to_string()
    }

    fn wasm_manifest(blob: &[u8]) -> String {
        json!({ "schemaVersion": 2, "layers": [{ "mediaType": "application/wasm", "digest": sha(blob) }] }).to_string()
    }

    #[test]
    fn references_split_into_registry_repo_and_tag() {
        assert_eq!(split_ref("oci://ghcr.io/o/p:v1").unwrap(), ("ghcr.io", "o/p", "v1"));
        assert_eq!(split_ref("ghcr.io/o/p").unwrap(), ("ghcr.io", "o/p", "latest"));
        assert_eq!(split_ref("localhost:5000/o/p").unwrap(), ("localhost:5000", "o/p", "latest"));
        assert_eq!(split_ref("ghcr.io/o/p:v1@sha256:ab").unwrap(), ("ghcr.io", "o/p", "sha256:ab"));
        assert!(split_ref("nothing").is_err());
    }

    #[tokio::test]
    async fn a_wasm_layer_is_pulled_through_the_registrys_token() {
        const BLOB: &[u8] = b"\0asm wasm bytes";
        let addr = registry(wasm_manifest(BLOB), BLOB).await;
        let got = pull_wasm(&reqwest::Client::new(), "http", &format!("oci://{addr}/p/w:main")).await.unwrap();
        assert_eq!(got, BLOB);
    }

    #[tokio::test]
    async fn a_pinned_manifest_must_match_its_digest() {
        const BLOB: &[u8] = b"\0asm wasm bytes";
        let manifest = wasm_manifest(BLOB);
        let addr = registry(manifest.clone(), BLOB).await;
        let http = reqwest::Client::new();
        assert!(pull_wasm(&http, "http", &format!("{addr}/p/w@{}", sha(manifest.as_bytes()))).await.is_ok());
        let wrong = format!("{addr}/p/w@{}", sha(b"another manifest"));
        let err = pull_wasm(&http, "http", &wrong).await.unwrap_err();
        assert!(err.contains("doesn't match its digest"), "{err}");
    }

    #[tokio::test]
    async fn a_blob_must_match_its_layer_digest() {
        let addr = registry(wasm_manifest(b"what the manifest promised"), b"what it serves").await;
        let err = pull_wasm(&reqwest::Client::new(), "http", &format!("{addr}/p/w:main")).await.unwrap_err();
        assert!(err.contains("doesn't match its digest"), "{err}");
    }

    #[tokio::test]
    async fn a_token_is_asked_of_the_realm_a_bearer_challenge_names() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let realm = Upstream::start(|asked| match asked.path.as_str() {
            "/token" => Answer::json(json!({ "token": "t", "access_token": "ignored" })),
            "/access" => Answer::json(json!({ "access_token": "a" })),
            "/none" => Answer::json(json!({})),
            "/garbled" => Answer::text("text/plain", "not json"),
            _ => Answer::status(500),
        })
        .await;
        let http = reqwest::Client::new();
        let at = realm.url();
        let token = |www: String| {
            let (http, registry) = (http.clone(), format!("{at}/v2/p/w/manifests/main"));
            async move { fetch_token(&www, &registry, &http).await }
        };

        let got = token(format!(r#"Bearer realm="{at}/token",service="reg",scope="repository:p/w:pull",other=1"#));
        assert_eq!(got.await, Ok(Some("t".into())));
        let asked = realm.asked();
        assert_eq!(asked[0].query_value("service").as_deref(), Some("reg"));
        assert_eq!(asked[0].query_value("scope").as_deref(), Some("repository:p/w:pull"));
        assert_eq!(token(format!("bearer realm={at}/access")).await, Ok(Some("a".into())));
        assert_eq!(token(format!("Bearer realm={at}/none")).await, Ok(None));

        assert_eq!(token("Basic realm=\"registry\"".into()).await, Ok(None), "not a bearer challenge");
        assert_eq!(token("Bearer service=reg,junk".into()).await, Ok(None), "no realm to ask");
        assert!(token("Bearer realm=nowhere".into()).await.unwrap_err().starts_with("OCI auth realm"));
        assert_eq!(
            token(format!("Bearer realm={at}/down")).await,
            Err("OCI auth returned 500 Internal Server Error".into())
        );
        assert!(token(format!("Bearer realm={at}/garbled")).await.unwrap_err().starts_with("OCI auth body"));
        let down = "http://127.0.0.1:1";
        let err = fetch_token(&format!("Bearer realm={down}/token"), &format!("{down}/v2/"), &http).await;
        assert!(err.unwrap_err().starts_with("OCI auth:"));
    }

    #[tokio::test]
    async fn a_realm_elsewhere_is_on_the_public_internet_and_never_a_downgrade() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let realm = Upstream::start(|_| Answer::json(json!({ "token": "t" }))).await;
        let http = reqwest::Client::new();
        let token = |www: String, registry: String| {
            let http = http.clone();
            async move { fetch_token(&www, &registry, &http).await }
        };
        let port = realm.url().rsplit(':').next().unwrap().to_owned();

        // On the registry's own origin, it's the registry's.
        let own = token(format!("Bearer realm={}/token", realm.url()), format!("{}/v2/p/w/manifests/1", realm.url()));
        assert_eq!(own.await, Ok(Some("t".into())));
        // Anywhere else, only the public internet: not this machine, by
        // name or by address, nor a private network or cloud metadata.
        let registry = "http://registry.example/v2/p/w/manifests/1".to_owned();
        for elsewhere in [
            format!("http://localhost:{port}/token"),
            format!("http://127.0.0.1:{port}/token"),
            "http://10.0.0.1/token".into(),
            "http://169.254.169.254/latest/meta-data".into(),
        ] {
            let err = token(format!("Bearer realm={elsewhere}"), registry.clone()).await.unwrap_err();
            assert!(err.starts_with("OCI auth"), "{elsewhere}: {err}");
        }
        assert_eq!(realm.asked().len(), 1, "only the registry's own realm was asked");
        // A registry over https never sends its client to a realm over http.
        let err = token("Bearer realm=http://registry.example/token".into(), "https://registry.example/v2/".into());
        assert!(err.await.unwrap_err().contains("https"));
        let err = token("Bearer realm=file:///etc/passwd".into(), registry).await.unwrap_err();
        assert!(err.contains("http"), "{err}");
    }
}
