//! What every native manager offers and answers, once.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use palantarr_sdk::{
    AboutTitle, AppRequest, CalendarEntry, CalendarQuery, DatasetRows, Download, DownloadImported, DownloadQueue,
    Field, FillData, HistoryEntry, HistoryRequest, Item, ItemRef, ItemStatus, JobOutcome, LibraryQuery,
    MediaRemoveRequest, OfferedCapability, PluginEvent, ProblemHandled, ProblemReportRequest, RequestOutcome,
    RequestParts, SearchQuery, SearchResult, TitleRemoved, Tone, View,
    answering::Patience,
    runtime::{self, Host, PluginError},
    service, variant,
};
use serde_json::{Value, json};

use crate::file_tags::{self, Corrected};
use crate::releases::{Pick, ReleaseSearch};
use crate::{
    Asking, Collection, Config, Configured, Fetched, Finished, History, Importable, Keyed, Requestable, RssSyncSummary,
    ScanSummary, Scanning, Shelved, TitleCopy, download_import, downloads, files_in, finished,
};
use crate::{after_import, art::Wanted, broken, coverless, coverless::Coverless};

/// A native manager of one media type: its plugin, its titles and its
/// history.
#[allow(async_fn_in_trait)]
pub trait Keeper: Configured + Sync + Sized + 'static {
    /// What it keeps.
    type Title: Requestable + Fetched + Shelved + Importable<Context = Config<Self>>;
    /// Its plugin id.
    const ID: &'static str;
    /// Whether its titles list their other copies ([`Self::copies`]), and
    /// so its screen has the managers' Copies.
    const LISTS_COPIES: bool = false;

    /// Its titles.
    fn titles(&self) -> &Collection<Self::Title>;
    fn history(&self) -> &History;

    /// `title`, as a person is asked whether a file is it.
    fn candidate(title: &Self::Title) -> palantarr_sdk::Candidate {
        title.about().candidate(<Self::Title as Fetched>::MEDIA_TYPE)
    }

    /// The history, newest first.
    async fn list_history(&self) -> Result<Vec<HistoryEntry>, PluginError> {
        self.history().list().await
    }

    /// Takes on the titles another manager exports, through `host`'s
    /// broker ([`Collection::import_from`]).
    async fn import_on(
        &self,
        host: &Host,
        cfg: &Config<Self>,
        req: &palantarr_sdk::LibraryImportRequest,
    ) -> Result<palantarr_sdk::LibraryImportReport, PluginError> {
        self.titles().import_from(host, self.history(), req, cfg).await
    }

    /// Its home widget (`<folder>-summary`): the figure it shows, what it
    /// says of it, and its tone.
    async fn summary(&self) -> Result<(usize, String, Tone), PluginError>;

    /// Its dataset's row for `title` ([`dataset_row`]).
    fn row(title: Self::Title) -> BTreeMap<String, Value>;

    /// Takes a request for `item`, whose variant, if any, is the manager's
    /// own to read ([`Self::request_with`]).
    async fn request_title(&self, item: &ItemRef) -> Result<RequestOutcome, PluginError>;

    /// Its titles' calendar entries in `query`'s days.
    async fn dates(&self, query: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError>;

    /// Its library as `query` asks, each title as `cfg`'s variant has it.
    async fn library_with(&self, cfg: &Config<Self>, query: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let items = self.titles().library(<Self::Title as Fetched>::MEDIA_TYPE, query).await?;
        let mut items: Vec<Item> = items.into_iter().map(|i| cfg.tagged(i)).collect();
        overlay(&mut items).await?;
        Ok(items)
    }

    /// Its answer to `query` ([`Collection::search`]), each title as
    /// `cfg`'s variant has it.
    async fn search_with(&self, cfg: &Config<Self>, query: &SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let found = self.titles().search(<Self::Title as Fetched>::MEDIA_TYPE, query).await?;
        let mut found: Vec<SearchResult> =
            found.into_iter().map(|r| SearchResult { item: cfg.tagged(r.item), ..r }).collect();
        overlay(found.iter_mut().map(|r| &mut r.item)).await?;
        Ok(found)
    }

    /// The `asked` type's title `id` ([`Collection::item`]), as `cfg`'s
    /// variant has it.
    async fn item_with(&self, cfg: &Config<Self>, asked: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let found = self.titles().item(asked, <Self::Title as Fetched>::MEDIA_TYPE, id).await?;
        let mut found: Vec<Item> = found.into_iter().map(|i| cfg.tagged(i)).collect();
        overlay(&mut found).await?;
        Ok(found.pop())
    }

    /// Its calendar ([`Self::dates`]), each entry as `cfg`'s variant has it.
    async fn calendar_with(&self, cfg: &Config<Self>, query: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(self.dates(query).await?.into_iter().map(|e| cfg.dated(e)).collect())
    }

    /// Takes a request for `item` ([`Self::request_title`]): one naming
    /// another variant than `cfg`'s is refused, and one naming its own
    /// leaves the manager none to read ([`variant::claim`]).
    async fn request_with(&self, cfg: &Config<Self>, mut item: ItemRef) -> Result<RequestOutcome, PluginError> {
        item.variant = variant::claim(cfg.variant.as_deref(), item.variant.as_deref(), Self::ID)?.map(str::to_owned);
        self.request_title(&item).await
    }

    /// `fill`'s answer for its home widget ([`Self::summary`]), linked to
    /// the view browsing the library, for its media type; another fill is
    /// unsupported.
    async fn home(&self, id: &str) -> Result<FillData, PluginError> {
        if id.strip_suffix("-summary") != Some(Self::FOLDER) {
            return Err(PluginError::Unsupported);
        }
        let (value, caption, tone) = self.summary().await?;
        let link = View::link_reading(service::LIBRARY, <Self::Title as Fetched>::MEDIA_TYPE);
        Ok(FillData::Stat { value: value.to_string(), caption: Some(caption), tone: Some(tone), link: Some(link) })
    }

    /// `dataset`'s answer for its dataset (named as its titles'
    /// collection): a row for each ([`Self::row`]), with `cfg`'s variant;
    /// another is unsupported.
    async fn rows(&self, cfg: &Config<Self>, id: &str) -> Result<DatasetRows, PluginError> {
        if id != <Self::Title as Keyed>::COLLECTION {
            return Err(PluginError::Unsupported);
        }
        let row = |title| {
            let mut row = Self::row(title);
            variant::put(cfg.variant.as_deref(), &mut row);
            row
        };
        Ok(DatasetRows { rows: self.titles().list().await?.into_iter().map(row).collect() })
    }

    /// Its fields a person may correct as a file's tags, the field's id the
    /// tag's prefix, besides the file's format; by default, none.
    fn tag_fields(_cfg: &Config<Self>) -> Vec<Field> {
        vec![]
    }

    /// Title `id`'s file at `path` goes by other tags now, a person having
    /// said so; by default, nothing of its own changes.
    async fn retagged(&self, _cfg: &Config<Self>, _id: &str, _path: &str) -> Result<(), PluginError> {
        Ok(())
    }

    /// The other copies title `id` has, for a manager that lists them
    /// ([`crate::copies`]); by default, none.
    async fn copies(&self, _cfg: &Config<Self>, _id: &str) -> Result<Vec<TitleCopy>, PluginError> {
        Ok(vec![])
    }

    /// Has the copy at `path`, one of [`Self::copies`], be title `id`'s file:
    /// a person's pick, which scans leave.
    async fn choose_copy(&self, _cfg: &Config<Self>, _id: &str, _path: &str) -> Result<(), PluginError> {
        Err(PluginError::Unsupported)
    }

    /// The app's routes it has of its own, besides every manager's
    /// ([`Manager::answer_app`]); `None` for another.
    async fn route(&self, _request: &AppRequest) -> Option<Result<Value, PluginError>> {
        None
    }
}

