//! Downloads: releases searched for and handed off, and the events and
//! queues of what's being fetched.

use palantarr_sdk::{
    BrokerRequest, BrokerResponse, DispatchMode, Download, DownloadQueue, DownloadSubmitRequest, Failure,
    IndexerSearchRequest, NeededCapability, PluginEvent, Release, downloads,
    events::{ArrivedFile, DOWNLOAD_COMPLETED, DOWNLOAD_FAILED, DOWNLOAD_STALLED, MediaAvailable},
    runtime::{self, PluginError},
    service,
};
use serde_json::{Value, json};

use crate::{History, catalogue::answered, indexers, remote, seed};

/// Releases the indexers have for `media_type` (brokered
/// `indexer.search`), and the indexers that failed or, backed off or asked
/// their most this hour, weren't asked ([`indexers::search`]).
pub async fn indexer_search(
    host: &runtime::Host,
    media_type: &str,
    asked: IndexerSearchRequest,
) -> Result<(Vec<Release>, Vec<Failure>), runtime::HostError> {
    indexers::search(host, media_type, asked).await
}

/// Hands `release` to the download client for its protocol (brokered
/// `download.submit`), for `item_id`, filed under `category`, to be seeded
/// to its indexer's goal else `seed_goal` ([`seed::goal`]): the source
/// handed, or why not, in words.
pub async fn hand_off(
    host: &runtime::Host,
    media_type: &str,
    release: &Release,
    item_id: &str,
    category: &str,
    quality: Option<String>,
    seed_goal: Option<&palantarr_sdk::SeedGoal>,
) -> Result<String, String> {
    let why_not = |why: String| format!("Couldn't hand off {}: {why}", release.title);
    let source = release.source().ok_or_else(|| why_not("it has nothing to fetch".into()))?;
    let asked = DownloadSubmitRequest {
        url: source.to_owned(),
        name: Some(release.title.clone()),
        category: Some(category.into()),
        item_id: Some(item_id.into()),
        quality,
        media_type: Some(media_type.into()),
        seed_goal: seed::goal(release, seed_goal),
        ..Default::default()
    };
    match downloads::submit(host, release.protocol_tag(), &asked).await.map_err(why_not)? {
        Some(_) => Ok(source.to_owned()),
        None => Err(why_not(format!("no download client for {}", release.protocol_tag().unwrap_or("this release")))),
    }
}

/// The events a manager hears: its downloads finishing, failing and
/// stalling.
pub fn subscriptions() -> Vec<String> {
    [DOWNLOAD_COMPLETED, DOWNLOAD_FAILED, DOWNLOAD_STALLED].map(String::from).to_vec()
}

/// A finished download (`download.completed`) for the manager of
/// `media_type` filing under `category` ([`Download::is_for`]).
pub fn finished(event: &PluginEvent, media_type: &str, category: &str) -> Option<Download> {
    if event.kind != DOWNLOAD_COMPLETED {
        return None;
    }
    let d: Download = event.payload_as()?;
    d.is_for(media_type, category).then_some(d)
}

/// Answers `download.import` (a finished [`Download`]) with `import`, its
/// path as the manager sees it ([`arrived_here`]): the title it was filed
/// under, or `None`, there being nothing in it to import. Its caller is
/// one an admin approved (the Inbox, a manual import), so its path isn't
/// confined to the downloads folder, as a reported download's is.
pub async fn download_import<F, Fut>(
    payload: Value,
    history: &History,
    remote: &remote::RemotePaths,
    import: F,
) -> Result<Value, PluginError>
where
    F: FnOnce(Download) -> Fut,
    Fut: Future<Output = Result<Option<palantarr_sdk::DownloadImported>, PluginError>>,
{
    let d: Download = serde_json::from_value(payload).map_err(|e| PluginError::BadRequest(e.to_string()))?;
    let client = d.client.clone();
    let clients: Vec<&str> = client.as_deref().into_iter().collect();
    let d = arrived_here(history, remote, None, d, &clients).await.map_err(PluginError::BadRequest)?;
    let at = d.path.clone().unwrap_or_default();
    match import(d).await? {
        Some(filed) => Ok(json!(filed)),
        None => Err(PluginError::BadRequest(format!("nothing to import at {at:?}"))),
    }
}

