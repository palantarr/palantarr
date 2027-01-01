//! palantarr-plugin-inbox: files whose media type nothing knows (an
//! unsorted drop folder, an old library), identified blindly and imported
//! by the manager of their type. Each file is asked of the identifiers
//! that read its kind (`identify`, tagged by extension; a file's kind the
//! format `file.tags` says it is, else its extension), their candidates
//! ranked together ([`choose`]); one that settles it may be imported on
//! its own, the rest wait for a person to confirm or pick one, handed to
//! the manager that named it (`download.import`). A manager hands over a
//! download it doubts (`download.review`) to wait here the same way. When
//! none is right, a person searches a catalogue (`catalogue.search`) of a
//! type something imports, and their pick goes to whatever imports it.
//! What the identifiers leave unsettled across types is put to the
//! assistant (`llm`, [`assist`]), which may only choose among them.

pub mod assist;
pub mod choose;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use choose::Offered;
use chrono::Utc;
use palantarr_manager::{Collection, Keyed, file_tags};
use palantarr_sdk::{
    AppRequest, BrokerRequest, Candidate, CatalogueSearchRequest, CatalogueTitle, DispatchMode, Doc, DocFilter,
    DocQuery, Download, DownloadImported, DownloadReview, Evidence, IdentifyCase, IdentifyClaim, IdentifyItem,
    IdentifyRequest, ImageSize, JobOutcome, Manifest, MediaType, NeededCapability, OfferedCapability, ReviewHeld,
    ScheduledJob, Section, Setting, SettingKind, StoreIndex, Ui, View, answering, http,
    runtime::{self, Host, ImageResponse, Plugin, PluginError, UiFile},
    service,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const ID: &str = "inbox";
/// Titles a catalogue search lists.
const FOUND: usize = 20;
/// Where it looks when no folder is set.
pub const DEFAULT_FOLDER: &str = "/media/inbox";
/// How long the folder may take to answer before it isn't read.
const ANSWERED_IN: Duration = Duration::from_secs(5);
/// How many folders deep it reads.
const DEPTH: usize = 4;
/// Files asked about in one `identify` call.
const BATCH: usize = 100;
/// The permission its screen and calls need: it places files in libraries.
const MANAGE: &str = "manage_plugins";
const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M5 5h14l2 8v6H3v-6z'/%3E%3Cpath d='M3 13h5l1.5 3h5l1.5-3h5'/%3E%3C/svg%3E";

/// Where a file in the inbox stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Identified, not imported.
    #[default]
    Waiting,
    Imported,
    /// A person said to leave it.
    Ignored,
}

/// A file in the inbox, and what it may be.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InboxFile {
    /// Stable for its path.
    pub id: String,
    pub path: String,
    /// Its path under the inbox folder, `/`-separated.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// Every identifier's candidates, best first.
    #[serde(default)]
    pub candidates: Vec<Offered>,
    /// Why a person decides; none when its best candidate settles it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks: Option<String>,
    /// The identifiers of its kind that didn't answer, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unanswered: Vec<String>,
    #[serde(default)]
    pub state: State,
    /// What came of importing it, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// The candidate it was imported as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filed: Option<Offered>,
    /// Handed over by a manager that doubts it ([`service::DOWNLOAD_REVIEW`]), from outside
    /// the inbox folder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// When it was last identified or acted on (RFC 3339).
    pub at: String,
}

impl Keyed for InboxFile {
    const COLLECTION: &'static str = "files";
    fn key(&self) -> &str {
        &self.id
    }
}

impl InboxFile {
    fn found(root: &Path, path: &Path) -> Self {
        let full = path.to_string_lossy().into_owned();
        let name = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        InboxFile {
            id: palantarr_manager::path::id(&full),
            path: full,
            name,
            // told: as it's identified: `identify` reads it too.
            size_bytes: std::fs::metadata(path).ok().map(|m| m.len()),
            at: Utc::now().to_rfc3339(),
            ..Default::default()
        }
    }