/// What a library's files say of `items`: what they open as
/// ([`file_tags::overlay`]), and which can't be whole ([`broken::overlay`]).
async fn overlay<'a>(items: impl IntoIterator<Item = &'a mut Item>) -> Result<(), PluginError> {
    let mut items: Vec<&mut Item> = items.into_iter().collect();
    file_tags::overlay(items.iter_mut().map(|i| &mut **i)).await?;
    broken::overlay(items).await
}

/// How far down a library its files are tagged.
const TAGGED_DEPTH: usize = 6;

/// How a manager scans its library: each file there tagged, then kept, each title whose
/// file is gone missing it ([`Shelved`]), the details of
/// the titles identified looked up, then the downloads its titles name
/// imported, then those done seeding removed ([`Self::scan_library_with`]).
/// The catalogue asked as one scan asks it ([`Asking`]): identifying first.
#[allow(async_fn_in_trait)]
pub trait Scans: Imports {
    /// What its scan counts, as its job says it.
    const SCANNING: Scanning;

    /// The tags the file at `rel` of its library goes by from where it's
    /// kept; none for a file it doesn't scan.
    fn filed(_cfg: &Config<Self>, rel: &Path) -> Option<Vec<String>> {
        Self::imports(rel).then(Vec::new)
    }

    /// Tags its `files` under `library_root` (there)
    /// ([`file_tags::tag_library`]).
    async fn tag_files(
        &self,
        cfg: &Config<Self>,
        library_root: &Path,
        files: &[std::path::PathBuf],
        summary: &mut ScanSummary,
    ) -> Result<(), PluginError> {
        let filed = |file: &std::path::PathBuf| {
            let rel = file.strip_prefix(library_root).ok()?;
            Some((rel.to_string_lossy().replace('\\', "/"), Self::filed(cfg, rel)?))
        };
        file_tags::tag_library(library_root, files.iter().filter_map(filed).collect(), &mut summary.failures).await
    }

