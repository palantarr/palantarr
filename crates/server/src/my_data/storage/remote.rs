//! Storage of a user's own, reached through the plugin that offers it
//! (`service::OWN_STORAGE`): opened with its link, then by an id alone.

use std::{sync::Arc, time::Duration};

use axum::body::Bytes;
use palantarr_sdk::{
    API_VERSION, StorageClosed, StorageKinds, StorageLink, StorageOpened, StoredFile, StoredFiles,
    http::encode_component, service,
};
use reqwest::Method;
use serde::de::DeserializeOwned;
use tokio::sync::mpsc;

use crate::{
    api::AppState,
    body::{self, CallFailed},
    broker::{self, Types},
    media::{call_as_server, sent},
    registry::Plugin,
};

/// How long the storage may take to say what's asked of it: some are slow.
const ANSWERS: Duration = Duration::from_secs(120);
/// The slowest a file may go there, in bytes a second, past that.
const SLOWEST: u64 = 16 << 10;
/// How long a file read may give nothing.
const STALL: Duration = Duration::from_secs(120);

pub struct Remote {
    http: reqwest::Client,
    plugin: Arc<Plugin>,
    /// `…/v1/own-storage/{id}`.
    url: String,
}

/// The plugins that reach storage, on and set up.
pub async fn reaching(s: &AppState) -> Vec<Arc<Plugin>> {
    let serving = broker::serving(s, &[], service::OWN_STORAGE, &Types::All, None).await;
    serving.map(|on| on.ready).unwrap_or_default()
}

/// What `plugin` reaches.
pub async fn kinds(s: &AppState, plugin: &Plugin) -> Result<StorageKinds, CallFailed> {
    let asked = call_as_server(s.registry.http(), plugin, service::OWN_STORAGE, &serde_json::json!({})).await;
    asked.map_err(in_its_words)
}

/// A failure as its plugin said it, for a user to read: without how the
/// call to the plugin went.
fn in_its_words(e: CallFailed) -> CallFailed {
    let said = e.error.strip_prefix("HTTP ").and_then(|rest| rest.split_once(": ")).map_or(&*e.error, |(_, said)| said);
    CallFailed { error: said.strip_prefix("upstream: ").unwrap_or(said).to_owned(), why: e.why }
}

impl Remote {
    pub async fn open(s: &AppState, plugin: &str, link: &StorageLink) -> Result<Remote, CallFailed> {
        let on = reaching(s).await.into_iter().find(|p| p.manifest.id == plugin);
        let plugin = on.ok_or_else(|| format!("{plugin} isn't running, or an admin turned it off"))?;
        let http = s.registry.http().clone();
        let all = format!("{}/{API_VERSION}/own-storage", plugin.url);
        let mut one = Remote { http, plugin, url: String::new() };
        let opened: StorageOpened = one.asked(one.call(Method::POST, &all, ANSWERS).json(link)).await?;
        one.url = format!("{all}/{}", encode_component(&opened.id));
        Ok(one)
    }

    fn call(&self, method: Method, url: &str, within: Duration) -> reqwest::RequestBuilder {
        self.plugin.call(&self.http, method, url).timeout(within)
    }

    async fn asked<T: DeserializeOwned>(&self, req: reqwest::RequestBuilder) -> Result<T, CallFailed> {
        sent(self.plugin.manifest.id.clone(), service::OWN_STORAGE.into(), None, req, None).await.map_err(in_its_words)
    }

    /// Sends `req`, whose answer has nothing in it, or a file.
    async fn answered(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, CallFailed> {
        let r = req.send().await.map_err(CallFailed::unreached)?;
        if r.status().is_success() { Ok(r) } else { Err(in_its_words(body::refusal(r).await)) }
    }

    fn file(&self, path: &str) -> String {
        let parts: Vec<String> = path.split('/').map(encode_component).collect();
        format!("{}/file/{}", self.url, parts.join("/"))
    }

    /// The files at most `depth` parts down, or all under the folder `under`.
    pub async fn files(&self, under: Option<&str>, depth: Option<u32>) -> Result<Vec<StoredFile>, CallFailed> {
        let depth = depth.map(|d| d.to_string());
        let asked = [("under", under), ("depth", depth.as_deref())];
        let asked: Vec<(&str, &str)> = asked.into_iter().filter_map(|(k, v)| Some((k, v?))).collect();
        let req = self.call(Method::GET, &format!("{}/files", self.url), ANSWERS).query(&asked);
        Ok(self.asked::<StoredFiles>(req).await?.files)
    }

    /// Puts the `size` bytes that come from `parts` at `path`.
    pub async fn put(
        &self,
        path: &str,
        size: u64,
        parts: mpsc::Receiver<Result<Bytes, std::io::Error>>,
    ) -> Result<(), CallFailed> {
        let bytes = futures::stream::unfold(parts, |mut rx| async move { Some((rx.recv().await?, rx)) });
        let within = ANSWERS + Duration::from_secs(size / SLOWEST);
        let req = self.call(Method::PUT, &self.file(path), within).header(reqwest::header::CONTENT_LENGTH, size);
        self.answered(req.body(reqwest::Body::wrap_stream(bytes))).await?;
        Ok(())
    }

    /// `path`'s bytes as they come.
    pub async fn get(&self, path: &str) -> Result<Reading, CallFailed> {
        let req = self.plugin.call(&self.http, Method::GET, &self.file(path));
        let begun = tokio::time::timeout(ANSWERS, self.answered(req)).await;
        begun.map_err(|_| CallFailed::timed_out("it took too long to answer"))?.map(Reading)
    }

    pub async fn remove(&self, path: &str) -> Result<(), CallFailed> {
        self.answered(self.call(Method::DELETE, &self.file(path), ANSWERS)).await.map(drop)
    }

    /// Closes it: the fields of its link that are others now.
    pub async fn close(self) -> StorageClosed {
        let closed = self.asked(self.call(Method::DELETE, &self.url, ANSWERS)).await;
        closed.unwrap_or_else(|error| {
            tracing::warn!(plugin = %self.plugin.manifest.id, %error, "own storage: not closed");
            StorageClosed::default()
        })
    }
}

pub struct Reading(reqwest::Response);

impl Reading {
    pub async fn next(&mut self) -> Result<Option<Bytes>, CallFailed> {
        Ok(body::next_chunk(&mut self.0, STALL).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_told_in_the_plugins_words() {
        let told = |error: &str| in_its_words(CallFailed::from(error.to_owned())).error;
        assert_eq!(told("HTTP 502 Bad Gateway: upstream: the password: wrong"), "the password: wrong");
        assert_eq!(told("HTTP 422 Unprocessable Entity: no such folder"), "no such folder");
        assert_eq!(told("HTTP 500 Internal Server Error"), "HTTP 500 Internal Server Error");
    }
}