    /// As `identify` is asked about it: no media type, its path to read.
    fn asked(&self) -> IdentifyItem {
        let name = Path::new(&self.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        IdentifyItem {
            key: self.id.clone(),
            name,
            path: Some(self.path.clone()),
            size_bytes: self.size_bytes,
            ..Default::default()
        }
    }

    /// A confirmed import as a corpus case: what's known of the file (its
    /// path under the inbox), and what it was filed as.
    fn case(&self) -> Option<IdentifyCase> {
        let filed = &self.filed.as_ref()?.candidate;
        let name = self.name.rsplit('/').next().unwrap_or(&self.name).to_owned();
        Some(IdentifyCase {
            case: format!("imported by a person: {}", self.name),
            facts: IdentifyItem { key: "1".into(), name, path: Some(self.name.clone()), ..Default::default() },
            claim: Some(IdentifyClaim {
                media_type: filed.media_type.clone(),
                title: filed.title.clone(),
                year: filed.year,
                external_ids: filed.external_ids.clone(),
                parts: filed.parts.clone(),
                min_confidence: 0,
            }),
        })
    }
}

/// Its settings, as they are now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// The folder read, as the plugin opens it.
    pub folder: String,
    /// Import what settles itself without asking.
    pub import_settled: bool,
}

impl Config {
    pub fn now() -> Self {
        let s = runtime::settings();
        let folder = s.text("folder").unwrap_or(DEFAULT_FOLDER);
        Config {
            folder: palantarr_sdk::local_path(folder).to_string_lossy().into_owned(),
            import_settled: s.bool("importSettled").unwrap_or(false),
        }
    }
}

/// A catalogue's title, and the catalogue that has it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub plugin: String,
    #[serde(flatten)]
    pub title: CatalogueTitle,
}

/// What a catalogue search found: none, and why, when no catalogue of
/// the type answered.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Searched {
    pub items: Vec<Found>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The catalogues that didn't answer, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unanswered: Vec<String>,
}

/// What a scan did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scanned {
    /// Files new to it (or changed) that something identifies.
    pub identified: usize,
    /// Of them, imported on their own.
    pub imported: usize,
    /// Waiting for a person.
    pub waiting: usize,
}

impl Scanned {
    pub fn said(&self) -> String {
        format!(
            "{} file(s) identified, {} imported; {} waiting for a person.",
            self.identified, self.imported, self.waiting
        )
    }
}

#[derive(Clone, Default)]
pub struct Inbox {
    pub files: Collection<InboxFile>,
}

impl Inbox {
    /// [`Self::scan_with`] what's set, on a thread of its own: a folder that
    /// hangs holds up nothing else, and one known not to answer isn't read.
    async fn scan_apart(&self) -> Result<Scanned, PluginError> {
        let (inbox, cfg) = (self.clone(), Config::now());
        answering::answers(Path::new(&cfg.folder), ANSWERED_IN).await.map_err(PluginError::upstream)?;
        answering::apart(async move { inbox.scan_with(&cfg).await }).await
    }