/// Finished download `d`, reported by a client going by `clients`, its path
/// as the manager sees it ([`remote::RemotePaths::arrived`]); outside
/// `downloads_root` (when confined to it) and every mapping, or mapped
/// somewhere that isn't there, why not, in its history too.
pub async fn arrived_here(
    history: &History,
    remote: &remote::RemotePaths,
    downloads_root: Option<&str>,
    d: Download,
    clients: &[&str],
) -> Result<Download, String> {
    let title = d.title.clone();
    let mapped = remote.arrived(d, clients, downloads_root).await;
    if let Err(why) = &mapped {
        history.record_failure(&title, format!("not imported: {why}")).await;
    }
    mapped
}

/// The names a download goes by, to parse for what it is: its path's last
/// part, then its client's name for it. Neither is a title as it stands
/// (a client's name is often the release's): a title comes from a release
/// parsed, or a catalogue.
pub fn release_names(d: &Download) -> impl Iterator<Item = &str> {
    let path =
        d.path.as_deref().map(|p| p.trim().trim_end_matches(['/', '\\'])).and_then(|p| p.rsplit(['/', '\\']).next());
    path.into_iter().chain([d.title.as_str()]).map(str::trim).filter(|n| !n.is_empty())
}

/// A download for the manager of `media_type` filing under `category`
/// ([`Download::is_for`]) that failed or stalled (`download.failed`,
/// `download.stalled`).
pub fn gone_wrong(event: &PluginEvent, media_type: &str, category: &str) -> Option<Download> {
    if event.kind != DOWNLOAD_FAILED && event.kind != DOWNLOAD_STALLED {
        return None;
    }
    let d: Download = event.payload_as()?;
    d.is_for(media_type, category).then_some(d)
}

/// What's being fetched (`queue`, as far as `media_type` reaches) for the
/// manager of `media_type` filing under `category`; why not when no client
/// could be asked or every one asked failed ([`answered`]).
pub async fn downloads(media_type: &str, category: &str) -> Result<Vec<Download>, PluginError> {
    let asked = BrokerRequest::new(service::QUEUE).media_type(media_type);
    let failed = |why: String| PluginError::Upstream(format!("asking for its downloads: {why}"));
    queued(&answered(asked).await.map_err(failed)?, media_type, category).map_err(failed)
}

/// What the download clients' queues said: each download with the
/// `client` that has it, and each client whose queue wasn't read, why.
#[derive(Debug, Default)]
pub struct EveryQueue {
    pub items: Vec<Download>,
    pub unread: Vec<String>,
}

/// Every download client's queue (`queue`, as far as `media_type`
/// reaches), as far as the clients answered ([`every_queue_of`]).
pub(crate) async fn every_queue(media_type: &str) -> Result<EveryQueue, String> {
    every_queue_of(answered(BrokerRequest::new(service::QUEUE).media_type(media_type)).await?)
}

/// `resp`'s queues, as far as they were answered: a client that failed or
/// answered with something else is named in `unread`, the others' read;
/// why not when no client answered with a queue.
pub fn every_queue_of(resp: BrokerResponse) -> Result<EveryQueue, String> {
    let mut read = EveryQueue { unread: resp.failures.iter().map(ToString::to_string).collect(), ..Default::default() };
    let mut answered = false;
    for a in resp.answers {
        match serde_json::from_value::<DownloadQueue>(a.payload) {
            Ok(q) => {
                answered = true;
                read.items.extend(q.items.into_iter().map(|d| Download { client: Some(a.plugin.clone()), ..d }));
            }
            Err(e) => read.unread.push(format!("{}: unreadable queue: {e}", a.plugin)),
        }
    }
    if answered {
        Ok(read)
    } else {
        Err(if read.unread.is_empty() { "no download client answered".into() } else { read.unread.join("; ") })
    }
}

/// What [`downloads`] needs declared.
pub fn downloads_need(media_type: &str) -> NeededCapability {
    NeededCapability::new(service::QUEUE)
        .media_type(media_type)
        .mode(DispatchMode::All)
        .reason("What's being fetched for its titles")
}

