//! Importing finished downloads: single episodes and season packs placed
//! in the library, a doubted file held for a person, one the parser can't
//! place asked of the assistant; and the download queue.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::Utc;
use palantarr_manager::{Described, Imports, Says, Shelved, Whose, any_of};
use palantarr_sdk::{
    DocFilter, DocQuery, Download, DownloadImported, DownloadQueue,
    events::{ArrivedFile, MediaAvailable},
    runtime::{self, PluginError},
};
use palantarr_titles::{
    disc,
    episode::{self, EpisodeMatch},
    quality::ParsedQuality,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::arrivals::Taking;
use crate::record::{find_matching_series, upsert_episode_file, whose};
use crate::request::episode_part;
use crate::{ID, MEDIA_TYPE, SeriesRecord, Tv, TvConfig, assist, identify, series_id};

/// Summary returned by importing a single file or season-pack download directory.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportResult {
    pub series_id: String,
    pub series_title: String,
    pub imported_files: usize,
    pub imported_episodes: Vec<String>,
    pub destination_paths: Vec<String>,
    /// Files waiting for a person: those that don't read as their episodes
    /// surely enough ([`palantarr_manager::held`]), and those the assistant
    /// placed.
    #[serde(default)]
    pub held: usize,
    /// Files left in the download, nothing saying which episode they are.
    #[serde(default)]
    pub left: usize,
}

impl palantarr_manager::Imported for ImportResult {
    /// The series its files were filed under.
    fn said(self) -> DownloadImported {
        DownloadImported { item_id: self.series_id, title: self.series_title }
    }

    /// None of its files waits for a person, or was left.
    fn whole(&self) -> bool {
        self.held + self.left == 0
    }
}

impl Imports for Tv {
    type Imported = ImportResult;

    /// A video file, or a disc.
    fn imports(file: &Path) -> bool {
        disc::is_library_video(file)
    }

    /// Imports finished download `d` (a file or a folder) for the series
    /// it's for: the one its client names, or else one its name matches.
    /// None if there's nothing where it landed.
    async fn import_finished(&self, cfg: &TvConfig, d: &Download) -> Result<Option<ImportResult>, PluginError> {
        let Some(src) = palantarr_manager::download_path(d) else { return Ok(None) };
        let at = src.clone();
        let (there, a_file) = palantarr_manager::off_runtime(move || (at.exists(), at.is_file())).await?;
        if !there {
            return Ok(None);
        }
        // Its caller's pick names the series, kept as picked when it's new
        // (a scan's new folder waited for it); its files still say their
        // episodes.
        let mut series = self.series.list().await?;
        let picked = match palantarr_manager::blind::identified_as(d, MEDIA_TYPE) {
            Some(c) => match crate::record::picked(&series, c) {
                Some(s) => Some(s.id.clone()),
                None => {
                    let rec = SeriesRecord {
                        id: series_id(&c.external_ids, &c.title, c.year),
                        about: Described {
                            title: c.title.clone(),
                            year: c.year,
                            external_ids: c.external_ids.clone(),
                            ..Default::default()
                        },
                        status: "continuing".into(),
                        monitored: true,
                        updated_at: Utc::now().to_rfc3339(),
                        ..Default::default()
                    };
                    self.series.put(&rec).await?;
                    let id = rec.id.clone();
                    series.push(rec);
                    Some(id)
                }
            },
            None => None,
        };
        // A file only a person placed (the assistant's placing, picked) is
        // placed so from now on.
        if let Some(c) = palantarr_manager::blind::identified_as(d, MEDIA_TYPE)
            && let Some(at) = picked_episodes(&c.parts)
            && a_file
            && !named(&src)
        {
            let source = src.to_string_lossy().into_owned();
            let p = assist::Placement {
                id: palantarr_manager::path::id(&source),
                source,
                picked: Some(at),
                at: Utc::now().to_rfc3339(),
            };
            self.placements.put(&p).await?;
        }
        let by = if picked.is_some() { By::Pick } else { By::Client };
        match self.import_download(cfg, &series, &src, picked.as_deref().or(d.item_id.as_deref()), by).await? {
            Import::Done(r) => Ok(Some(r)),
            Import::NotOurs(why) => Err(PluginError::BadRequest(why)),
        }
    }