    /// Reads `cfg.folder`: each file it hasn't identified (new, changed,
    /// or unanswered before) asked of the identifiers of its kind, many at
    /// a call, and kept with their candidates; a file no identifier reads
    /// is left alone. With `import_settled`, a file its best candidate
    /// settles is imported. What's gone from the folder is forgotten.
    pub async fn scan_with(&self, cfg: &Config) -> Result<Scanned, PluginError> {
        let host = palantarr_manager::served()?;
        let root = PathBuf::from(&cfg.folder);
        // Walked, and each file's size read, on a blocking thread.
        let on_disk = palantarr_sdk::runtime::blocking(move || {
            let files = palantarr_file_ops::files_under(&root, DEPTH);
            files.into_iter().map(|path| (InboxFile::found(&root, &path), path)).collect::<Vec<_>>()
        })
        .await
        .map_err(|e| PluginError::Upstream(format!("couldn't read the folder: {e}")))?;
        let mut kept: HashMap<String, InboxFile> =
            self.files.list().await?.into_iter().map(|f| (f.path.clone(), f)).collect();
        let mut new = vec![];
        for (found, path) in on_disk {
            let known = kept.remove(&found.path);
            let settled = known.as_ref().is_some_and(|k| {
                k.state != State::Waiting || (k.size_bytes == found.size_bytes && k.unanswered.is_empty())
            });
            if !settled {
                new.push((found, path));
            }
        }
        let (new, paths): (Vec<_>, Vec<_>) = new.into_iter().unzip();
        let mut by_kind: BTreeMap<Option<String>, Vec<InboxFile>> = BTreeMap::new();
        for (found, kind) in new.into_iter().zip(file_tags::formats(&paths).await) {
            by_kind.entry(kind).or_default().push(found);
        }
        // A held file lives outside the folder: gone when it's gone.
        for gone in kept.into_values().filter(|k| !k.held || !Path::new(&k.path).exists()) {
            self.files.delete(&gone.id).await?;
        }
        let mut scanned = Scanned::default();
        for (kind, files) in by_kind {
            for batch in files.chunks(BATCH) {
                for mut f in self.identified(&host, kind.as_deref(), batch).await? {
                    scanned.identified += 1;
                    if cfg.import_settled && f.asks.is_none() {
                        self.import_as(&host, &mut f, 0).await?;
                    } else {
                        self.files.put(&f).await?;
                    }
                    match f.state {
                        State::Imported => scanned.imported += 1,
                        _ => scanned.waiting += 1,
                    }
                }
            }
        }
        Ok(scanned)
    }

    /// `files`, all of `kind`, as the identifiers reading it answer, the
    /// assistant choosing among what they leave unsettled; none when
    /// nothing reads it.
    async fn identified(
        &self,
        host: &Host,
        kind: Option<&str>,
        files: &[InboxFile],
    ) -> Result<Vec<InboxFile>, PluginError> {
        let asked = BrokerRequest::new(service::IDENTIFY)
            .tag(kind)
            .payload(json!(IdentifyRequest { items: files.iter().map(InboxFile::asked).collect() }));
        let resp = host.call_capability(&asked).await.map_err(|e| PluginError::Upstream(e.to_string()))?;
        if resp.answers.is_empty() && resp.failures.is_empty() {
            return Ok(vec![]);
        }
        // An answer that isn't one is as unanswered as a failure.
        let unreadable = resp.answers.iter().filter_map(|a| {
            let e = serde_json::from_value::<palantarr_sdk::Identified>(a.payload.clone()).err()?;
            Some(format!("{}: unreadable answer: {e}", a.plugin))
        });
        let unanswered: Vec<String> = resp.failures.iter().map(ToString::to_string).chain(unreadable).collect();
        let mut identified: Vec<InboxFile> = files
            .iter()
            .map(|f| {
                let candidates = choose::ranked(&resp.answers, &f.id);
                let asks = match choose::asks(&candidates) {
                    Some(_) if candidates.is_empty() && !unanswered.is_empty() => Some("no identifier answered".into()),
                    asks => asks,
                };
                InboxFile { candidates, asks, unanswered: unanswered.clone(), ..f.clone() }
            })
            .collect();
        assist::assisted(host, &mut identified).await;
        Ok(identified)
    }

    /// Holds the file a manager doubts (`asked`) for a person, with its
    /// candidates; one a person already settled stays as they said.
    /// Either way the manager leaves it be. One the manager takes back goes
    /// ([`Self::taken_back`]).
    pub async fn review(&self, asked: DownloadReview) -> Result<ReviewHeld, PluginError> {
        let id = palantarr_manager::path::id(&asked.path);
        if asked.withdrawn {
            self.taken_back(&id, &asked.importer).await?;
            return Ok(ReviewHeld { held: false });
        }
        if self.files.get(&id).await?.is_some_and(|f| f.state != State::Waiting) {
            return Ok(ReviewHeld { held: true });
        }
        let name =
            Path::new(&asked.path).file_name().map_or_else(|| asked.path.clone(), |n| n.to_string_lossy().into_owned());
        let mut candidates: Vec<Offered> = asked
            .candidates
            .into_iter()
            .map(|candidate| Offered { plugin: asked.importer.clone(), candidate })
            .collect();
        candidates.sort_by_key(|o| std::cmp::Reverse(o.candidate.confidence));
        let f = InboxFile {
            id,
            path: asked.path,
            name,
            size_bytes: asked.size_bytes,
            candidates,
            asks: Some(asked.asks),
            held: true,
            at: Utc::now().to_rfc3339(),
            ..Default::default()
        };
        self.files.put(&f).await?;
        Ok(ReviewHeld { held: true })
    }