    /// Keeps a record of each of its files under `library_root` (there),
    /// identified as `asking` asks the catalogue.
    async fn scan_root(
        &self,
        cfg: &Config<Self>,
        library_root: &Path,
        asking: &mut Asking,
        summary: &mut ScanSummary,
    ) -> Result<(), PluginError>;

    /// What a scan reads of the library at `root`: its files tagged, looked
    /// at for whether they're whole and kept, those back and those gone. Whether it's there (one not made
    /// yet is made); why it isn't is among `summary`'s failures.
    async fn scan_shelves(
        &self,
        cfg: &Config<Self>,
        root: &Path,
        asking: &mut Asking,
        summary: &mut ScanSummary,
    ) -> Result<bool, PluginError> {
        let at = root.to_path_buf();
        if let Err(why) = crate::off_runtime(move || crate::files::make_library(&at)).await? {
            summary.failures.push(why);
            return Ok(false);
        }
        self.titles().files_back(root, summary).await?;
        // A folder that can't be read is the scan's own to say.
        let files = files_in(root, TAGGED_DEPTH, |_| true, &mut vec![]).await;
        self.titles().respelled(root, &files).await?;
        self.tag_files(cfg, root, &files, summary).await?;
        broken::look_over(root).await?;
        summary.broken = broken::said().await?;
        self.scan_root(cfg, root, asking, summary).await?;
        self.titles().files_gone(self.history(), root, summary).await?;
        Ok(true)
    }

    /// Where a cover of `title` goes, a folder of the library and its names
    /// there; none for one with nowhere to keep it, and by default for
    /// every title: a scan asks for no covers ([`coverless`]).
    fn cover_place(_title: &Self::Title) -> Option<(String, Wanted)> {
        None
    }

    /// Asks the artwork sources for a cover of each title with a file and
    /// none, or one taken from that ([`coverless::ask`]): what's found is
    /// the title's, and what stops one is in its history. One with no ids
    /// waits while files wait to be identified: by its ids it may have one
    /// made for it.
    async fn find_covers(&self, cfg: &Config<Self>, summary: &mut ScanSummary) -> Result<(), PluginError> {
        let media_type = <Self::Title as Fetched>::MEDIA_TYPE;
        let titles = self.titles().list().await?;
        let (mut waiting, unidentified) = (0, summary.identifying.waiting > 0);
        let titles = titles.into_iter().filter_map(|t| {
            let (dir, wanted) = Self::cover_place(&t)?;
            if unidentified && t.about().external_ids.is_empty() {
                waiting += usize::from(t.about().art.is_none());
                return None;
            }
            Some(Coverless {
                id: t.key().to_owned(),
                title: t.about().title.clone(),
                external_ids: t.grabs().art_ids(&t.about().external_ids),
                file: t.files().first().map(|f| (*f).to_owned())?,
                dir,
                wanted,
                art: t.about().art.clone(),
            })
        });
        let titles: Vec<Coverless> = titles.collect();
        let mut asking = match coverless::ask(Self::ID, media_type, &cfg.library_root, titles).await {
            Ok(asking) => asking,
            Err(e) => {
                summary.failures.push(format!("covers: {e}"));
                return Ok(());
            }
        };
        while let Some(asked) = asking.next().await {
            let asked = match asked {
                Ok(asked) => asked,
                Err(e) => {
                    summary.failures.push(format!("covers: {e}"));
                    break;
                }
            };
            for problem in asked.problems {
                self.history().record_failure(&asked.title, problem).await;
            }
            if let Some(art) = asked.art {
                let _held = self.titles().held(&asked.id).await?;
                let title = self.titles().get(&asked.id).await?;
                if let Some(mut title) = title.filter(|t| t.about().art.as_ref() != Some(&art)) {
                    title.about_mut().art = Some(art);
                    self.titles().put(&title.touched()).await?;
                }
            }
        }
        summary.covers = asking.covers();
        summary.covers.waiting += waiting;
        Ok(())
    }