    /// None: it takes every episode in a download, and says itself which
    /// files it couldn't place ([`ImportResult::left`]).
    async fn passed_over(&self, _d: &Download) -> Result<Vec<PathBuf>, PluginError> {
        Ok(vec![])
    }
}

/// What became of a download's files.
struct Brought {
    result: ImportResult,
    arrived: Vec<ArrivedFile>,
    /// The first that couldn't be imported.
    failed: Option<PluginError>,
    /// Whether a person was asked of one before.
    asked_before: bool,
}

impl Tv {
    /// The series being fetched or missing episodes, with the progress of
    /// their downloads among `downloads`.
    pub async fn queue_from(&self, downloads: &[Download]) -> Result<DownloadQueue, PluginError> {
        // Which are missing episodes is counted here, of those monitored.
        let maybe = DocQuery::default().or(DocFilter::eq("downloading", true)).or(DocFilter::eq("monitored", true));
        let items = self
            .series
            .query(&maybe)
            .await?
            .into_iter()
            .filter(|s| s.downloading || (s.monitored && s.missing_episodes() > 0))
            .map(|s| {
                palantarr_manager::queue_item(MEDIA_TYPE, &s.id, &s.about.title, s.downloading, downloads, |name| {
                    let parsed = episode::parse(name);
                    find_matching_series(
                        std::slice::from_ref(&s),
                        None,
                        &parsed.series_title,
                        parsed.year,
                        &parsed.external_ids,
                    )
                    .is_some()
                })
            })
            .collect();
        Ok(DownloadQueue { items })
    }

    /// Imports a completed download (either a single video file or a season-pack directory)
    /// into `cfg.library_root` using `palantarr-file-ops::hardlink_or_copy`, updates episode
    /// state, appends history, and emits `media.available`. One that isn't a
    /// download of a series kept here is a bad request.
    pub async fn import_download_with(
        &self,
        cfg: &TvConfig,
        src_path: &Path,
        hint_item_id: Option<&str>,
    ) -> Result<ImportResult, PluginError> {
        match self.import_download(cfg, &self.series.list().await?, src_path, hint_item_id, By::Person).await? {
            Import::Done(r) => Ok(r),
            Import::NotOurs(why) => Err(PluginError::BadRequest(why)),
        }
    }

    /// [`Self::import_download_with`], saying when the download isn't one
    /// of a series kept here apart from an import that failed. Unless it's
    /// `by` a person, a file that doesn't read as its episode surely enough
    /// waits for one instead; a scan's imports only what it takes. One of
    /// its files that can't be imported is an error once the others are.
    pub(crate) async fn import_download(
        &self,
        cfg: &TvConfig,
        series: &[SeriesRecord],
        src_path: &Path,
        hint_item_id: Option<&str>,
        by: By<'_>,
    ) -> Result<Import, PluginError> {
        let mut video_files = palantarr_manager::downloaded(src_path, Self::imports).await?;
        if video_files.is_empty() {
            return Ok(Import::NotOurs("no video files found".into()));
        }

        // Matched in `series` (read once a scan), then read afresh: an
        // earlier download may have changed it.
        let (lookup_title, year, ext_hints) = download_names(&video_files, src_path);
        let releases = names_in(Path::new(&cfg.downloads_root), src_path, &video_files);
        let says = Says { external_ids: ext_hints, year, releases };
        let found = match whose(series, hint_item_id, &lookup_title, &says) {
            Whose::One(s) => Some(s.id.clone()),
            Whose::Several(several) => return Ok(self.ask_which(&several, &video_files, by).await),
            Whose::NoOne => None,
        };
        let (held, rec) = self.held_series(found.as_deref()).await?;
        let Some(mut rec) = rec else {
            return Ok(Import::NotOurs(format!(
                "no tracked series matches download {:?}",
                if lookup_title.is_empty() { src_path.display().to_string() } else { lookup_title }
            )));
        };
        video_files.retain(|f| by.takes(f));
        if video_files.is_empty() {
            return Ok(Import::Done(ImportResult::default()));
        }

        // Its release's ids, before it's arrived.
        let release_ids = rec.grabs.art_ids(&BTreeMap::new());
        let Brought { result, arrived, failed, asked_before } =
            self.import_files(cfg, &mut rec, src_path, &video_files, by).await?;
        if result.imported_files == 0 {
            return match failed {
                Some(e) => Err(e),
                None if result.held > 0 || by.settled(src_path, asked_before) => Ok(Import::Done(result)),
                None => Err(PluginError::BadRequest("no parseable episode files found in download".into())),
            };
        }

        let dir = arrived.first().and_then(|f| Some(f.path.split_once('/')?.0.to_owned()));
        rec.folder_path = rec.folder_path.or_else(|| dir.clone());
        let available = media_available(&rec, dir, arrived);

        rec.downloading = false;
        if rec.status == "wanted" {
            rec.status = "continuing".into();
        }
        rec.updated_at = Utc::now().to_rfc3339();
        let rec = art_fetched(cfg, rec, release_ids).await?;
        self.series.put(&rec).await?;
        // Its own let go first: never one held while another's waited for.
        drop(held);
        self.lost_elsewhere(&rec, &result.destination_paths).await?;

        palantarr_manager::announce_arrived(&cfg.library_root, MEDIA_TYPE, &rec.id, available).await;

        // Not whole: the download stays, to be imported again. Each file's
        // own failure is in its history.
        failed.map_or(Ok(Import::Done(result)), Err)
    }

