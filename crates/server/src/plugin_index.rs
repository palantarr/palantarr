//! Registries' indexes (`palantarr_sdk::index`), read to install plugins by
//! id: a deployment's defaults and its declarative in-process plugins.

use std::time::Duration;

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use palantarr_sdk::{
    CarriedIndex,
    index::{self, Index, Listing, Named, Signer},
};

use crate::{
    api::{AppState, error},
    auth::PluginCaller,
};

/// The indexes to read: `PALANTARR_PLUGIN_INDEXES` (comma-separated), else
/// palantarr's own registry and the copy this image was built with, a
/// release's own first (`index::default_indexes`).
pub fn urls_from_env() -> Vec<String> {
    let urls: Vec<String> = std::env::var("PALANTARR_PLUGIN_INDEXES")
        .ok()
        .map(|v| v.split([',', '\n']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default();
    if urls.is_empty() { index::default_indexes(&crate::version::version()).map(str::to_owned).into() } else { urls }
}

/// One index: its signer and listings, and the registries it names.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub signer: Option<Signer>,
    pub listings: Vec<Listing>,
    pub registries: Vec<Named>,
}

/// Every index that can be read, in order, then those they name, and why
/// the others couldn't.
pub async fn load_all(http: &reqwest::Client, urls: &[String]) -> (Vec<Loaded>, Vec<String>) {
    let (mut loaded, mut errors) = (vec![], vec![]);
    for url in urls {
        match load(http, url).await {
            Ok(l) => loaded.push(l),
            Err(e) => errors.push(format!("{url}: {e}")),
        }
    }
    with_named(http, urls, loaded, errors).await
}

/// The first index that can be read, then those it names, and why any
/// before or named by it couldn't.
pub async fn load_first(http: &reqwest::Client, urls: &[String]) -> (Vec<Loaded>, Vec<String>) {
    let mut errors = vec![];
    for url in urls {
        match load(http, url).await {
            Ok(l) => return with_named(http, urls, vec![l], errors).await,
            Err(e) => errors.push(format!("{url}: {e}")),
        }
    }
    (vec![], errors)
}

/// `loaded`, then the registries they name that `urls` doesn't, all asked
/// at once. Theirs aren't followed.
async fn with_named(
    http: &reqwest::Client,
    urls: &[String],
    mut loaded: Vec<Loaded>,
    mut errors: Vec<String>,
) -> (Vec<Loaded>, Vec<String>) {
    let named = index::named(loaded.iter().flat_map(|l| &l.registries), |url| urls.iter().any(|u| u == url));
    let read = futures::future::join_all(named.iter().map(async |r| load(http, &r.url).await)).await;
    for (r, read) in named.iter().zip(read) {
        match read {
            Ok(l) => loaded.push(held(r, l)),
            Err(e) => errors.push(format!("{}: {e}", r.url)),
        }
    }
    (loaded, errors)
}

/// What the registry `named` lists, signed by who it's named with.
fn held(named: &Named, read: Loaded) -> Loaded {
    Loaded { signer: Some(named.signer.clone()), listings: named.held(read.listings), registries: vec![] }
}

/// An index from an `http(s)://` URL or a `file://` path.
pub async fn load(http: &reqwest::Client, url: &str) -> Result<Loaded, String> {
    let index = read(http, url).await?;
    Ok(Loaded { signer: index.signer, listings: index.plugins, registries: index.registries })
}

/// Who signs what the index at `url` lists, the registries it names included.
pub async fn signers(url: &str) -> Result<Vec<Signer>, String> {
    Ok(read(&reqwest::Client::new(), url).await?.signers())
}

/// The index at `url`, whole.
async fn read(http: &reqwest::Client, url: &str) -> Result<Index, String> {
    let text = if url.starts_with("http://") || url.starts_with("https://") {
        let res = http
            .get(url)
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|e| format!("couldn't fetch it: {}", e.without_url()))?;
        if !res.status().is_success() {
            return Err(format!("it answered {}", res.status()));
        }
        let body = crate::body::read(res, crate::body::INDEX_MAX).await?;
        String::from_utf8(body).map_err(|_| "it isn't text".to_owned())?
    } else {
        tokio::fs::read_to_string(file_path(url)).await.map_err(|e| format!("couldn't read it: {e}"))?
    };
    let index = Index::parse(&text)?;
    let problems = index.problems();
    if !problems.is_empty() {
        return Err(format!("not a valid index: {}", problems.join("; ")));
    }
    Ok(index)
}