    /// Imports the files in `cfg`'s downloads folder its titles name.
    async fn import_downloads(&self, cfg: &Config<Self>, summary: &mut ScanSummary) -> Result<(), PluginError>;

    /// Scans `cfg`'s library ([`Self::tag_files`], [`Self::scan_root`]), has the titles whose
    /// files are gone miss them, looks up the details
    /// of the titles identified with what's left of the scan's catalogue
    /// calls ([`Collection::look_up_details`]), imports what's arrived for
    /// its titles ([`Self::import_downloads`]), asks for the covers of those
    /// without ([`Self::find_covers`]) and removes the downloads
    /// done seeding ([`after_import::sweep`]). A library that stops
    /// answering is said among its failures: what's kept of it stays.
    async fn scan_library_with(&self, cfg: &Config<Self>) -> Result<ScanSummary, PluginError> {
        self.scan_library_within(cfg, Patience::default()).await
    }

    /// [`Self::scan_library_with`], its library asked whether it answers
    /// as `patience` says.
    async fn scan_library_within(&self, cfg: &Config<Self>, patience: Patience) -> Result<ScanSummary, PluginError> {
        let mut summary = ScanSummary::default();
        let media_type = <Self::Title as Fetched>::MEDIA_TYPE;
        let mut asking = Asking::scan(self.history());
        let root = Path::new(&cfg.library_root);
        // On the heap: a scan's future is large.
        let reading = Box::pin(self.scan_shelves(cfg, root, &mut asking, &mut summary));
        let scanned = patience.with(root, reading).await;
        // One that isn't answering, or isn't there: nothing it holds is
        // gone, and nothing could be put there.
        let there = match scanned {
            Ok(done) => done?,
            Err(silent) => {
                let then = "what's kept of it stays as it is, and the next scan reads on";
                summary.failures.push(format!("{silent}: {then}"));
                false
            }
        };
        self.titles().look_up_details(media_type, &mut asking).await?;
        summary.identifying = asking.identifying();
        if there {
            self.import_downloads(cfg, &mut summary).await?;
            Box::pin(self.find_covers(cfg, &mut summary)).await?;
        }
        let seeded = after_import::sweep(self.history(), media_type).await?;
        summary.total = self.titles().count(&Default::default()).await? as usize;
        tracing::info!(
            plugin = Self::ID,
            scanned = summary.scanned_files,
            matched = summary.matched,
            imported = summary.imported_downloads,
            held = summary.held,
            missing = summary.missing,
            broken = summary.broken.len(),
            identified = summary.identifying.identified,
            waiting = summary.identifying.waiting,
            covers = summary.covers.found,
            looked_up = summary.identifying.looked_up,
            lookups_waiting = summary.identifying.lookups_waiting,
            seeded,
            skipped = summary.skipped.len(),
            total = summary.total,
            "completed library scan"
        );
        Ok(summary)
    }
}

/// What a manager's finished download comes to, as `download.import` says
/// it.
pub trait Imported {
    fn said(self) -> DownloadImported;
    /// Whether everything its download brought is in the library: none
    /// of it waits for a person. Only then may the download go
    /// ([`crate::after_import`]).
    fn whole(&self) -> bool {
        true
    }
}

impl<T: Requestable> Imported for T {
    /// The title it was filed under.
    fn said(self) -> DownloadImported {
        DownloadImported { item_id: self.key().to_owned(), title: self.about().title.clone() }
    }
}

/// How a manager imports a finished download.
#[allow(async_fn_in_trait)]
pub trait Imports: Keeper {
    /// What an import comes to.
    type Imported: Imported;

    /// Whether a downloaded `file` is one it imports.
    fn imports(file: &Path) -> bool;

    /// Imports finished download `d` (`download.import`): what it came to;
    /// none if it brought nothing for a title here, or waits for a person.
    async fn import_finished(&self, cfg: &Config<Self>, d: &Download) -> Result<Option<Self::Imported>, PluginError>;

    /// The files finished download `d` brought that [`Self::import_finished`]
    /// takes none of, a title's being one: those it `imports` beside the
    /// one. A manager taking them all says itself which it didn't
    /// ([`Imported::whole`]).
    async fn passed_over(&self, d: &Download) -> Result<Vec<PathBuf>, PluginError> {
        let Some(local) = crate::download_path(d) else { return Ok(vec![]) };
        let mut files = crate::downloaded(&local, Self::imports).await?;
        if files.len() > 1 {
            let taken = crate::downloaded_one(&local, Self::imports).await?;
            files.retain(|f| Some(f) != taken.as_ref());
        } else {
            files.clear();
        }
        Ok(files)
    }

