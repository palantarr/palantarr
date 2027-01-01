//! The files a [`FakeServer`] gives a plugin that reads them: what it keeps
//! offline, and what an item has. As the real one, only for a user the
//! plugin keeps something for, or whose grant it shows.

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;

use super::{FakeServer, Shared, grant_of};
use crate::{AssetsResponse, FromPlugin, ItemRef, KeptOffline, MediaAsset, OfflineItem, runtime::Acting};

/// A file's bytes, by asset id.
type Files = BTreeMap<String, Vec<u8>>;

/// One item kept, and its files.
type Item = (OfflineItem, Files);

/// One item's files, whether kept or not.
type Held = (FromPlugin<ItemRef>, Vec<MediaAsset>, Files);

/// A part of a file read: the item, the asset, and its first and last
/// byte.
pub type KeptRead = (String, String, u64, u64);

#[derive(Default)]
pub(super) struct Offline {
    items: Vec<Item>,
    held: Vec<Held>,
    keeps_nothing: bool,
    /// While set, every read is refused as this permission.
    refused: Option<String>,
    /// How many more parts are served before every one fails; unset, all are.
    left: Option<usize>,
    reads: Vec<KeptRead>,
}

impl FakeServer {
    /// Keeps `item` offline from now on, in place of any of its id: its
    /// files' bytes in their order, each file's size said as theirs.
    pub fn keep_offline(&self, mut item: OfflineItem, bytes: &[&[u8]]) {
        let held = with_bytes(&mut item.files, bytes);
        let mut offline = self.shared.offline.lock().unwrap();
        offline.items.retain(|(i, _)| i.item_id != item.item_id);
        offline.items.push((item, held));
    }

    /// `item` has `files` from now on, in place of what it had, for
    /// [`Host::item_files`](crate::runtime::Host::item_files): their bytes in
    /// their order, each file's size said as theirs.
    pub fn hold_files(&self, item: FromPlugin<ItemRef>, mut files: Vec<MediaAsset>, bytes: &[&[u8]]) {
        let held = with_bytes(&mut files, bytes);
        let mut offline = self.shared.offline.lock().unwrap();
        offline.held.retain(|(i, ..)| *i != item);
        offline.held.push((item, files, held));
    }

    /// Work that goes on for `user`, as one a call began for them
    /// ([`Acting::now`](crate::runtime::Acting::now)).
    pub fn acting_for(&self, user: &str) -> Acting {
        Acting::of(user, "grant")
    }

    /// Keeps item `item_id` no longer.
    pub fn drop_offline(&self, item_id: &str) {
        self.shared.offline.lock().unwrap().items.retain(|(i, _)| i.item_id != item_id);
    }

    /// Says from now on that it keeps nothing offline at all, or that it does.
    pub fn keeps_nothing(&self, nothing: bool) {
        self.shared.offline.lock().unwrap().keeps_nothing = nothing;
    }

    /// Refuses reads of any file as `permission` missing (the need not
    /// approved, or the user's); `None`, none.
    pub fn refuse_kept(&self, permission: Option<&str>) {
        self.shared.offline.lock().unwrap().refused = permission.map(str::to_owned);
    }

    /// Serves `parts` more parts of files, then fails each; `None`,
    /// serves them all.
    pub fn kept_parts_left(&self, parts: Option<usize>) {
        self.shared.offline.lock().unwrap().left = parts;
    }

    /// The parts of files served, oldest first.
    pub fn kept_reads(&self) -> Vec<KeptRead> {
        self.shared.offline.lock().unwrap().reads.clone()
    }
}

/// `files`, each saying its size, and their `bytes`.
fn with_bytes(files: &mut [MediaAsset], bytes: &[&[u8]]) -> Files {
    assert_eq!(files.len(), bytes.len(), "each file's bytes");
    let mut held = Files::new();
    for (file, bytes) in files.iter_mut().zip(bytes) {
        file.size_bytes = Some(bytes.len() as u64);
        held.insert(file.id.clone(), bytes.to_vec());
    }
    held
}

pub(super) fn routes() -> Router<Arc<Shared>> {
    Router::new()
        .route("/api/v1/kept", get(list))
        .route("/api/v1/kept/{plugin}/{media_type}/{item_id}/file/{*asset_id}", get(file))
        .route("/api/v1/downloads/{plugin}/{media_type}/{item_id}/assets", get(held_list))
        .route("/api/v1/downloads/{plugin}/{media_type}/{item_id}/file/{*asset_id}", get(held_file))
}

/// Why `headers` and `q` read nothing, if they may not.
fn refusal(s: &Shared, headers: &HeaderMap, q: &BTreeMap<String, String>) -> Option<Response> {
    if let Some(permission) = &s.offline.lock().unwrap().refused {
        let body = json!({ "error": format!("{permission} not approved"), "permission": permission });
        return Some((StatusCode::FORBIDDEN, Json(body)).into_response());
    }
    let named = q.get("for_user");
    let known = named.is_some_and(|user| s.docs.lock().unwrap().keys().any(|(owner, ..)| owner == user));
    (grant_of(headers).is_none() && !known)
        .then(|| (StatusCode::FORBIDDEN, Json(json!({ "error": "acts for no such user" }))).into_response())
}