/// `GET /api/v1/host/index` (plugin port): the registry index this build
/// carries, the app's own or the image's file.
pub async fn carried(_: PluginCaller, State(s): State<AppState>) -> Response {
    if let Some(index) = &s.carried_index {
        return Json(index.as_ref()).into_response();
    }
    match tokio::fs::read_to_string(file_path(index::BUNDLED_INDEX)).await {
        Ok(index) => Json(CarriedIndex { version: crate::version::version(), index }).into_response(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            error(StatusCode::NOT_FOUND, "this build carries no registry index")
        }
        Err(e) => {
            tracing::error!(error = %e, "the registry index this build carries can't be read");
            error(StatusCode::INTERNAL_SERVER_ERROR, "the registry index can't be read: see the server log")
        }
    }
}

/// The path a `file://` URL (or a bare path) names.
pub fn file_path(url: &str) -> &str {
    let path = url.strip_prefix("file://").unwrap_or(url);
    // `file:///C:/...` on Windows: the drive, not a root-relative path.
    match path.strip_prefix('/') {
        Some(rest) if rest.get(1..2) == Some(":") => rest,
        _ => path,
    }
}

/// How to install `spec` (`id` or `id@version`) as `artifact`, from the
/// first index that lists it.
pub fn resolve(
    indexes: &[Loaded],
    spec: &str,
    artifact: index::Artifact,
) -> Result<palantarr_sdk::HostInstallRequest, String> {
    let (id, version) = index::parse_spec(spec);
    let (listing, signer) = indexes
        .iter()
        .find_map(|i| i.listings.iter().find(|l| l.id == id).map(|l| (l, i.signer.as_ref())))
        .ok_or_else(|| format!("{id}: no registry lists it"))?;
    index::install_request(listing, signer, version, artifact, palantarr_sdk::features::known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_first_index_that_can_be_read_is_used() {
        let tmp = palantarr_sdk::testing::TempDir::new("indexes");
        let at = |name: &str| format!("file://{}", tmp.path().join(name).display());
        for name in ["a.yaml", "b.yaml"] {
            std::fs::write(tmp.path().join(name), "version: 1\n").unwrap();
        }
        let urls = [at("missing.yaml"), at("a.yaml"), at("b.yaml")];
        let http = reqwest::Client::new();
        let (loaded, errors) = load_first(&http, &urls).await;
        assert_eq!((loaded.len(), errors.len()), (1, 1), "{errors:?}");
        let (loaded, errors) = load_all(&http, &urls).await;
        assert_eq!((loaded.len(), errors.len()), (2, 1), "{errors:?}");
    }

    #[test]
    fn a_plugin_of_a_named_registry_installs_only_signed_as_its_named() {
        let (ours, theirs) =
            (Signer::new("https://issuer.example", "ours"), Signer::new("https://issuer.example", "b"));
        let listing = |id: &str, signer: &str| {
            format!(
                "version: 1\nplugins:\n  - {{id: {id}, name: X, description: d, kind: native, status: prototype, icon: x.svg, \
                 versions: [{{version: '1.0.0', wasm: 'registry.example/x:1.0.0'}}]{signer}}}\n"
            )
        };
        let read = |yaml: String, signer: Option<&Signer>| {
            let i = Index::parse(&yaml).unwrap();
            Loaded { signer: signer.cloned(), listings: i.plugins, registries: i.registries }
        };
        let named = Named { url: "https://registry.example/i.yaml".into(), signer: theirs.clone() };
        // It says another signer, for itself and for the plugin.
        let says = read(listing("x", ", signer: {issuer: https://else.example, identity: c}"), Some(&ours));
        let indexes = [read(listing("y", ""), Some(&ours)), held(&named, says)];
        let req = resolve(&indexes, "x", index::Artifact::Wasm).unwrap();
        assert_eq!((req.signer, req.require_signature), (Some(theirs), Some(true)));
        assert_eq!(resolve(&indexes, "y", index::Artifact::Wasm).unwrap().signer, Some(ours));
    }

    #[tokio::test]
    async fn an_index_too_large_is_refused_unread() {
        let app = axum::Router::new().route("/", axum::routing::get(|| async { vec![b' '; 5 << 20] }));
        let url = format!("{}/", palantarr_sdk::testing::serve(app).await);
        let err = load(&reqwest::Client::new(), &url).await.expect_err("refused");
        assert!(err.contains("over 4 MiB"), "{err}");
    }
}
