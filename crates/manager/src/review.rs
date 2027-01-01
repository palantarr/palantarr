//! Files a person reviews: an import doubted, a scan's file held.

use palantarr_sdk::{BrokerRequest, runtime::PluginError, service};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    Asking, Collection, Doubt, History, Keyed, OnDisk,
    identify::{identified, on_disk},
    path, served,
};

/// A file a library scan handed to a person ([`scan_files`]), as it was
/// then: not asked about again while it waits unchanged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
    /// [`path::id`] of its path.
    pub id: String,
    pub path: String,
    pub size_bytes: Option<u64>,
    /// Not asked about any more ([`take_back`]), but whoever reviews it
    /// couldn't be told yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub taking_back: bool,
}

impl Waiting {
    /// `file`, as it is now.
    async fn now(file: &std::path::Path) -> Self {
        let path = file.to_string_lossy().into_owned();
        Waiting { id: path::id(&path), path, size_bytes: crate::sized(file).await, taking_back: false }
    }
}

impl Keyed for Waiting {
    const COLLECTION: &'static str = "waiting";
    fn key(&self) -> &str {
        &self.id
    }
}

/// What a library scan makes of one of its files ([`scan_files`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Scan {
    /// Not asked about: one it keeps already.
    Kept,
    /// New: its best candidate, if anything named it.
    New(Option<palantarr_sdk::Candidate>),
    /// New, and waiting for a person: not recorded.
    Held,
}

/// Whether `file`, being imported by `importer` as `asked` (the title
/// its history names `title`) and `doubted`, waits for a person: handed to
/// whoever reviews imports ([`service::DOWNLOAD_REVIEW`]), with `asked` among its candidates
/// to confirm. Not when it isn't doubted, or nobody takes it: then it's
/// imported, its doubts reported.
pub async fn held(
    importer: &str,
    title: &str,
    asked: palantarr_sdk::Candidate,
    file: &std::path::Path,
    doubted: &Doubt,
    history: &History,
) -> bool {
    let Some(asks) = doubted.doubted() else { return false };
    let mut candidates = doubted.candidates.clone();
    let is_asked = |c: &palantarr_sdk::Candidate| {
        palantarr_titles::same_title(&c.title, &asked.title)
            && (c.year.is_none() || asked.year.is_none() || c.year == asked.year)
    };
    if !candidates.iter().any(is_asked) {
        candidates.push(palantarr_sdk::Candidate { confidence: doubted.sure, ..asked });
    }
    ask_person(importer, title, file, candidates, &asks, history).await
}

/// What `file`, being imported by `importer` as `asked` (the title its
/// history names `title`), disagrees with: weighed by `name`, the
/// manager's identify, as [`doubts`](crate::doubts) does. None when it's
/// doubted and, `may_hold` (no person's pick settled it), waits for a
/// person ([`held`]).
pub async fn weigh_import(
    importer: &str,
    title: &str,
    asked: palantarr_sdk::Candidate,
    file: &std::path::Path,
    may_hold: bool,
    history: &History,
    name: impl FnMut(&palantarr_sdk::IdentifyItem) -> Option<palantarr_sdk::Candidate>,
) -> Option<Vec<palantarr_sdk::Evidence>> {
    let doubt = Doubt::of_import(&asked, file, None, name).await;
    doubt.weighed(importer, title, asked, file, may_hold, history).await
}

impl Doubt {
    /// What `file`, being imported as `asked`, says of it: weighed from
    /// the candidates `found` for it already, else identified by `name`
    /// (the manager's identify), as [`doubts`](crate::doubts) does.
    pub async fn of_import(
        asked: &palantarr_sdk::Candidate,
        file: &std::path::Path,
        found: Option<Vec<palantarr_sdk::Candidate>>,
        name: impl FnMut(&palantarr_sdk::IdentifyItem) -> Option<palantarr_sdk::Candidate>,
    ) -> Self {
        if let Some(found) = found {
            return Doubt::of(asked, found);
        }
        let files = [(file.to_path_buf(), asked.external_ids.clone())];
        // told: a doubt for the one file, always: nothing here fails.
        crate::doubts(asked, &files, name).await.pop().unwrap_or_default()
    }