    /// [`Self::import_finished`], and in the title's history what its
    /// download left out ([`Download::note`]) and which of its files weren't
    /// taken ([`Self::passed_over`]): what it was filed under, and whether
    /// everything it brought is in the library ([`Imported::whole`]).
    async fn import_telling(
        &self,
        cfg: &Config<Self>,
        d: &Download,
    ) -> Result<Option<(DownloadImported, bool)>, PluginError> {
        let left = self.passed_over(d).await?;
        let Some(done) = self.import_finished(cfg, d).await? else { return Ok(None) };
        let whole = done.whole() && left.is_empty();
        let filed = done.said();
        if let Some(note) = &d.note {
            self.history().record_failure(&filed.title, format!("Its download finished, but: {note}")).await;
        }
        let names: Vec<String> = left.iter().map(|f| palantarr_titles::disc::file_name(f)).collect();
        self.history().left(&filed.title, &names).await;
        Ok(Some((filed, whole)))
    }
}

/// How a manager names files by what they hold (`identify`).
#[allow(async_fn_in_trait)]
pub trait Identifies: Keeper {
    /// `identify`'s answer for `payload`, as `cfg` has the manager's
    /// settings.
    async fn identified_with(
        &self,
        cfg: &Config<Self>,
        payload: Value,
    ) -> Result<palantarr_sdk::Identified, PluginError>;
}

/// A native manager, whole: what every one offers, answered once, from
/// what each says of its own titles.
// Its futures are Send where it's used: each plugin's own, concrete type.
#[allow(async_fn_in_trait)]
pub trait Manager: Scans + Imports + Identifies {
    /// Its scheduled search's job id.
    const SEARCH_JOB: &'static str;
    /// Whether it takes a request for parts of a title by themselves, and
    /// so says which there are ([`Self::parts_of`]).
    const TAKES_PARTS: bool = false;

