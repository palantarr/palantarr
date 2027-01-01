//! For managers' tests.

use palantarr_sdk::{
    BrokerAnswer, BrokerRequest, BrokerResponse, ReleaseScore, ReleaseScoreRequest, ReleaseScores, service,
};

pub use palantarr_file_ops::testing::{Unreadable, rename};

pub mod broken;
pub mod covers;
pub mod ledger;
pub mod missing;
pub mod moving;
pub mod replacing;

/// The stand-in's cutoff.
pub const CUTOFF: &str = "WEB-DL 1080p";

/// A stand-in for the quality plugin's `release.score` (`None` for
/// anything else asked): each release with something to fetch (or here already) accepted,
/// scored by the rank of the quality its name says, and only a better
/// one than what's on hand; the cutoff [`CUTOFF`], met by a quality not
/// known; the profile as
/// named, else `default`.
pub fn quality(asked: &BrokerRequest) -> Option<BrokerResponse> {
    if asked.capability != service::RELEASE_SCORE {
        return None;
    }
    let req: ReleaseScoreRequest = serde_json::from_value(asked.payload.clone()).ok()?;
    let rank = |name: &str| palantarr_titles::quality::parse_quality(name).rank();
    let have = req.have.as_deref().map(rank);
    let scores = req
        .releases
        .iter()
        .map(|r| {
            let file = r.file_quality.as_deref();
            let q = palantarr_titles::quality::parse_quality(file.unwrap_or(&r.release.title));
            let rank = q.rank();
            let refused = match () {
                _ if file.is_none() && r.release.source().is_none() => Some("nothing to fetch"),
                _ if have.is_some_and(|h| rank <= h) => Some("not better"),
                _ => None,
            };
            ReleaseScore {
                accepted: refused.is_none(),
                score: if refused.is_some() { 0 } else { rank as i32 },
                quality: q.label(),
                reasons: vec![refused.unwrap_or("the stand-in").into()],
            }
        })
        .collect();
    let answer = ReleaseScores {
        profile: req.profile.or(req.fallback).unwrap_or_else(|| "default".into()),
        // As the plugin: a quality not known isn't known to be below it.
        cutoff_met: req
            .have
            .as_deref()
            .filter(|h| palantarr_titles::quality::parse_quality(h).named().is_some())
            .is_none_or(|h| rank(h) >= rank(CUTOFF)),
        scores,
    };
    let payload = serde_json::to_value(answer).ok()?;
    Some(BrokerResponse { answers: vec![BrokerAnswer { plugin: "quality".into(), payload }], failures: vec![] })
}

/// A stand-in for the Inbox's `download.review` (`None` for anything
/// else asked): each file asked about held (one taken back
/// isn't), and kept in `kept`.
pub fn review(
    asked: &BrokerRequest,
    kept: &std::sync::Mutex<Vec<palantarr_sdk::DownloadReview>>,
) -> Option<BrokerResponse> {
    if asked.capability != service::DOWNLOAD_REVIEW {
        return None;
    }
    let review: palantarr_sdk::DownloadReview = serde_json::from_value(asked.payload.clone()).ok()?;
    let payload = serde_json::json!(palantarr_sdk::ReviewHeld { held: !review.withdrawn });
    kept.lock().ok()?.push(review);
    Some(BrokerResponse { answers: vec![BrokerAnswer { plugin: "inbox".into(), payload }], failures: vec![] })
}

/// A one-thread runtime, and a count of the threads it has started for
/// blocking work ([`crate::blocking`]): none until work is sent off it.
pub fn counting_blocking() -> (tokio::runtime::Runtime, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    let started = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = started.clone();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .on_thread_start(move || {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        })
        .build()
        .expect("a runtime");
    (rt, started)
}

/// The version of each of the store's `T`s, by key.
pub async fn versions<T: crate::Keyed>() -> std::collections::BTreeMap<String, i64> {
    let store = crate::served().expect("registered").store();
    let docs = store.list_all::<serde_json::Value>(T::COLLECTION, "", None).await.expect("listed");
    docs.into_iter().map(|d| (d.key, d.version)).collect()
}

/// What [`reviewing`]'s reviewer was handed.
pub type Reviewed = std::sync::Arc<std::sync::Mutex<Vec<palantarr_sdk::DownloadReview>>>;

/// A fake server whose broker answers as [`quality`] and [`review`] do,
/// and anything else with nothing; what it was handed for review.
pub async fn reviewing() -> (palantarr_sdk::testing::FakeServer, Reviewed) {
    let server = palantarr_sdk::testing::FakeServer::start().await;
    let reviewed = Reviewed::default();
    let seen = reviewed.clone();
    server.answer_broker(move |asked| Ok(quality(asked).or_else(|| review(asked, &seen)).unwrap_or_default()));
    (server, reviewed)
}

/// Runs `task` as a plugin of a fake server whose broker answers only
/// as [`quality`] does.
pub async fn with_quality<F: std::future::Future>(task: F) -> F::Output {
    let server = palantarr_sdk::testing::FakeServer::start().await;
    server.answer_broker(|asked| match asked.capability.as_str() {
        // No plugin says what files are: a scan goes on without.
        service::FILE_TAGS => Ok(BrokerResponse::default()),
        other => quality(asked).ok_or_else(|| format!("{other} isn't faked")),
    });
    server.within(task).await
}