    /// Imports each of `files`, the download's at `from`, that's an episode
    /// of `rec`: the others all the same when one can't be, or waits for a
    /// person. Its extras are left, unless a person picked one.
    async fn import_files(
        &self,
        cfg: &TvConfig,
        rec: &mut SeriesRecord,
        from: &Path,
        files: &[PathBuf],
        by: By<'_>,
    ) -> Result<Brought, PluginError> {
        let result =
            ImportResult { series_id: rec.id.clone(), series_title: rec.about.title.clone(), ..Default::default() };
        let mut brought = Brought { result, arrived: vec![], failed: None, asked_before: false };
        let mut to_ask: Vec<PathBuf> = vec![];

        let mut extras = palantarr_manager::extras_brought(from, files);
        extras.retain(|_| !matches!(by, By::Pick));

        // The files its names place, weighed together; the rest are placed
        // as a person picked, or wait for the assistant's placing and a
        // person.
        let asked: Vec<_> = files
            .iter()
            .filter(|f| named(f) && !extras.contains(f))
            .map(|f| (f.clone(), rec.about.external_ids.clone()))
            .collect();
        let roots = cfg.roots();
        let own = identify::own_titles(asked.iter().map(|(p, _)| p.to_string_lossy().into_owned()).collect()).await;
        let doubted = palantarr_manager::doubts(&rec.about.candidate(MEDIA_TYPE), &asked, |item| {
            identify::identify(item, std::slice::from_ref(&*rec), &roots, &own)
        })
        .await;
        let mut doubted: BTreeMap<PathBuf, palantarr_manager::Doubt> =
            asked.into_iter().map(|(f, _)| f).zip(doubted).collect();
        // What was being fetched arrived: the release its files came from.
        rec.grabs.arrived(None);

        for file in files.iter().filter(|f| !extras.contains(f)) {
            let slot = match self.slot_of(rec, file).await? {
                Slot::Episodes(slot) => by.of(file, slot),
                Slot::Ask => {
                    to_ask.push(file.clone());
                    continue;
                }
                Slot::Asked => {
                    brought.asked_before = true;
                    brought.result.left += 1;
                    continue;
                }
            };

            let doubt = doubted.remove(file).unwrap_or_default();
            let arrived = match self.import_episode_file(cfg, rec, file, &slot, doubt, by.may_hold()).await {
                Ok(Some(arrived)) => arrived,
                Ok(None) => {
                    brought.result.held += 1;
                    continue;
                }
                // The others are imported, and kept, all the same.
                Err(e) => {
                    brought.failed = brought.failed.or(Some(e));
                    continue;
                }
            };
            rec.mark_picked(&slot, matches!(by, By::Pick));
            let episodes = slot.episodes.iter().map(|ep| format!("S{:02}E{ep:02}", slot.season));
            brought.result.imported_episodes.extend(episodes);
            brought.result.imported_files += 1;
            brought.result.destination_paths.push(arrived.path.clone());
            brought.arrived.push(arrived);
        }

        if cfg.own.rename_assist && !to_ask.is_empty() {
            let held = self.ask_placements(cfg, rec, &to_ask).await;
            brought.result.held += held.len();
            to_ask.retain(|f| !held.contains(f));
        }
        to_ask.append(&mut extras);
        brought.result.left += to_ask.len();
        // With nothing imported, that's what's said.
        if brought.result.imported_files > 0 {
            let left: Vec<String> = to_ask.iter().map(|f| disc::file_name(f)).collect();
            self.history.left(&rec.about.title, &left).await;
        }

        Ok(brought)
    }

