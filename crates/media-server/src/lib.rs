//! Shared parts of palantarr's media-server integrations: what every
//! server's manifest says alike,
//! an item's assets as a server lists them, or converted as they play
//! ([`converted`]), `discover` and `progress` alike,
//! a title that arrived picked up ([`rescan`]),
//! and ([`video`]) a film or series as an item.

pub mod assets;
pub mod converted;
mod manifest;
pub mod rescan;
#[cfg(feature = "testing")]
pub mod testing;
pub mod video;
pub mod watching;

/// What a media server's plugin names throughout: the parts it implements
/// and the helpers its manifest and requests use, the SDK's views and what
/// reads an upstream's JSON.
pub mod prelude {
    pub use async_trait::async_trait;
    pub use palantarr_sdk::{
        CalendarEntry, CalendarQuery, CheckOutcome, Dataset, DatasetRows, Doc, Field, FieldKind, FillContext, FillData,
        ImageSize, Item, LibraryQuery, ListItem, Manifest, PluginReport, SearchQuery, SearchResult, Setting,
        SettingKind, Viewer, ViewerOpenResponse, ViewerVerb, http,
        runtime::{self, ImageResponse, PluginError},
        service,
    };
    pub use serde::{Deserialize, de::DeserializeOwned};
    pub use serde_json::{Value, json};

    pub use palantarr_sdk::integration::{
        Arrivals, Artwork, Assets, Brokered, Configured, Datasets, Integration, Jobs, Requests, Views, Watching,
        recent_fill,
    };

    pub use crate::rescan::{Rescans, Shelf, media_root, media_root_setting};
    pub use crate::{
        Api, Endpoint, Gets, admitted, body, held, link_viewer, manifest, media_types, offers, suggests, title_fields,
        unread_field, unread_report, upstream_check,
    };
}

pub use manifest::{
    manifest, media_types, offers, suggests, title_fields, unread_field, unread_report, upstream_check,
};

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use palantarr_sdk::{
    Item, Resolved, SearchResult,
    http::{Client, RequestBuilder, Response},
    runtime::{self, PluginError},
};
use serde::de::DeserializeOwned;

/// A server signed in to by name: its `url`, `username`, `password` and
/// `publicUrl` settings.
#[derive(Clone)]
pub struct Account {
    pub url: String,
    pub username: String,
    pub password: String,
    /// Where a browser reaches it, for links.
    pub public_url: Option<String>,
}

impl Account {
    /// As the settings are now: the URL, username and password needed.
    pub fn now() -> Result<Account, PluginError> {
        let s = runtime::settings();
        Ok(Account {
            url: s.need_url("url")?.to_owned(),
            username: s.need("username")?.to_owned(),
            password: s.need("password")?.to_owned(),
            public_url: s.url("publicUrl").map(str::to_owned),
        })
    }
}

/// The `Authorization` header signing in as the `username` and `password`
/// settings `s` has, if it has both.
pub fn basic_auth(s: &Resolved) -> Option<String> {
    let (user, password) = (s.str("username")?, s.str("password")?);
    Some(format!("Basic {}", B64.encode(format!("{user}:{password}"))))
}

/// Opens `item` in one of the `expected` link viewers: the server's public
/// address (the browser can't reach its internal one) and `path` of the
/// item's id, percent-encoded.
pub fn link_viewer(
    viewer: &str,
    expected: &[&str],
    public_url: Option<&str>,
    item: &str,
    path: impl FnOnce(&str) -> String,
) -> Result<palantarr_sdk::ViewerOpenResponse, PluginError> {
    if !expected.contains(&viewer) {
        return Err(PluginError::BadRequest(format!("unknown viewer {viewer}")));
    }
    let Some(base) = public_url.map(|u| u.trim().trim_end_matches('/')).filter(|u| !u.is_empty()) else {
        return Err(PluginError::BadRequest("publicUrl isn't set: there's no address a browser can open".into()));
    };
    let id = palantarr_sdk::http::encode_component(item);
    Ok(palantarr_sdk::ViewerOpenResponse { url: format!("{base}{}", path(&id)) })
}

/// What a server found that it holds, as search results.
pub fn held(items: impl IntoIterator<Item = Item>) -> Vec<SearchResult> {
    items.into_iter().map(|item| SearchResult { item, in_library: true }).collect()
}

/// Where a server's API is, what calls it, and its words for turning
/// the credentials down.
pub struct Endpoint<'a> {
    /// What it says it refused, on a 401 or 403.
    pub refused: &'static str,
    pub http: &'a Client,
    /// The server's URL, and where its API is under it (`api/`, say).
    pub url: &'a str,
    pub path: &'static str,
}