/// Asserts `server` heard a title arrive, and that each `media.available`
/// it heard names a folder and files that are there under the media root
/// holding `library` (a manager's library folder): where a sidecar is
/// written beside them.
pub fn assert_arrivals_in_media_root(server: &palantarr_sdk::testing::FakeServer, library: &std::path::Path) {
    use palantarr_sdk::events::{MEDIA_AVAILABLE, MediaAvailable};
    let root = library.parent().expect("a library is a folder of the media root");
    let arrivals: Vec<MediaAvailable> = server
        .events()
        .into_iter()
        .filter(|e| e.kind == MEDIA_AVAILABLE)
        .map(|e| serde_json::from_value(e.payload).expect("a media.available payload"))
        .collect();
    assert!(!arrivals.is_empty(), "no title announced");
    for arrived in arrivals {
        if let Some(dir) = &arrived.dir {
            assert!(root.join(dir).is_dir(), "{dir} is no folder under {}", root.display());
        }
        for file in &arrived.files {
            assert!(root.join(&file.path).is_file(), "{} is no file under {}", file.path, root.display());
        }
    }
}

/// A host whose broker answers every call with `answer` (a
/// [`BrokerResponse`]'s JSON), or fails, `broker down`, without one.
pub async fn broker_answering(answer: Option<serde_json::Value>) -> palantarr_sdk::runtime::Host {
    let server = palantarr_sdk::testing::FakeServer::start().await;
    server.answer_broker(move |_| match &answer {
        Some(a) => serde_json::from_value(a.clone()).map_err(|e| format!("not a broker answer: {e}")),
        None => Err("broker down".into()),
    });
    server.host()
}

/// What [`indexer_and_client`] was handed, in order.
pub type Kept = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

/// Has `server`'s broker answer as [`quality`] does, `indexer.search`
/// with `results` (keeping each query), `download.submit` taking anything
/// (keeping each name), then as `more` does; anything else with nothing.
/// The queries, and the names.
pub fn indexer_and_client(
    server: &palantarr_sdk::testing::FakeServer,
    results: serde_json::Value,
    more: impl Fn(&BrokerRequest) -> Option<serde_json::Value> + Send + Sync + 'static,
) -> (Kept, Kept) {
    let (asked, submitted) = (Kept::default(), Kept::default());
    let (queries, names) = (asked.clone(), submitted.clone());
    let keep = |kept: &Kept, req: &BrokerRequest, field: &str| {
        let said = req.payload[field].as_str().unwrap_or_default().to_owned();
        kept.lock().expect("the kept list").push(said);
    };
    server.answer_broker(move |req| {
        if let Some(q) = quality(req) {
            return Ok(q);
        }
        let payload = match req.capability.as_str() {
            "indexer.search" => {
                keep(&queries, req, "query");
                serde_json::json!({ "results": results.clone() })
            }
            "download.submit" => {
                keep(&names, req, "name");
                serde_json::json!({ "id": "taken" })
            }
            _ => match more(req) {
                Some(payload) => payload,
                None => return Ok(BrokerResponse::default()),
            },
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "p".into(), payload }], failures: vec![] })
    });
    (asked, submitted)
}

/// A torrent release named `title`, for [`indexer_and_client`]'s results.
pub fn release(title: &str) -> serde_json::Value {
    let url = format!("https://idx.example.com/{title}");
    serde_json::json!({ "title": title, "download_url": url, "protocol": "torrent", "size_bytes": 1 })
}

/// A grab corpus's case: a wanted title (`W`) and a release's name, with
/// the catalogue ids its indexer gives it; and whether it's grabbed.
#[derive(serde::Deserialize)]
pub struct GrabCase<W = Wanted> {
    pub name: String,
    pub wanted: W,
    pub release: String,
    #[serde(default)]
    pub release_ids: std::collections::BTreeMap<String, String>,
    pub grabbed: bool,
}

/// A grab case's wanted title.
#[derive(serde::Deserialize)]
pub struct Wanted {
    pub title: String,
    pub year: Option<i32>,
    /// Its other names, as its catalogue gives them.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Its catalogue ids.
    #[serde(default)]
    pub external_ids: std::collections::BTreeMap<String, String>,
}

/// Holds `grabs` (whether a wanted title grabs a release, its name and its
/// indexer's ids) to the grab corpus `json`: the cases it gets wrong, named
/// in the panic.
pub fn hold_grab_corpus<W: serde::de::DeserializeOwned>(
    json: &str,
    mut grabs: impl FnMut(W, palantarr_sdk::Release) -> bool,
) {
    let cases: Vec<GrabCase<W>> = serde_json::from_str(json).expect("a grab corpus");
    let wrong: Vec<String> = cases
        .into_iter()
        .filter_map(|c| {
            let release =
                palantarr_sdk::Release { title: c.release, external_ids: c.release_ids, ..Default::default() };
            (grabs(c.wanted, release) != c.grabbed).then_some(c.name)
        })
        .collect();
    assert!(wrong.is_empty(), "grab corpus cases failed: {wrong:?}");
}

/// Moves `files` of the library at `library_root` to `recycle_dir`, whoever
/// holds them: what [`Collection::recycle`](crate::Collection::recycle) does
/// once no other title does.
pub async fn recycle(
    library_root: &str,
    recycle_dir: &str,
    files: &[String],
) -> Result<Vec<String>, palantarr_sdk::runtime::PluginError> {
    crate::files::recycle(library_root, recycle_dir, files).await
}