    /// The parts of the title `item` names that may be asked for
    /// (`request.parts`), for a manager that [takes them](Self::TAKES_PARTS).
    async fn parts_of(&self, _item: &ItemRef) -> Result<RequestParts, PluginError> {
        Err(PluginError::Unsupported)
    }
    /// Removes what `asked` names (`media.remove`).
    async fn remove(&self, asked: &MediaRemoveRequest) -> Result<TitleRemoved, PluginError>;
    /// `queue`'s answer, with `downloads` its client has for its media type.
    async fn queue(&self, downloads: &[Download]) -> Result<DownloadQueue, PluginError>;
    /// Searches for `title` again (or the `part` of it named) after a
    /// problem with it was reported: what came of it, in words.
    async fn search_again(&self, title: &mut Self::Title, part: Option<&str>) -> Result<String, PluginError>;
    /// Every release the indexers have for title `id` (the part of it
    /// `query` names), judged: for a person to pick from.
    async fn releases(
        &self,
        host: Host,
        id: String,
        query: BTreeMap<String, String>,
    ) -> Result<ReleaseSearch, PluginError>;
    /// Grabs the release a person picked: whether it was handed off.
    async fn grab(&self, host: Host, pick: Pick) -> Result<bool, PluginError>;
    /// Takes the indexers' latest releases (their feed) and grabs what its
    /// titles want.
    async fn rss_sync(&self) -> Result<RssSyncSummary, PluginError>;
    /// Its scheduled search ([`Self::SEARCH_JOB`]).
    async fn search_job(&self) -> Result<JobOutcome, PluginError>;
    /// Its search again for the titles due ([`crate::retry`]).
    async fn retry_job(&self) -> Result<JobOutcome, PluginError>;
    /// `request.status`'s answer for `items`.
    async fn statuses(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError>;
    /// `title`'s standing once a person has it monitored or not
    /// ([`Self::monitor`]); by default, as it was.
    async fn monitoring_changed(&self, _title: &mut Self::Title) -> Result<(), PluginError> {
        Ok(())
    }

    /// [`Self::statuses`] for those of `items` naming no variant or
    /// `cfg`'s: another's aren't its to say.
    async fn statuses_with(&self, cfg: &Config<Self>, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let mine = cfg.variant.as_deref();
        let served = items.into_iter().filter(|i| variant::claim(mine, i.variant.as_deref(), Self::ID).is_ok());
        self.statuses(served.collect()).await
    }

    /// What every manager offers, for its media type.
    fn offers() -> Vec<OfferedCapability> {
        let media_type = <Self::Title as Fetched>::MEDIA_TYPE;
        let services = [service::LIBRARY, service::SEARCH, service::LOOKUP, service::REQUEST, service::CALENDAR];
        let own = [
            service::MEDIA_REMOVE,
            service::HISTORY,
            service::PROBLEM_REPORT,
            service::QUEUE,
            service::LIBRARY_IMPORT,
            service::DOWNLOAD_IMPORT,
        ];
        let parts = Self::TAKES_PARTS.then_some(service::REQUEST_PARTS);
        let own = own.into_iter().chain(parts).map(|c| OfferedCapability::new(c).media_type(media_type));
        OfferedCapability::everyones_library(services.map(OfferedCapability::new).into_iter().chain(own))
    }

    /// Answers the capabilities of [`Self::offers`] a manager answers
    /// itself (not the services'), and `identify`; another is unsupported.
    async fn answer(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        let media_type = <Self::Title as Fetched>::MEDIA_TYPE;
        match capability {
            service::IDENTIFY => {
                let answer = self.identified_with(&Config::now(), payload).await?;
                serde_json::to_value(answer).map_err(|e| PluginError::Upstream(e.to_string()))
            }
            service::REQUEST_PARTS => {
                let item: ItemRef =
                    serde_json::from_value(payload).map_err(|e| PluginError::BadRequest(e.to_string()))?;
                Ok(json!(self.parts_of(&item).await?))
            }
            service::MEDIA_REMOVE => {
                let asked = MediaRemoveRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
                Ok(json!(self.remove(&asked).await?))
            }
            service::HISTORY => {
                let asked = HistoryRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
                Ok(json!(self.history().answer(media_type, &asked).await?))
            }
            service::QUEUE => {
                Ok(json!(self.queue(&downloads(media_type, <Self::Title as Fetched>::CATEGORY).await?).await?))
            }
            service::PROBLEM_REPORT => {
                let handled = problem_report(Self::ID, media_type, payload, |req| async move {
                    let Some(mut title) = self.titles().named(&req.item_id).await? else {
                        return Ok(None);
                    };
                    self.titles().reported(self.history(), &mut title, &req.message).await?;
                    self.search_again(&mut title, req.part.as_deref()).await.map(Some)
                })
                .await?;
                Ok(json!(handled))
            }
            service::LIBRARY_IMPORT => self.import(Some(payload)).await,
            service::DOWNLOAD_IMPORT => {
                let cfg = Config::now();
                download_import(payload, self.history(), &cfg.remote_paths, async |d| {
                    Ok(self.import_telling(&cfg, &d).await?.map(|(filed, _)| filed))
                })
                .await
            }
            _ => Err(PluginError::Unsupported),
        }
    }

    /// Answers the app's routes every manager has: picking a release
    /// ([`crate::releases::route`]) or a copy ([`crate::copies::route`]), its
    /// own ([`Keeper::route`]), `POST
    /// import`, as `library.import`, `GET monitor` ([`Self::is_monitored`]),
    /// and for whoever manages plugins `GET file-tags` ([`Self::files_said`]),
    /// `POST file-tags` ([`Self::correct_file`]), `POST blocklist`
    /// ([`Self::blocklist`]) and `POST monitor` ([`Self::monitor`]);
    /// another is unsupported.
    async fn answer_app(&self, request: AppRequest) -> Result<Value, PluginError> {
        let picked = crate::releases::route(
            &request,
            |host, id, query| self.releases(host, id, query),
            |host, pick| self.grab(host, pick),
        );
        if let Some(answer) = picked.await {
            return answer;
        }
        if let Some(answer) = crate::copies::route(self, &request).await {
            return answer;
        }
        if let Some(answer) = self.route(&request).await {
            return answer;
        }
        match (request.method.to_ascii_uppercase().as_str(), request.path.trim_matches('/')) {
            ("POST", "import") => self.import(request.body).await,
            ("POST", "blocklist") => {
                runtime::require("manage_plugins")?;
                self.blocklist(request.body).await
            }
            ("GET", "file-tags") => {
                runtime::require("manage_plugins")?;
                self.files_said(&Config::now(), request.query.get("id").map_or("", String::as_str)).await
            }
            ("POST", "file-tags") => {
                runtime::require("manage_plugins")?;
                self.correct_file(&Config::now(), request.body).await
            }
            ("GET", "monitor") => self.is_monitored(request.query.get("id").map_or("", String::as_str)).await,
            ("POST", "monitor") => {
                runtime::require("manage_plugins")?;
                self.monitor(request.body).await
            }
            _ => Err(PluginError::Unsupported),
        }
    }

    /// A download gone wrong is searched for again ([`Self::search_again`]);
    /// a finished one of the manager's is handled ([`Self::download_ended`]).
    async fn on_event_with(&self, cfg: &Config<Self>, event: &PluginEvent) -> Result<(), PluginError> {
        if let Some(mut title) = self.titles().went_wrong(self.history(), event).await? {
            self.search_again(&mut title, None).await?;
            return Ok(());
        }
        let media_type = <Self::Title as Fetched>::MEDIA_TYPE;
        match finished(event, media_type, <Self::Title as Fetched>::CATEGORY) {
            Some(d) => self.download_ended(cfg, &event.plugin, d).await,
            None => Ok(()),
        }
    }

    /// Finished download `d` of the manager's, reported by plugin `client`
    /// ([`Collection::to_import`]): imported ([`Imports::import_telling`]),
    /// and once that's whole, taken off its client now or when it's done
    /// seeding ([`after_import::settle`]); one that can't be, its title
    /// searched for again ([`Self::search_again`]).
    async fn download_ended(&self, cfg: &Config<Self>, client: &str, d: Download) -> Result<(), PluginError> {
        let (history, remote) = (self.history(), &cfg.remote_paths);
        match self.titles().to_import(history, remote, &cfg.downloads_root, Self::imports, client, d).await? {
            Finished::Nothing => {}
            Finished::SearchAgain(mut title) => {
                self.search_again(&mut title, None).await?;
            }
            Finished::Import(d) => {
                if self.import_telling(cfg, &d).await?.is_some_and(|(_, whole)| whole) {
                    let media_type = <Self::Title as Fetched>::MEDIA_TYPE;
                    after_import::settle(history, media_type, client, &d, &cfg.library_root).await?;
                }
            }
        }
        Ok(())
    }

    /// What its download clients' queues say of the titles it's fetching,
    /// for a download whose end it never heard: one completed is handled
    /// as its event would be ([`Self::download_ended`]), and a release no
    /// client has any more let go ([`Collection::gone_from_clients`]). A
    /// client that can't be asked is logged, and while one can't, nothing is
    /// let go: the others' completed downloads are still handled.
    async fn settle_queue(&self, cfg: &Config<Self>) -> Result<(), PluginError> {
        let media_type = <Self::Title as Fetched>::MEDIA_TYPE;
        let queue = match crate::downloading::every_queue(media_type).await {
            Ok(queue) => queue,
            Err(why) => {
                tracing::warn!(plugin = Self::ID, %why, "the downloads' queue not settled");
                return Ok(());
            }
        };
        for d in self.titles().finished_unheard(&queue.items).await? {
            let client = d.client.clone().unwrap_or_default();
            self.download_ended(cfg, &client, d).await?;
        }
        if queue.unread.is_empty() {
            self.titles().gone_from_clients(self.history(), &queue.items, chrono::Utc::now()).await?;
        } else {
            let why = queue.unread.join("; ");
            tracing::warn!(plugin = Self::ID, %why, "not every client's queue read: none let go");
        }
        Ok(())
    }

    /// Runs the job [`crate::jobs`] schedules by its `id`: the scan (and
    /// the queue settled after it, [`Self::settle_queue`]), the RSS sync,
    /// its search or its search again ([`crate::run_job`]).
    async fn job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        let scan = async {
            let cfg = Config::now();
            let summary = self.scan_library_with(&cfg).await?;
            self.settle_queue(&cfg).await?;
            Ok(summary.outcome(&Self::SCANNING))
        };
        crate::run_job(id, scan, self.rss_sync(), (Self::SEARCH_JOB, self.search_job()), self.retry_job()).await
    }