    /// Forgets file `id`, which `importer` handed over and asks no more
    /// about, unless a person has acted on it.
    async fn taken_back(&self, id: &str, importer: &str) -> Result<(), PluginError> {
        let Some(f) = self.files.get(id).await? else { return Ok(()) };
        let untouched = f.held && f.state == State::Waiting && f.outcome.is_none();
        if untouched && f.candidates.first().is_some_and(|o| o.plugin == importer) {
            self.files.delete(id).await?;
        }
        Ok(())
    }

    /// The files waiting for a person, by name.
    pub async fn waiting(&self) -> Result<Vec<InboxFile>, PluginError> {
        self.files.query(&DocQuery::default().and(DocFilter::eq("state", "waiting")).by("name")).await
    }

    /// Imports file `id` as its candidate `choice` (its best, when none),
    /// through the plugin that named it.
    pub async fn import(&self, id: &str, choice: Option<usize>) -> Result<InboxFile, PluginError> {
        let mut f = self.file(id).await?;
        if f.state == State::Imported {
            return Err(PluginError::BadRequest(format!("{} is imported already", f.name)));
        }
        self.import_as(&palantarr_manager::served()?, &mut f, choice.unwrap_or(0)).await?;
        Ok(f)
    }

    /// Imports file `id` as `picked` (a catalogue's title a person chose),
    /// through whatever imports its media type.
    pub async fn import_picked(&self, id: &str, picked: Candidate) -> Result<InboxFile, PluginError> {
        let mut f = self.file(id).await?;
        if f.state == State::Imported {
            return Err(PluginError::BadRequest(format!("{} is imported already", f.name)));
        }
        let candidate = Candidate {
            confidence: 100,
            evidence: vec![Evidence {
                signal: "person".into(),
                detail: "picked from a catalogue".into(),
                agrees: true,
            }],
            ..picked
        };
        self.hand_over(&palantarr_manager::served()?, &mut f, None, candidate).await?;
        Ok(f)
    }

    /// Hands `f` to the plugin that named its candidate `n`, as a finished
    /// download identified as that candidate, and keeps what came of it.
    async fn import_as(&self, host: &Host, f: &mut InboxFile, n: usize) -> Result<(), PluginError> {
        let Some(offered) = f.candidates.get(n).cloned() else {
            return Err(PluginError::BadRequest(format!("{} has no candidate {n}", f.name)));
        };
        self.hand_over(host, f, Some(offered.plugin), offered.candidate).await
    }

    /// Hands `f` to `plugin` (whatever imports its type, when none), as a
    /// finished download identified as `candidate`, and keeps what came
    /// of it.
    async fn hand_over(
        &self,
        host: &Host,
        f: &mut InboxFile,
        plugin: Option<String>,
        candidate: Candidate,
    ) -> Result<(), PluginError> {
        let media_type = candidate.media_type.clone();
        let handed = Download {
            id: f.id.clone(),
            title: f.name.clone(),
            status: "completed".into(),
            progress: 100.0,
            media_type: Some(media_type.clone()),
            path: Some(f.path.clone()),
            size_bytes: f.size_bytes,
            identified: Some(candidate.clone()),
            ..Default::default()
        };
        let asked = BrokerRequest::new(service::DOWNLOAD_IMPORT)
            .plugin(plugin.clone())
            .media_type(&media_type)
            .payload(json!(handed));
        let resp = host.call_capability(&asked).await.map_err(|e| PluginError::Upstream(e.to_string()))?;
        f.outcome = Some(match (resp.answers.first(), resp.failures.first()) {
            (Some(a), _) => {
                let filed = serde_json::from_value::<DownloadImported>(a.payload.clone());
                let title = filed.map_or_else(|_| candidate.title.clone(), |d| d.title);
                f.state = State::Imported;
                f.filed = Some(Offered { plugin: a.plugin.clone(), candidate });
                format!("imported by {} as {title}", a.plugin)
            }
            (None, Some(failed)) => format!("not imported: {}", failed.error),
            (None, None) => match plugin {
                Some(plugin) => format!("not imported: {plugin} doesn't import {media_type}"),
                None => format!("not imported: nothing imports {media_type}"),
            },
        });
        f.at = Utc::now().to_rfc3339();
        self.files.put(f).await
    }