    /// [`weigh_import`] with this its doubt ([`Doubt::of_import`]).
    pub async fn weighed(
        self,
        importer: &str,
        title: &str,
        asked: palantarr_sdk::Candidate,
        file: &std::path::Path,
        may_hold: bool,
        history: &History,
    ) -> Option<Vec<palantarr_sdk::Evidence>> {
        if may_hold && held(importer, title, asked, file, &self, history).await {
            return None;
        }
        Some(self.said)
    }
}

/// An import that may not wait for a person ([`weigh_import`] not
/// `may_hold`): what it imported; one that waited anyway, an error.
pub fn unheld<T>(imported: Option<T>) -> Result<T, PluginError> {
    imported.ok_or_else(|| PluginError::Upstream("held for a person".into()))
}

/// Whether `file`, which `importer` won't file by itself (the title its
/// history names `title`), waits for a person: handed to whoever reviews
/// imports ([`service::DOWNLOAD_REVIEW`]) with what it may be (`candidates`, best first) and
/// why they're asked (`asks`). Not when nobody takes it.
pub async fn ask_person(
    importer: &str,
    title: &str,
    file: &std::path::Path,
    candidates: Vec<palantarr_sdk::Candidate>,
    asks: &str,
    history: &History,
) -> bool {
    let Ok(host) = served() else { return false };
    let review = palantarr_sdk::DownloadReview {
        importer: importer.into(),
        path: file.to_string_lossy().into_owned(),
        size_bytes: crate::sized(file).await,
        candidates,
        asks: asks.into(),
        withdrawn: false,
    };
    let asked = BrokerRequest::new(service::DOWNLOAD_REVIEW).payload(json!(review));
    let held = host.call_capability(&asked).await.is_ok_and(|resp| {
        resp.answers
            .iter()
            .any(|a| serde_json::from_value::<palantarr_sdk::ReviewHeld>(a.payload.clone()).is_ok_and(|h| h.held))
    });
    if held {
        // A scan finds it again: said once.
        history.once("held", title, format!("Waiting for a person: {asks}")).await;
    }
    held
}

/// [`ask_person`] about a library's `file`, remembered as a scan's are
/// ([`scan_files`]): it isn't asked about again while it waits unchanged.
pub async fn wait_for_person(
    importer: &str,
    title: &str,
    file: &std::path::Path,
    candidates: Vec<palantarr_sdk::Candidate>,
    asks: &str,
    history: &History,
) -> Result<bool, PluginError> {
    let waits = ask_person(importer, title, file, candidates, asks, history).await;
    if waits {
        Collection::<Waiting>::default().put(&Waiting::now(file).await).await?;
    }
    Ok(waits)
}

/// Takes back what `importer`'s scans asked a person ([`scan_files`]) about
/// `files`, found since to be nothing to ask about: whoever reviews imports
/// lets each go, unless the person acted on it. One they couldn't be told
/// of is among `failures`, and told on the next scan. Before the scan's
/// own [`scan_files`], which forgets what it isn't given.
pub async fn take_back(
    importer: &str,
    files: &std::collections::HashSet<std::path::PathBuf>,
    failures: &mut Vec<String>,
) -> Result<(), PluginError> {
    let waiting = Collection::<Waiting>::default();
    for mut w in waiting.list().await? {
        let taking_back = files.contains(std::path::Path::new(&w.path));
        if taking_back {
            let Err(e) = withdraw(importer, &w.path).await else {
                tracing::info!(file = w.path, "no longer waiting for a person");
                waiting.delete(&w.id).await?;
                continue;
            };
            failures.push(format!("{} couldn't be taken back from who reviews it: {e}", w.path));
        }
        if w.taking_back != taking_back {
            w.taking_back = taking_back;
            waiting.put(&w).await?;
        }
    }
    Ok(())
}