    /// Blocklists a release by hand, as `payload` asks
    /// ([`Collection::block_asked`]); the one being fetched, the title is
    /// searched for again ([`Self::search_again`]), as a failed download's
    /// is. What came of that, if it was.
    async fn blocklist(&self, payload: Option<Value>) -> Result<Value, PluginError> {
        let (mut title, was) = self.titles().block_asked(self.history(), payload).await?;
        let searched = if was { Some(self.search_again(&mut title, None).await?) } else { None };
        Ok(json!({ "ok": true, "searched": searched }))
    }

    /// Whether the title `id` names is kept, and monitored.
    async fn is_monitored(&self, id: &str) -> Result<Value, PluginError> {
        let title = self.titles().named(id.trim()).await?;
        Ok(json!({ "kept": title.is_some(), "monitored": title.is_some_and(|t| t.monitored()) }))
    }

    /// Has a title monitored or not, as `payload` asks
    /// ([`Collection::monitor_asked`]), its standing as that makes it
    /// ([`Self::monitoring_changed`]): whether it is, and what that means,
    /// in words.
    async fn monitor(&self, payload: Option<Value>) -> Result<Value, PluginError> {
        let title = self.titles().monitor_asked(payload, async |t| self.monitoring_changed(t).await).await?;
        let (name, on) = (&title.about().title, title.monitored());
        let message = if on {
            format!("{name} is monitored: searched for while it's wanted or below its cutoff")
        } else {
            format!("{name} is unmonitored: no longer searched for")
        };
        Ok(json!({ "monitored": on, "message": message }))
    }