    /// The download's `files`, which may be any of `several` series': each
    /// handed to a person to pick, but not by a scan when none is to come,
    /// nor when a person's importing them, who is to say which.
    async fn ask_which(&self, several: &[&SeriesRecord], files: &[PathBuf], by: By<'_>) -> Import {
        let asks = any_of(several);
        let unwanted = matches!(by, By::Scan(_)) && !several.iter().any(|s| s.coming());
        if !by.may_hold() || unwanted {
            return Import::NotOurs(asks);
        }
        let mut held = 0;
        for file in files {
            let parsed = episode::parse(&disc::file_name(file));
            let candidates = several.iter().map(|s| {
                let (season, episodes) = match &parsed.episode_match {
                    Some(EpisodeMatch::Standard { season, episodes }) => (*season, episodes.clone()),
                    Some(EpisodeMatch::Daily { air_date }) => {
                        let (season, episodes, _) = daily_slot(s, air_date);
                        (season, episodes)
                    }
                    _ => (0, vec![]),
                };
                palantarr_sdk::Candidate { confidence: 50, ..episode_candidate(s, season, &episodes) }
            });
            let (title, candidates) = (&several[0].about.title, candidates.collect());
            let asked = palantarr_manager::ask_person(ID, title, file, candidates, &asks, &self.history).await;
            held += usize::from(asked);
        }
        match held {
            0 => Import::NotOurs(asks),
            held => Import::Done(ImportResult { held, ..Default::default() }),
        }
    }