    /// The media types something imports (`download.import`), as the
    /// server names them: what a person may say a file is.
    pub async fn importable(&self) -> Result<Vec<MediaType>, PluginError> {
        let host = palantarr_manager::served()?;
        let types = host.media_types().await.map_err(PluginError::upstream)?;
        // Each type's importers, asked at once.
        let importers = futures::future::try_join_all(
            types.iter().map(|t| host.providers(service::DOWNLOAD_IMPORT, Some(&t.media_type.id))),
        )
        .await
        .map_err(PluginError::upstream)?;
        Ok(types.into_iter().zip(importers).filter(|(_, by)| !by.is_empty()).map(|(t, _)| t.media_type).collect())
    }

    /// The titles called `query` the catalogues of `media_type` have
    /// (`catalogue.search`). None answering, or the call refused, is no
    /// titles and the reason, not a failure.
    pub async fn search(&self, media_type: &str, query: &str) -> Result<Searched, PluginError> {
        let host = palantarr_manager::served()?;
        let asked = BrokerRequest::new(service::CATALOGUE_SEARCH).media_type(media_type).payload(json!(
            CatalogueSearchRequest {
                query: query.trim().into(),
                media_type: Some(media_type.into()),
                limit: Some(FOUND),
            }
        ));
        let resp = match host.call_capability(&asked).await {
            Ok(resp) => resp,
            Err(e) => return Ok(Searched { reason: Some(e.to_string()), ..Default::default() }),
        };
        let unanswered: Vec<String> = resp.failures.iter().map(ToString::to_string).collect();
        let reason = match (resp.answers.is_empty(), unanswered.is_empty()) {
            (true, true) => Some(format!("no catalogue searches {media_type}")),
            (true, false) => Some(unanswered.join("; ")),
            _ => None,
        };
        let items = palantarr_manager::titles_found(resp, media_type)
            .into_iter()
            .take(FOUND)
            .map(|(plugin, mut title)| {
                title.image = title.image.map(|i| http::served_image(ID, &i));
                Found { plugin, title }
            })
            .collect();
        let unanswered = if reason.is_some() { vec![] } else { unanswered };
        Ok(Searched { items, reason, unanswered })
    }

    /// Leaves file `id` where it is: it's no longer waiting.
    pub async fn ignore(&self, id: &str) -> Result<InboxFile, PluginError> {
        let mut f = self.file(id).await?;
        f.state = State::Ignored;
        f.at = Utc::now().to_rfc3339();
        self.files.put(&f).await?;
        Ok(f)
    }

    /// The imports a person confirmed or picked, as corpus cases.
    pub async fn cases(&self) -> Result<Vec<IdentifyCase>, PluginError> {
        let imported =
            self.files.query(&DocQuery::default().and(DocFilter::eq("state", "imported")).by("name")).await?;
        Ok(imported.iter().filter_map(InboxFile::case).collect())
    }

    async fn file(&self, id: &str) -> Result<InboxFile, PluginError> {
        self.files.get(id).await?.ok_or_else(|| PluginError::BadRequest(format!("no file {id:?} in the inbox")))
    }