/// The downloads in `queue` answers that are for the manager of
/// `media_type` filing under `category` ([`Download::is_for`]). An answer
/// that isn't a queue is a failure: why, in words, when no answer is one;
/// logged beside those that are.
pub fn queued(answers: &BrokerResponse, media_type: &str, category: &str) -> Result<Vec<Download>, String> {
    let mut downloads = vec![];
    let mut unreadable = vec![];
    for a in &answers.answers {
        match serde_json::from_value::<DownloadQueue>(a.payload.clone()) {
            // Its row in the plugin that listed it, so the two are known for one.
            Ok(q) => downloads.extend(q.items.into_iter().map(|d| Download {
                client: Some(a.plugin.clone()),
                client_id: Some(d.id.clone()),
                ..d
            })),
            Err(e) => unreadable.push(format!("{}: unreadable queue: {e}", a.plugin)),
        }
    }
    if !unreadable.is_empty() && unreadable.len() == answers.answers.len() {
        return Err(unreadable.join("; "));
    }
    for why in unreadable {
        tracing::warn!(failure = %why, "a download client's queue left out");
    }
    Ok(downloads.into_iter().filter(|d| d.is_for(media_type, category)).collect())
}

/// A title's download: the one for its id, or else one that doesn't say
/// what it's for whose name `matches`.
pub fn download_for<'a>(
    downloads: &'a [Download],
    item_id: &str,
    matches: impl Fn(&str) -> bool,
) -> Option<&'a Download> {
    downloads
        .iter()
        .find(|d| d.item_id.as_deref() == Some(item_id))
        .or_else(|| downloads.iter().find(|d| d.item_id.is_none() && matches(&d.title)))
}

/// A title's row in a manager's `queue`: still wanted, or being fetched,
/// with the status and progress of its download among `downloads`
/// ([`download_for`]) when there is one.
pub fn queue_item(
    media_type: &str,
    id: &str,
    title: &str,
    fetching: bool,
    downloads: &[Download],
    matches: impl Fn(&str) -> bool,
) -> Download {
    let download = download_for(downloads, id, matches);
    let status = match download {
        Some(d) => d.status.as_str(),
        None if fetching => "downloading",
        None => "queued",
    };
    let d = download.cloned().unwrap_or_default();
    Download {
        id: id.to_owned(),
        title: title.to_owned(),
        media_type: Some(media_type.to_owned()),
        item_id: None,
        status: status.to_owned(),
        // Its id is the title's, which no client knows it by.
        removable: false,
        path: None,
        ..d
    }
}

/// `media.available` for a title that arrived as `file` (relative to the
/// library), in the file's folder.
pub fn arrived(title: &str, file: &str) -> MediaAvailable {
    MediaAvailable {
        title: title.to_owned(),
        dir: file.rsplit_once('/').map(|(dir, _)| dir.to_owned()),
        files: vec![ArrivedFile { path: file.to_owned(), ..Default::default() }],
        ..Default::default()
    }
}

/// `arrived`, its folder and files relative to the library at
/// `library_root`, as the media root names them: a library is a folder of
/// the media root, so each is put under the library's own folder.
pub fn in_media_root(library_root: &str, arrived: MediaAvailable) -> MediaAvailable {
    let Some(folder) = std::path::Path::new(library_root).file_name().and_then(|f| f.to_str()) else {
        return arrived;
    };
    let under = |rel: String| format!("{folder}/{rel}");
    MediaAvailable {
        dir: arrived.dir.map(under),
        files: arrived.files.into_iter().map(|f| ArrivedFile { path: under(f.path), ..f }).collect(),
        ..arrived
    }
}

/// Announces that `media_type`'s title `id` arrived, as `arrived` says
/// (relative to the library at `library_root`): `media.available`, by the
/// media root's names ([`in_media_root`]).
pub async fn announce_arrived(library_root: &str, media_type: &str, id: &str, arrived: MediaAvailable) {
    let named = in_media_root(library_root, arrived);
    palantarr_sdk::announce::emit(palantarr_sdk::events::MEDIA_AVAILABLE, media_type, id, &named).await;
}