    /// Which of `rec`'s episodes download file `file` is: as its name says,
    /// else as a person placed it.
    pub(crate) async fn slot_of(&self, rec: &SeriesRecord, file: &Path) -> Result<Slot, PluginError> {
        let fname = &disc::file_name(file);
        let mut parsed = episode::parse(fname);
        parsed.quality = palantarr_manager::file_quality(file, std::mem::take(&mut parsed.quality)).await;
        let ext = parsed
            .extension
            .clone()
            .or_else(|| file.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()))
            .unwrap_or_else(|| "mkv".into());
        let (season, episodes, air_date) = match &parsed.episode_match {
            Some(EpisodeMatch::Standard { season, episodes }) => (*season, episodes.clone(), None),
            Some(EpisodeMatch::Daily { air_date }) => daily_slot(rec, air_date),
            _ => match self.placements.get(&palantarr_manager::path::id(&file.to_string_lossy())).await? {
                Some(assist::Placement { picked: Some(p), .. }) => (p.season, p.episodes, None),
                Some(_) => return Ok(Slot::Asked),
                None => return Ok(Slot::Ask),
            },
        };
        Ok(Slot::Episodes(EpisodeFile {
            season,
            episodes,
            air_date,
            title: parsed.episode_title,
            quality: parsed.quality,
            ext,
        }))
    }

    /// The series `id`, read and held until the holder's dropped: episodes
    /// finishing side by side each land.
    async fn held_series(
        &self,
        id: Option<&str>,
    ) -> Result<(Option<palantarr_manager::Held>, Option<SeriesRecord>), PluginError> {
        let Some(id) = id else { return Ok((None, None)) };
        let held = self.series.held(id).await?;
        Ok((Some(held), self.series.get(id).await?))
    }

    /// Imports download file `file` as `slot`'s episodes of `rec`: what
    /// arrived, or none when it waits for a person (`may_hold` and the
    /// file doubted as its episode).
    async fn import_episode_file(
        &self,
        cfg: &TvConfig,
        rec: &mut SeriesRecord,
        file: &Path,
        slot: &EpisodeFile,
        doubt: palantarr_manager::Doubt,
        may_hold: bool,
    ) -> Result<Option<ArrivedFile>, PluginError> {
        let first_ep = slot.episodes[0];
        let known_ep_title = rec
            .seasons
            .iter()
            .find(|s| s.season_number == slot.season)
            .and_then(|s| s.episodes.iter().find(|e| e.episode_number == first_ep))
            .and_then(|e| e.title.clone())
            .or_else(|| slot.title.clone())
            .unwrap_or_else(|| format!("Episode {first_ep:02}"));

        let ctx = palantarr_file_ops::TemplateContext::new()
            .with("series", &rec.about.title)
            .with("title", &rec.about.title)
            .with_opt("year", rec.about.year.map(|y| y.to_string()))
            .with("season", slot.season.to_string())
            .with("episode", first_ep.to_string())
            .with("episode_title", &known_ep_title)
            .with_opt("quality", slot.quality.named())
            .with("ext", &slot.ext);

        let episode = episode_label(rec, slot.season, first_ep);
        let asked = episode_candidate(rec, slot.season, &slot.episodes);
        if may_hold && palantarr_manager::held(ID, &episode, asked, file, &doubt, &self.history).await {
            return Ok(None);
        }
        let doubts = doubt.said;
        let holder = |at| self.held_by(cfg, rec, slot, at);
        let placed = cfg.placing(&ctx, file).place(&self.history, &episode, holder).await?;
        let (size_bytes, rel_str) = (placed.size_bytes, placed.path.clone());

        let from = rec.grabs.imported.clone();
        let s_rec = rec.ensure_season_mut(slot.season, true);
        let replaced: BTreeSet<String> = s_rec
            .episodes
            .iter()
            .filter(|e| slot.episodes.contains(&e.episode_number))
            .filter_map(|e| e.file_path.clone())
            .collect();
        for &ep_num in &slot.episodes {
            upsert_episode_file(
                s_rec,
                ep_num,
                Some(known_ep_title.clone()),
                slot.air_date.clone(),
                rel_str.clone(),
                slot.quality.named(),
                size_bytes,
            );
            if let Some(e) = s_rec.episodes.iter_mut().find(|e| e.episode_number == ep_num) {
                e.release = from.clone();
                e.came_as = Some(placed.came_as.clone());
            }
        }

        // Another's of its own there was kept as a file that's gone.
        for (season, number) in rec.lose_file(&rel_str, (slot.season, &slot.episodes)) {
            self.history.file_lost(&episode_label(rec, season, number), &rel_str, &episode).await;
        }

        // A file another episode still has (a multi-episode file) stays.
        for old in replaced.iter().filter(|old| !rec.has_file_at(old)) {
            self.series.recycle_replaced(&self.history, cfg.shelves(), rec, old, &rel_str).await;
        }

        self.history.imported(&episode, slot.quality.named(), &placed, &doubts).await;

        tracing::info!(series = %rec.id, dest = %rel_str, method = ?placed.method, "imported tv episode");
        Ok(Some(ArrivedFile { path: rel_str, title: Some(known_ep_title), kind: Some("episode".into()) }))
    }

    /// Each episode of another series kept as a file at one of `paths`,
    /// where `rec`'s were just put, is without one: its file was gone, or
    /// `rec`'s couldn't be put there.
    async fn lost_elsewhere(&self, rec: &SeriesRecord, paths: &[String]) -> Result<(), PluginError> {
        for other in self.series.list().await?.into_iter().filter(|s| s.id != rec.id) {
            if !paths.iter().any(|p| other.has_file_at(p)) {
                continue;
            }
            let (_held, other) = self.held_series(Some(&other.id)).await?;
            let Some(mut other) = other else { continue };
            for path in paths {
                for (season, number) in other.lose_file(path, (0, &[])) {
                    self.history.file_lost(&episode_label(&other, season, number), path, &rec.about.title).await;
                }
            }
            other.updated_at = Utc::now().to_rfc3339();
            self.series.put(&other).await?;
        }
        Ok(())
    }

    /// Whose the file at `at` in the library is, when it isn't only
    /// `slot`'s episodes of `rec`: another series', or another episode's
    /// (a multi-episode file).
    async fn held_by(
        &self,
        cfg: &TvConfig,
        rec: &SeriesRecord,
        slot: &EpisodeFile,
        at: String,
    ) -> Result<Option<String>, PluginError> {
        let kept = self.series.list().await?;
        let others = kept.iter().filter(|s| s.id != rec.id).flat_map(|s| s.episode_files().map(move |f| (s, f)));
        let own = rec.episode_files().filter(|(season, e, _)| *season != slot.season || !slot.episodes.contains(e));
        let files = others
            .chain(own.map(|f| (rec, f)))
            .map(|(s, (season, e, path))| (path, format!("{} ({})", episode_label(s, season, e), s.id)));
        palantarr_manager::holder_of(&cfg.library_root, &at, files.collect()).await
    }

    /// Asks the assistant where the files the parser couldn't place belong,
    /// and hands each confident answer to a person
    /// ([`palantarr_manager::ask_person`]) as a candidate: the series at the
    /// season and episodes it says, its reason the evidence. Every file
    /// asked about is recorded, so none is asked twice; one nobody takes
    /// stays where it is. If the assistant can't be asked, nothing is
    /// recorded and they're asked next time. Those waiting for a person.
    async fn ask_placements(&self, cfg: &TvConfig, rec: &SeriesRecord, files: &[PathBuf]) -> Vec<PathBuf> {
        let Some(host) = runtime::host() else {
            return vec![];
        };
        let seasons: Vec<(u32, u32)> = rec.seasons.iter().map(|s| (s.season_number, s.episodes.len() as u32)).collect();
        let mut held = vec![];
        for chunk in files.chunks(assist::MAX_FILES) {
            let names: Vec<String> = chunk.iter().map(|p| disc::file_name(p)).collect();
            let asked = assist::question(&rec.about.title, &seasons, &names).brokered();
            let reply = match host.call_capability(&asked).await {
                Ok(r) => r,
                Err(e) => {
                    tracing::warn!(error = %e, "couldn't ask the assistant about unplaced files");
                    return held;
                }
            };
            let first = match palantarr_sdk::LlmAnswer::first(reply) {
                Ok(a) => a,
                Err(why) => {
                    tracing::debug!(%why, "no assistant answered about unplaced files");
                    return held;
                }
            };
            let answers = assist::answers(first.json.as_ref().unwrap_or(&Value::Null), &names);
            for (path, name) in chunk.iter().zip(&names) {
                let source = path.to_string_lossy().into_owned();
                let p = assist::Placement {
                    id: palantarr_manager::path::id(&source),
                    source,
                    picked: None,
                    at: Utc::now().to_rfc3339(),
                };
                let confident = answers.iter().find(|(f, a)| f == name && a.confidence >= cfg.own.assist_confidence);
                let (Ok(()), Some((_, a))) = (self.placements.put(&p).await, confident) else { continue };
                let episode = episode_label(rec, a.season, a.episodes[0]);
                let mut candidate = episode_candidate(rec, a.season, &a.episodes);
                candidate.confidence = (a.confidence * 100.0).round() as u8;
                candidate.evidence = vec![palantarr_sdk::Evidence {
                    signal: palantarr_sdk::LLM.into(),
                    detail: a.reason.clone().unwrap_or_default(),
                    agrees: true,
                }];
                let asks = format!("the assistant places it as {episode}");
                if palantarr_manager::ask_person(ID, &episode, path, vec![candidate], &asks, &self.history).await {
                    held.push(path.clone());
                } else {
                    tracing::info!(file = %path.display(), "nobody to review the assistant's placing; left unplaced");
                }
            }
        }
        held
    }
}