async fn list(State(s): State<Arc<Shared>>, headers: HeaderMap, Query(q): Query<BTreeMap<String, String>>) -> Response {
    if let Some(refused) = refusal(&s, &headers, &q) {
        return refused;
    }
    let offline = s.offline.lock().unwrap();
    if offline.keeps_nothing {
        return Json(KeptOffline::default()).into_response();
    }
    let wanted = |i: &&Item| q.get("media_type").is_none_or(|t| *t == i.0.media_type);
    let items = offline.items.iter().filter(wanted).map(|(i, _)| i.clone()).collect();
    Json(KeptOffline { keeping: true, items }).into_response()
}

type FilePath = Path<(String, String, String, String)>;

async fn file(
    State(s): State<Arc<Shared>>,
    Path((plugin, media_type, item_id, asset_id)): FilePath,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    let is = |i: &OfflineItem| i.ready && (&i.plugin, &i.media_type, &i.item_id) == (&plugin, &media_type, &item_id);
    let files = |o: &Offline| o.items.iter().find(|(i, _)| is(i)).map(|(_, f)| f.clone());
    part(&s, &headers, &q, files, (&item_id, &asset_id))
}

async fn held_list(
    State(s): State<Arc<Shared>>,
    Path((plugin, media_type, item_id)): Path<(String, String, String)>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    if let Some(refused) = refusal(&s, &headers, &q) {
        return refused;
    }
    let item = FromPlugin { plugin, item: ItemRef::new(media_type, item_id) };
    let found = s.offline.lock().unwrap().held.iter().find(|(i, ..)| *i == item).map(|(_, files, _)| files.clone());
    match found {
        Some(assets) => Json(AssetsResponse { assets }).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "no such item" }))).into_response(),
    }
}

async fn held_file(
    State(s): State<Arc<Shared>>,
    Path((plugin, media_type, item_id, asset_id)): FilePath,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    let item = FromPlugin { plugin, item: ItemRef::new(media_type, &item_id) };
    let files = |o: &Offline| o.held.iter().find(|(i, ..)| *i == item).map(|(.., f)| f.clone());
    part(&s, &headers, &q, files, (&item_id, &asset_id))
}

/// The part `headers` ask for of the item's file, among its `files`.
fn part(
    s: &Shared,
    headers: &HeaderMap,
    q: &BTreeMap<String, String>,
    files: impl Fn(&Offline) -> Option<Files>,
    (item_id, asset_id): (&str, &str),
) -> Response {
    if let Some(refused) = refusal(s, headers, q) {
        return refused;
    }
    let mut offline = s.offline.lock().unwrap();
    if offline.left.is_some_and(|n| n == 0) {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let Some(bytes) = files(&offline).and_then(|mut f| f.remove(asset_id)) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "no such file" }))).into_response();
    };
    let size = bytes.len();
    let asked = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (from, to) = match crate::http::byte_range(asked, size as u64) {
        Ok(Some(range)) => range,
        Ok(None) => return bytes.into_response(),
        Err(()) => return StatusCode::RANGE_NOT_SATISFIABLE.into_response(),
    };
    offline.left = offline.left.map(|n| n - 1);
    offline.reads.push((item_id.into(), asset_id.into(), from, to));
    let part = bytes[usize::try_from(from).unwrap()..=usize::try_from(to).unwrap()].to_vec();
    (StatusCode::PARTIAL_CONTENT, [(header::CONTENT_RANGE, format!("bytes {from}-{to}/{size}"))], part).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AssetRole, runtime::Expect};

    #[tokio::test]
    async fn what_it_keeps_offline_is_read_a_part_at_a_time_and_only_for_a_user_kept_for() {
        let server = FakeServer::start().await;
        let film = OfflineItem {
            plugin: "vault".into(),
            media_type: "film".into(),
            item_id: "a/1".into(),
            title: "Orbit".into(),
            ready: true,
            files: vec![MediaAsset::new("f:1", AssetRole::Primary, "orbit.mkv", "video/x-matroska")],
            ..Default::default()
        };
        server.keep_offline(film.clone(), &[b"0123456789"]);
        let host = server.host();
        assert!(host.kept_offline(Some("ada"), None).await.is_err(), "keeps nothing for ada");
        let _ = host.store_of("ada").put("for", "me", &json!({}), Expect::Any).await.unwrap();
        let kept = host.kept_offline(Some("ada"), None).await.unwrap();
        assert_eq!((kept.keeping, kept.items[0].files[0].size_bytes), (true, Some(10)));
        assert_eq!(host.kept_offline(Some("ada"), Some("book")).await.unwrap().items, []);
        assert_eq!(host.kept_file(Some("ada"), &film, "f:1", 8, 5).await.unwrap(), b"89");
        assert!(host.kept_file(Some("ada"), &film, "f:1", 10, 5).await.is_err());
        server.kept_parts_left(Some(0));
        assert!(host.kept_file(Some("ada"), &film, "f:1", 0, 5).await.is_err());
        assert_eq!(server.kept_reads(), [("a/1".into(), "f:1".into(), 8, 9)]);
        server.refuse_kept(Some("kept.files"));
        assert!(host.kept_offline(Some("ada"), None).await.is_err());
        server.refuse_kept(None);
        server.keeps_nothing(true);
        assert!(!host.kept_offline(Some("ada"), None).await.unwrap().keeping);
    }
}