/// Tells whoever reviews imports that `importer` asks no more about the
/// file at `path`. Nobody there to tell is no failure.
async fn withdraw(importer: &str, path: &str) -> Result<(), PluginError> {
    let review = palantarr_sdk::DownloadReview {
        importer: importer.into(),
        path: path.into(),
        withdrawn: true,
        ..Default::default()
    };
    let asked = BrokerRequest::new(service::DOWNLOAD_REVIEW).payload(json!(review));
    let resp = served()?.call_capability(&asked).await.map_err(PluginError::upstream)?;
    match resp.failures.first() {
        Some(failed) if resp.answers.is_empty() => Err(PluginError::Upstream(failed.to_string())),
        _ => Ok(()),
    }
}

/// What a manager needs to hand a doubted import to a person ([`held`]).
pub fn review_need() -> palantarr_sdk::NeededCapability {
    palantarr_sdk::NeededCapability::new(service::DOWNLOAD_REVIEW)
        .mode(palantarr_sdk::DispatchMode::One)
        .reason("Hand an import it doubts to a person, to confirm or pick what it is")
}

/// A library scan's `files` (`None`, one it keeps already), the new ones
/// identified together as [`identify_files`](crate::identify_files) does,
/// the catalogue asked as the scan's `asking` asks it. One that reads as
/// another title than its name's (`name`'s candidate), or as that below
/// [`assist::ASK_BELOW`](crate::assist::ASK_BELOW), is handed to a person where it is ([`held`]), as
/// `importer`'s, and remembered: while it waits unchanged (its size) it
/// isn't identified or asked about again. With nobody to take it, it's new
/// like any other. One the catalogue couldn't be asked about is new as far
/// as it was identified, asked of no person: kept without the catalogue's
/// ids, it's identified again on a later scan
/// ([`identify_kept`](crate::identify_kept)). What failed of the hints
/// asked is among its `failures`.
pub async fn scan_files(
    importer: &str,
    media_type: &str,
    files: &[Option<OnDisk>],
    history: &History,
    mut name: impl FnMut(&palantarr_sdk::IdentifyItem) -> Option<palantarr_sdk::Candidate>,
    asking: &mut Asking,
    failures: &mut Vec<String>,
) -> Result<Vec<Scan>, PluginError> {
    let waiting = Collection::<Waiting>::default();
    let mut was: std::collections::HashMap<String, Waiting> =
        waiting.list().await?.into_iter().map(|w| (w.id.clone(), w)).collect();
    let mut found: Vec<Scan> = files.iter().map(|f| if f.is_some() { Scan::New(None) } else { Scan::Kept }).collect();
    let mut asked = vec![];
    for (n, f) in files.iter().enumerate() {
        let Some(file) = f else { continue };
        match was.remove(&path::id(&file.0.to_string_lossy())) {
            Some(w) if w.size_bytes == crate::sized(&file.0).await => found[n] = Scan::Held,
            _ => asked.push((n, file)),
        }
    }
    // Those gone, changed or kept since.
    for gone in was.into_values().filter(|w| !w.taking_back) {
        waiting.delete(&gone.id).await?;
    }
    let mut by_name = std::collections::HashMap::new();
    let items = on_disk(media_type, asked.into_iter()).await;
    let answered = identified(
        &items,
        |item| {
            let c = name(item);
            if let Some(c) = &c {
                by_name.insert(item.key.clone(), c.clone());
            }
            c
        },
        asking,
    )
    .await;
    failures.extend(answered.failures);
    for (i, waits) in answered.items.into_iter().zip(answered.waiting) {
        let Some(n) = i.key.parse::<usize>().ok().filter(|n| *n < files.len()) else { continue };
        let Some((p, _)) = &files[n] else { continue };
        let Some(own) = by_name.remove(&i.key) else { continue };
        if waits {
            found[n] = Scan::New(i.candidates.into_iter().next());
            continue;
        }
        let doubt = Doubt::of(&own, i.candidates);
        let title = own.title.clone();
        if held(importer, &title, own, p, &doubt, history).await {
            waiting.put(&Waiting::now(p).await).await?;
            found[n] = Scan::Held;
        } else {
            found[n] = Scan::New(doubt.candidates.into_iter().next());
        }
    }
    Ok(found)
}