impl SeriesRecord {
    /// `slot`'s episodes have a file now, `picked` by a person or not.
    fn mark_picked(&mut self, slot: &EpisodeFile, picked: bool) {
        for e in self.seasons.iter_mut().filter(|s| s.season_number == slot.season).flat_map(|s| &mut s.episodes) {
            if slot.episodes.contains(&e.episode_number) {
                e.picked = picked;
            }
        }
    }
}

/// What importing a download came to.
pub(crate) enum Import {
    /// Its files imported, or waiting for a person.
    Done(ImportResult),
    /// It isn't a download of a series kept here, and why.
    NotOurs(String),
}

/// Whose doing an import is.
#[derive(Clone, Copy)]
pub(crate) enum By<'a> {
    /// A person's: it's imported as they say.
    Person,
    /// A person's, who picked it for its series: scans leave it too.
    Pick,
    /// A download client's, finished with it.
    Client,
    /// A scan's, of the downloads folder: only what it takes.
    Scan(&'a Taking),
}

impl By<'_> {
    /// Whether a doubted file waits for a person.
    fn may_hold(self) -> bool {
        !matches!(self, By::Person | By::Pick)
    }

    /// Whether `file` is imported.
    fn takes(self, file: &Path) -> bool {
        match self {
            By::Scan(taking) => taking.takes(file),
            _ => true,
        }
    }

    /// Whether `download`, nothing of it imported, is one a scan has no
    /// more to do with: its other files are known, or a person was asked.
    fn settled(self, download: &Path, asked: bool) -> bool {
        matches!(self, By::Scan(taking) if asked || taking.knows_of(download))
    }

    /// `slot`, `file`'s, as it's imported.
    fn of(self, file: &Path, slot: EpisodeFile) -> EpisodeFile {
        match self {
            By::Scan(taking) => taking.of(file, slot),
            _ => slot,
        }
    }
}