    pub fn manifest_for() -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Tools],
            id: ID.into(),
            name: "Inbox".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            views: vec![View {
                id: "inbox".into(),
                label: "Inbox".into(),
                icon: Some(ICON.into()),
                section: Section::Admin,
                order: 20,
                ui: Ui { module: "inbox.js".into(), element: "palantarr-inbox".into() },
                needs: Some(MANAGE.into()),
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            offers: vec![OfferedCapability::new(service::DOWNLOAD_REVIEW)],
            needs: vec![
                NeededCapability::new(service::IDENTIFY)
                    .reason("What the files in the inbox are, asked of the identifiers that read their kind"),
                file_tags::file_tags_need(),
                NeededCapability::new(service::DOWNLOAD_IMPORT)
                    .mode(DispatchMode::One)
                    .reason("Hand a file to the manager of its type, to file in its library"),
                NeededCapability::new(service::CATALOGUE_SEARCH)
                    .reason("Search a catalogue for what a file is, when none of its candidates is"),
                NeededCapability::new(palantarr_sdk::LLM).mode(DispatchMode::One).reason(
                    "Choose among a file's candidates when several types' don't settle it (its name and candidates are sent)",
                ),
            ],
            jobs: vec![ScheduledJob::every("scan", "Scan the inbox", 900).describe(
                "Identify the files new to the inbox folder, and import those that settle themselves if set to.",
            )],
            settings: vec![
                Setting::new("folder", "Inbox folder", SettingKind::Directory).default_value(DEFAULT_FOLDER).describe(
                    "Where files of no known type are put, on the shared media volume, to be identified and imported.",
                ),
                Setting::new("importSettled", "Import what's settled", SettingKind::Bool)
                    .default_value(false)
                    .describe(
                        "Import a file without asking when its best candidate is sure and no other type's comes close.",
                    ),
            ],
            store_indexes: vec![StoreIndex::new(InboxFile::COLLECTION, &["state", "name"])],
            docs: vec![
                Doc::operating(
                    "Inbox",
                    "The Inbox identifies files of no known type and imports them where they belong once you say what they are.",
                ),
                Doc::administering("Inbox", "Blind identification and manual import of an unsorted folder."),
            ],
            media_volume: true,
            ..Default::default()
        }
    }
}

/// The candidate a person picked, from an import call's body.
fn choice(body: Option<&Value>) -> Option<usize> {
    body?.get("candidate")?.as_u64().map(|n| n as usize)
}

/// The catalogue's title a person picked, from an import call's body
/// (`pick`: its media type, title, year, external ids and parts).
fn picked(body: Option<&Value>) -> Result<Option<Candidate>, PluginError> {
    #[derive(Deserialize)]
    struct Pick {
        media_type: String,
        title: String,
        #[serde(default)]
        year: Option<i32>,
        #[serde(default)]
        external_ids: BTreeMap<String, String>,
        #[serde(default)]
        parts: Vec<String>,
    }
    let Some(pick) = body.and_then(|b| b.get("pick")) else {
        return Ok(None);
    };
    let p: Pick = serde_json::from_value(pick.clone()).map_err(|e| PluginError::BadRequest(e.to_string()))?;
    let parts = p.parts.into_iter().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
    Ok(Some(Candidate {
        media_type: p.media_type,
        title: p.title,
        year: p.year,
        external_ids: p.external_ids,
        parts,
        ..Default::default()
    }))
}

/// A catalogue search's media type and words, from its call's body.
fn search_body(body: Option<&Value>) -> Result<(String, String), PluginError> {
    let field = |name: &str| body.and_then(|b| b.get(name)?.as_str()).map(str::trim).unwrap_or_default().to_owned();
    match (field("media_type"), field("query")) {
        (t, q) if t.is_empty() || q.is_empty() => {
            Err(PluginError::BadRequest("a search needs a media_type and a query".into()))
        }
        asked => Ok(asked),
    }
}

#[async_trait]
impl Plugin for Inbox {
    fn manifest(&self) -> Manifest {
        Self::manifest_for()
    }

