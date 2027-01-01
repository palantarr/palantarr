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
    index::{self, Index, Listing, Signer},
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

/// One index: its signer and listings.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub signer: Option<Signer>,
    pub listings: Vec<Listing>,
}

/// Every index that can be read, in order, and why the others couldn't.
pub async fn load_all(http: &reqwest::Client, urls: &[String]) -> (Vec<Loaded>, Vec<String>) {
    let (mut loaded, mut errors) = (vec![], vec![]);
    for url in urls {
        match load(http, url).await {
            Ok(l) => loaded.push(l),
            Err(e) => errors.push(format!("{url}: {e}")),
        }
    }
    (loaded, errors)
}

/// An index from an `http(s)://` URL or a `file://` path.
pub async fn load(http: &reqwest::Client, url: &str) -> Result<Loaded, String> {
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
    Ok(Loaded { signer: index.signer, listings: index.plugins })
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
    async fn an_index_too_large_is_refused_unread() {
        let app = axum::Router::new().route("/", axum::routing::get(|| async { vec![b' '; 5 << 20] }));
        let url = format!("{}/", palantarr_sdk::testing::serve(app).await);
        let err = load(&reqwest::Client::new(), &url).await.expect_err("refused");
        assert!(err.contains("over 4 MiB"), "{err}");
    }
}