/// Which episodes a download's file is.
pub(crate) enum Slot {
    Episodes(EpisodeFile),
    /// Its name doesn't say: the assistant's to be asked.
    Ask,
    /// The assistant was asked, and nobody has placed it.
    Asked,
}

/// Where a download's file goes: its season and episodes, and what it and
/// its name say of it.
pub(crate) struct EpisodeFile {
    pub(crate) season: u32,
    pub(crate) episodes: Vec<u32>,
    /// The day it aired, where its name gives that and not its number.
    pub(crate) air_date: Option<String>,
    title: Option<String>,
    pub(crate) quality: ParsedQuality,
    ext: String,
}

/// The series a download of `video_files` at `src_path` names: its title,
/// by an episode file's name, the directory's, or else the first file's,
/// its year where a name says it, and the ids its names carry. A file that reads as no episode ("Show -
/// Behind the Scenes") names no series: its whole name is no series' title.
pub(crate) fn download_names(
    video_files: &[PathBuf],
    src_path: &Path,
) -> (String, Option<i32>, BTreeMap<String, String>) {
    let parsed_files: Vec<_> = video_files.iter().map(|f| episode::parse(&disc::file_name(f))).collect();
    let episode_named = parsed_files.iter().find(|p| p.episode_match.is_some() && !p.series_title.is_empty());
    let first_parsed = episode_named.unwrap_or(&parsed_files[0]);
    let folder = video_files.iter().all(|f| f != src_path);
    let dir_parsed =
        folder.then(|| episode::parse_series_folder(src_path.file_name().and_then(|n| n.to_str()).unwrap_or("")));

    let lookup_title = match (episode_named, &dir_parsed) {
        (Some(p), _) => p.series_title.clone(),
        (None, Some(dp)) if !dp.title.is_empty() => dp.title.clone(),
        _ => first_parsed.series_title.clone(),
    };

    let mut ext_hints = first_parsed.external_ids.clone();
    if let Some(dp) = &dir_parsed {
        for (k, v) in &dp.external_ids {
            ext_hints.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    let year = first_parsed.year.or(dir_parsed.and_then(|dp| dp.year));
    (lookup_title, year, ext_hints)
}

/// Where the daily episode that aired on `air_date` goes in `rec`: the
/// episode known to have aired then, or else the next of that year's
/// season.
fn daily_slot(rec: &SeriesRecord, air_date: &str) -> (u32, Vec<u32>, Option<String>) {
    match rec.aired_on(air_date) {
        Some((sn, e)) => (sn, vec![e.episode_number], Some(air_date.to_owned())),
        None => {
            let sn = air_date.get(0..4).and_then(|y| y.parse::<u32>().ok()).unwrap_or(1);
            let next_ep =
                rec.seasons.iter().find(|s| s.season_number == sn).map(|s| (s.episodes.len() as u32) + 1).unwrap_or(1);
            (sn, vec![next_ep], Some(air_date.to_owned()))
        }
    }
}

/// What's announced of `rec` once `files` arrived in its folder `dir`.
fn media_available(rec: &SeriesRecord, dir: Option<String>, files: Vec<ArrivedFile>) -> MediaAvailable {
    MediaAvailable {
        title: rec.about.title.clone(),
        dir,
        files,
        year: rec.about.year,
        overview: rec.about.overview.clone(),
        genres: rec.about.genres.clone(),
        rating: rec.about.rating,
        external_ids: rec.about.external_ids.clone(),
        ..Default::default()
    }
}

/// Whether `file`'s name says its episode.
fn named(file: &Path) -> bool {
    let parsed = episode::parse(&disc::file_name(file));
    matches!(parsed.episode_match, Some(EpisodeMatch::Standard { .. } | EpisodeMatch::Daily { .. }))
}

/// The names download `entry` of `root` goes by, and each of its `files`.
pub(crate) fn names_in(root: &Path, entry: &Path, files: &[PathBuf]) -> Vec<String> {
    let files = files.iter().map(|f| disc::file_name(f.as_path()));
    palantarr_manager::names_under(root, entry).into_iter().chain(files).collect()
}

/// `rec`'s episode `episode` of `season`, as history names it.
pub(crate) fn episode_label(rec: &SeriesRecord, season: u32, episode: u32) -> String {
    format!("{} S{season:02}E{episode:02}", rec.about.title)
}

/// `rec` at `episodes` of `season`, as a candidate for a person.
fn episode_candidate(rec: &SeriesRecord, season: u32, episodes: &[u32]) -> palantarr_sdk::Candidate {
    palantarr_sdk::Candidate {
        parts: episodes.iter().map(|e| episode::episode_id(season, *e)).collect(),
        ..rec.about.candidate(MEDIA_TYPE)
    }
}

/// The episodes `parts` are, all of one season; none if they aren't.
fn picked_episodes(parts: &[String]) -> Option<assist::Episodes> {
    let mut at: Option<assist::Episodes> = None;
    for (season, episode) in parts.iter().map(|p| episode_part(p)).collect::<Option<Vec<_>>>()? {
        let a = at.get_or_insert_with(|| assist::Episodes { season, episodes: vec![] });
        if a.season != season {
            return None;
        }
        a.episodes.push(episode);
    }
    at
}

/// `rec` with its art ([`SeriesRecord::with_art`]), its poster and fanart
/// fetched from the artwork sources first where there are none: asked by
/// its ids, then `release_ids`.
async fn art_fetched(
    cfg: &TvConfig,
    rec: SeriesRecord,
    release_ids: BTreeMap<String, String>,
) -> Result<SeriesRecord, PluginError> {
    if let Some(dir) = rec.folder_path.as_deref() {
        let mut ids = release_ids;
        ids.extend(rec.about.external_ids.clone());
        let title = palantarr_manager::art::Titled::by_ids(MEDIA_TYPE, &ids);
        palantarr_manager::art::fetch(&title, &cfg.library_root, dir, &series_art()).await;
    }
    rec.with_art(&cfg.library_root).await
}

/// A series' poster and fanart in its folder: written as `poster` and
/// `fanart` unless there by any of their names.
pub(crate) fn series_art() -> [palantarr_manager::art::Wanted; 2] {
    use palantarr_manager::art::Wanted;
    use palantarr_sdk::ArtworkRole;
    let names = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();
    [
        Wanted { role: ArtworkRole::Cover, name: "poster".into(), there: names(crate::ART) },
        Wanted { role: ArtworkRole::Backdrop, name: "fanart".into(), there: names(crate::FANART) },
    ]
}