    /// The files of title `id`, each its path in the library.
    async fn files_of(&self, cfg: &Config<Self>, id: &str) -> Result<Vec<String>, PluginError> {
        let found = self.item_with(cfg, <Self::Title as Fetched>::MEDIA_TYPE, id).await?;
        let item = found.ok_or_else(|| PluginError::BadRequest(format!("no title {id}")))?;
        Ok(item.files.into_iter().map(|f| f.name).collect())
    }

    /// What title `id`'s files are, why, and what may be corrected
    /// ([`file_tags::files_answer`], [`Keeper::tag_fields`]).
    async fn files_said(&self, cfg: &Config<Self>, id: &str) -> Result<Value, PluginError> {
        let mut said = file_tags::files_answer(&self.files_of(cfg, id).await?).await?;
        said["fields"] = json!(Self::tag_fields(cfg));
        Ok(said)
    }

    /// Keeps what a person says one of a title's files is ([`Corrected`]).
    async fn correct_file(&self, cfg: &Config<Self>, payload: Option<Value>) -> Result<Value, PluginError> {
        let asked: Corrected =
            serde_json::from_value(payload.unwrap_or_default()).map_err(|e| PluginError::BadRequest(e.to_string()))?;
        if !self.files_of(cfg, &asked.id).await?.contains(&asked.path) {
            return Err(PluginError::BadRequest(format!("{} is no file of {}", asked.path, asked.id)));
        }
        let tags = file_tags::correct(Path::new(&cfg.library_root), &asked).await?;
        self.retagged(cfg, &asked.id, &asked.path).await?;
        let message = match tags.is_empty() {
            true => format!("{} goes by its folder and name", asked.path),
            false => format!("{} is {}", asked.path, tags.join(", ")),
        };
        Ok(json!({ "tags": tags, "message": message }))
    }

    /// `library.import`, as `payload` asks ([`Collection::import_asked`]).
    async fn import(&self, payload: Option<Value>) -> Result<Value, PluginError> {
        self.titles().import_asked(self.history(), payload, &Config::now()).await
    }
}

/// Answers `problem.report` for the manager `plugin` of `media_type`: a
/// report for another plugin or media type isn't its to act on. For one of
/// its titles, `search` looks for it again (a season, if the report names
/// one) and says what came of it; `None`, it doesn't keep that title.
pub async fn problem_report<F, Fut>(
    plugin: &str,
    media_type: &str,
    payload: Value,
    search: F,
) -> Result<ProblemHandled, PluginError>
where
    F: FnOnce(ProblemReportRequest) -> Fut,
    Fut: Future<Output = Result<Option<String>, PluginError>>,
{
    let req = ProblemReportRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
    if !req.is_for(&runtime::instance_id(plugin)) {
        return Ok(ProblemHandled::not("addressed to another plugin"));
    }
    if req.media_type != media_type {
        return Ok(ProblemHandled::not("unsupported media type"));
    }
    Ok(match search(req).await? {
        Some(message) => ProblemHandled { handled: true, action: Some("search_triggered".into()), message },
        None => ProblemHandled::not("Item not in library"),
    })
}

/// A dataset's row: each of `fields` that has a value.
pub fn dataset_row<'a>(fields: impl IntoIterator<Item = (&'a str, Option<Value>)>) -> BTreeMap<String, Value> {
    fields.into_iter().filter_map(|(k, v)| Some((k.to_owned(), v?))).collect()
}

/// [`Manager::search_again`]'s answer for a title searched for again,
/// whether a release was `handed` off.
pub fn searched_again(title: &str, handed: bool) -> String {
    if handed {
        format!("Grabbed another release of {title}")
    } else {
        format!("Searched again for {title}: nothing grabbed (its history says why, if the search failed)")
    }
}