/// A server reached over its HTTP API: where it is ([`Endpoint`]) and how
/// a request is signed.
#[async_trait::async_trait]
pub trait Api: palantarr_sdk::integration::Configured {
    /// Its API, with the settings `c`.
    fn api<'a>(&'a self, c: &'a Self::Config) -> Endpoint<'a>;

    /// `req`, with the server's credentials.
    fn sign(c: &Self::Config, req: RequestBuilder) -> RequestBuilder;

    /// Where `path` is on its API.
    fn api_url(&self, c: &Self::Config, path: &str) -> String {
        let at = self.api(c);
        format!("{}/{}{path}", at.url, at.path)
    }

    /// What `req`, signed, answers: an error if the server turned its
    /// credentials down.
    async fn send(&self, c: &Self::Config, req: RequestBuilder) -> Result<Response, PluginError> {
        admitted(Self::sign(c, req).send().await.map_err(PluginError::upstream)?, self.api(c).refused)
    }

    /// What `path` answers asked with `query`, read as JSON: none if the
    /// server has nothing there (a 404).
    async fn find<T: DeserializeOwned + Send>(
        &self,
        c: &Self::Config,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Option<T>, PluginError> {
        let req = self.api(c).http.get(self.api_url(c, path)).query_pairs(query);
        let resp = self.send(c, req).await?;
        if resp.status() == 404 { Ok(None) } else { body(resp, "response").map(Some) }
    }
}

/// A server whose API answers a `GET` in JSON.
#[async_trait::async_trait]
pub trait Gets: palantarr_sdk::integration::Configured {
    /// What `path` answers asked with `query`, read as JSON.
    async fn get<T: DeserializeOwned + Send>(
        &self,
        c: &Self::Config,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, PluginError>;
}

/// An [`Api`]'s `GET`: signed, at [`Api::api_url`].
#[async_trait::async_trait]
impl<A: Api> Gets for A {
    async fn get<T: DeserializeOwned + Send>(
        &self,
        c: &Self::Config,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, PluginError> {
        let req = self.api(c).http.get(self.api_url(c, path)).query_pairs(query);
        body(self.send(c, req).await?, "response")
    }
}

/// `resp`, unless the server turned its credentials down (a 401 or 403):
/// then `refused`, the server's words for what it refused.
pub fn admitted(resp: Response, refused: &str) -> Result<Response, PluginError> {
    if matches!(resp.status(), 401 | 403) { Err(PluginError::Upstream(refused.into())) } else { Ok(resp) }
}

/// What `resp` answers, read as JSON: an error for a failed answer, or one
/// that isn't a `T` (an "unexpected `what`").
pub fn body<T: DeserializeOwned>(resp: Response, what: &str) -> Result<T, PluginError> {
    resp.error_for_status()
        .map_err(PluginError::upstream)?
        .json()
        .map_err(|e| PluginError::Upstream(format!("unexpected {what}: {e}")))
}

/// What `resp` answers, as text: an error for a failed answer.
pub fn body_text(resp: Response) -> Result<String, PluginError> {
    Ok(resp.error_for_status().map_err(PluginError::upstream)?.text())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use palantarr_sdk::{Setting, SettingKind};
    use serde_json::json;

    use super::*;

    #[test]
    fn a_link_viewer_opens_the_public_address_with_the_item_encoded() {
        let open = |viewer, public| link_viewer(viewer, &["play"], public, "a b/c?", |id| format!("/item/{id}"));
        assert_eq!(
            open("play", Some("https://media.example/")).unwrap().url,
            "https://media.example/item/a%20b%2Fc%3F"
        );
        assert!(matches!(open("read", Some("https://media.example")), Err(PluginError::BadRequest(_))));
        // The browser can't reach the server's internal address: no public
        // one is no link, not that.
        assert!(matches!(open("play", None), Err(PluginError::BadRequest(m)) if m.contains("publicUrl")));
        assert!(open("play", Some("  ")).is_err());
    }

    #[test]
    fn basic_auth_is_both_the_username_and_password_or_none() {
        let settings =
            [Setting::new("username", "U", SettingKind::Text), Setting::new("password", "P", SettingKind::Secret)];
        let with = |v: serde_json::Value| {
            let stored: BTreeMap<String, serde_json::Value> = serde_json::from_value(v).unwrap_or_default();
            Resolved::resolve("shelf", &settings, &stored, |_| None)
        };
        assert_eq!(basic_auth(&with(json!({"username": "u", "password": "p"}))).as_deref(), Some("Basic dTpw"));
        assert_eq!(basic_auth(&with(json!({"username": "u"}))), None);
    }
}