    async fn app(&self, request: AppRequest) -> Result<Value, PluginError> {
        palantarr_sdk::runtime::require(MANAGE)?;
        let on_file =
            |action: &str| request.path.strip_prefix("files/").and_then(|p| p.strip_suffix(action)).map(str::to_owned);
        let answer = match (request.method.as_str(), request.path.as_str()) {
            ("GET", "files") => json!({ "files": self.waiting().await? }),
            ("GET", "cases") => json!(self.cases().await?),
            ("GET", "types") => json!({ "types": self.importable().await? }),
            ("POST", "scan") => json!(self.scan_apart().await?),
            ("POST", "search") => {
                let (media_type, query) = search_body(request.body.as_ref())?;
                json!(self.search(&media_type, &query).await?)
            }
            ("POST", _) => match (on_file("/import"), on_file("/ignore")) {
                (Some(id), _) => match picked(request.body.as_ref())? {
                    Some(pick) => json!(self.import_picked(&id, pick).await?),
                    None => json!(self.import(&id, choice(request.body.as_ref())).await?),
                },
                (_, Some(id)) => json!(self.ignore(&id).await?),
                _ => return Err(PluginError::Unsupported),
            },
            _ => return Err(PluginError::Unsupported),
        };
        Ok(answer)
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::DOWNLOAD_REVIEW => {
                let asked = serde_json::from_value(payload).map_err(|e| PluginError::BadRequest(e.to_string()))?;
                Ok(json!(self.review(asked).await?))
            }
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        match id {
            "scan" => Ok(JobOutcome::ok(self.scan_apart().await?.said())),
            _ => Err(PluginError::Unsupported),
        }
    }

    /// The covers its catalogue searches hand out: the catalogues' images, relayed.
    async fn image(&self, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        palantarr_manager::catalogue_image(reference, size).await
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "inbox.js").then(|| UiFile::module(include_str!("../ui/inbox.js")))
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Inbox, Inbox::default());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn manifest_validates() {
        let m = Inbox::manifest_for();
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert!(
            m.needs.iter().any(|n| n.capability == "identify" && n.mode == DispatchMode::Merge),
            "every reader asked"
        );
        assert!(m.media_volume);
    }

    #[test]
    fn a_confirmed_import_is_a_case_of_its_path_under_the_inbox() {
        let filed = palantarr_sdk::Candidate {
            media_type: "movie".into(),
            title: "Heat".into(),
            year: Some(1995),
            confidence: 50,
            ..Default::default()
        };
        let f = InboxFile {
            name: "Heat (1995)/heat.mkv".into(),
            filed: Some(Offered { plugin: "films".into(), candidate: filed }),
            ..Default::default()
        };
        let case = f.case().unwrap();
        assert_eq!((case.facts.name.as_str(), case.facts.path.as_deref()), ("heat.mkv", Some("Heat (1995)/heat.mkv")));
        let claim = case.claim.unwrap();
        assert_eq!((claim.media_type.as_str(), claim.title.as_str(), claim.year), ("movie", "Heat", Some(1995)));
        assert!(InboxFile::default().case().is_none());
    }

    #[test]
    fn a_pick_is_the_candidate_named_or_the_best() {
        assert_eq!(choice(Some(&json!({ "candidate": 2 }))), Some(2));
        assert_eq!(choice(Some(&json!({}))), None);
        assert_eq!(choice(None), None);
    }

    #[test]
    fn a_pick_from_a_catalogue_is_its_title_at_the_parts_said() {
        let body = json!({ "pick": { "media_type": "series", "title": "Heat", "parts": ["s1e2", " "] } });
        let pick = picked(Some(&body)).unwrap().unwrap();
        assert_eq!(
            (pick.media_type.as_str(), pick.title.as_str(), pick.parts.as_slice()),
            ("series", "Heat", &["s1e2".to_owned()][..])
        );
        assert_eq!(picked(Some(&json!({ "candidate": 1 }))).unwrap(), None);
        assert!(picked(Some(&json!({ "pick": { "title": "Heat" } }))).is_err());
        assert!(search_body(Some(&json!({ "media_type": "movie", "query": " " }))).is_err());
    }
}
