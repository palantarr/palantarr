//! Importing finished downloads: each game's file identified, placed in
//! its platform's folder, hashed and kept, a doubted one held for a person.

use std::path::{Path, PathBuf};

use chrono::Utc;
use palantarr_manager::{
    Bytes, Described, Doubt, Imports, Judge, OfBytes, Says, ScanSummary, Title, Whose, ask_which, picked_among,
};
use palantarr_sdk::{Candidate, Download, IdentifyItem, runtime::PluginError};

use crate::brought::Brought;
use crate::names::{file_stem_title, is_game_file, release_game_title, same_game, wholly_named};
use crate::record::{GameFile, one_holding};
use crate::sets;
use crate::tagged::platform_of;
use crate::together::is_part;
use crate::{DatIndex, GameRecord, Games, GamesConfig, Held, ID, MEDIA_TYPE, PC, dat_index, game_id, identify};

/// A game's files being imported, as they're identified: what it's known by
/// holds, and the DAT files to hold that to.
struct Read {
    brought: Brought,
    held: Held,
    dats: DatIndex,
}

impl Read {
    /// The files `brought`, read; and `cfg`'s DAT files.
    async fn of(cfg: &GamesConfig, brought: Brought) -> Result<Self, PluginError> {
        let known = brought.known();
        let held = crate::held(known.clone())
            .await
            .map_err(|e| PluginError::Upstream(format!("failed to read {}: {e}", known.display())))?;
        Ok(Read { brought, held, dats: dat_index(cfg).await })
    }
}

impl Imports for Games {
    type Imported = GameRecord;

    /// A game's file.
    fn imports(file: &Path) -> bool {
        is_game_file(file)
    }

    /// Imports finished download `d`'s file for the game it's for: the one
    /// its client names, else the one it's identified as ([`Self::named`]).
    /// That game; none if it holds no game file, or it waits for a person.
    async fn import_finished(&self, cfg: &GamesConfig, d: &Download) -> Result<Option<GameRecord>, PluginError> {
        // A game's files, or those of the one a folder holds.
        let Some(local) = palantarr_manager::download_path(d) else { return Ok(None) };
        let Some(brought) = Brought::largest(&local).await? else { return Ok(None) };
        let read = Read::of(cfg, brought).await?;
        let file = read.brought.file();
        // A person's pick is imported as it; otherwise a doubted file waits.
        let picked = palantarr_manager::blind::identified_as(d, MEDIA_TYPE);
        let own = match &d.item_id {
            Some(id) => self.games.get(id).await?,
            None => None,
        };
        let (mut rec, found) = match own {
            Some(rec) => (rec, None),
            None => match self.named(cfg, d, &file, &read, picked).await? {
                Some(named) => named,
                None => return Ok(None),
            },
        };
        // An update picked for a game is no pick of the game's own file.
        if rec.file_path.as_deref().and_then(|to| sets::adds(&file.to_string_lossy(), to)).is_none() {
            rec.grabs.picked = picked.is_some();
        }
        Box::pin(self.import_read(cfg, &read, rec, picked.is_none(), found)).await
    }

    /// The games in it beside the one taken, with what goes with that.
    async fn passed_over(&self, d: &Download) -> Result<Vec<PathBuf>, PluginError> {
        let Some(local) = palantarr_manager::download_path(d) else { return Ok(vec![]) };
        let mut files = palantarr_manager::downloaded(&local, Self::imports).await?;
        if files.len() > 1
            && let Some(taken) = Brought::largest(&local).await?
        {
            let with: Vec<PathBuf> = taken.others().map(|(path, _)| path).chain([taken.file()]).collect();
            files.retain(|f| !with.contains(f));
            return Ok(files);
        }
        Ok(vec![])
    }
}

impl Games {
    /// Imports a completed download file, with what goes with it there
    /// ([`Brought::holding`]), into `cfg.library_root`, updates the store
    /// record to `owned`, and emits `media.available`.
    /// What the file disagrees with is said in its history.
    pub async fn import_file_with(
        &self,
        cfg: &GamesConfig,
        src_path: &Path,
        rec: GameRecord,
    ) -> Result<GameRecord, PluginError> {
        let read = Read::of(cfg, Brought::holding(src_path).await?).await?;
        palantarr_manager::unheld(Box::pin(self.import_read(cfg, &read, rec, false, None)).await?)
    }

    /// Imports those of `waiting` that add to a game that's here (an
    /// update, an add-on), each beside its file; one that may be another
    /// game's waits for a person. What's left is `summary`'s skipped, with
    /// why.
    pub(crate) async fn import_additions(
        &self,
        cfg: &GamesConfig,
        waiting: Vec<PathBuf>,
        summary: &mut ScanSummary,
    ) -> Result<(), PluginError> {
        for path in waiting {
            let kept = self.games.list().await?;
            let name = file_name(&path);
            let Some((adds, games)) = self.added_to(cfg, &kept, &path) else {
                summary.skipped.push(format!("{}: the game it adds to isn't here", path.display()));
                continue;
            };
            let at = path.clone();
            let size = match palantarr_manager::off_runtime(move || at.metadata().map(|m| m.len())).await? {
                Ok(size) => size,
                Err(e) => {
                    summary.failures.push(format!("{}: {e}", path.display()));
                    continue;
                }
            };
            if let Some(g) = games.iter().find(|g| g.was_brought(&name, Some(size))) {
                summary.skipped.push(format!("{}: {} has it, or had it deleted", path.display(), g.about.title));
                continue;
            }
            let (true, [game]) = (adds.whole, games.as_slice()) else {
                summary.asked(ask_which(self, &path, &games).await, &path, &games);
                continue;
            };
            match Box::pin(self.import_file_with(cfg, &path, (*game).clone())).await {
                Ok(_) => summary.imported_downloads += 1,
                Err(e) => summary.failures.push(format!("{}: {e}", path.display())),
            }
        }
        Ok(())
    }

    /// Those of `kept` with a file that the one at `path`, not in the
    /// library, adds to ([`sets::adds_to`]), on its platform where that's
    /// known; and what it adds.
    pub(crate) fn added_to<'a>(
        &self,
        cfg: &GamesConfig,
        kept: &'a [GameRecord],
        path: &Path,
    ) -> Option<(sets::Adds, Vec<&'a GameRecord>)> {
        let item = IdentifyItem {
            name: file_name(path),
            path: Some(path.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let on = identify::platform(&item, None, cfg);
        let here = |g: &&GameRecord| g.file_path.is_some() && on.is_none_or(|p| g.on(&p.id));
        let here: Vec<&GameRecord> = kept.iter().filter(here).collect();
        let named: Vec<(&str, &str)> =
            here.iter().map(|g| (g.about.title.as_str(), g.file_path.as_deref().unwrap_or_default())).collect();
        let adds = sets::adds_to(&path.to_string_lossy().replace('\\', "/"), &named)?;
        let games = adds.to.iter().map(|i| here[*i]).collect();
        Some((adds, games))
    }

    /// The game download `d`'s `file` (as `read`) is, with none of its
    /// own: as a person `picked`, else as identified ([`identify`]) where
    /// that's sure, else as its release's or its file's name says. The
    /// game kept that it's a copy of, or that has its ids or its title on
    /// its platform (in whichever region, unless that one's here); else a
    /// new one. With what it was identified as, when it was. None when
    /// several have its title, and it's a person's to pick ([`ask_which`]).
    async fn named(
        &self,
        cfg: &GamesConfig,
        d: &Download,
        file: &Path,
        read: &Read,
        picked: Option<&Candidate>,
    ) -> Result<Option<(GameRecord, Option<Vec<Candidate>>)>, PluginError> {
        let kept = self.games.list().await?;
        if picked.is_none()
            && let Some((adds, games)) = self.added_to(cfg, &kept, file)
        {
            return match games.as_slice() {
                [game] if adds.whole => Ok(Some(((*game).clone(), None))),
                _ => {
                    ask_which(self, file, &games).await;
                    Ok(None)
                }
            };
        }
        let (named, found) = match picked {
            Some(c) => (Some(c.clone()), None),
            None => {
                let found = Doubt::candidates_of(MEDIA_TYPE, &(file.to_path_buf(), Default::default()), |item| {
                    identify::identify_with(item, Some(&read.held), &read.dats, &kept, cfg)
                })
                .await;
                let sure = found.first().filter(|c| c.confidence >= palantarr_manager::assist::ASK_BELOW).cloned();
                (sure, Some(found))
            }
        };
        let (title, year, external_ids) = match named {
            Some(c) => (c.title, c.year, c.external_ids),
            None => {
                let (title, year) = palantarr_manager::release_names(d)
                    .map(release_game_title)
                    .find(|(t, _)| !t.is_empty())
                    .unwrap_or_else(|| (file_stem_title(file, ""), None));
                (title, year, Default::default())
            }
        };
        let item = IdentifyItem {
            name: file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            path: Some(file.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let platform = match picked.and_then(|c| cfg.own.platform_by_id(c.parts.first()?)) {
            Some(p) => Some(p),
            None => {
                let tagged = palantarr_manager::file_tags::tagged(file).await?;
                platform_of(&cfg.own, identify::platform(&item, Some(&read.held), cfg), Some(&tagged))
            }
        };
        let on = platform.or_else(|| identify::likeliest(file, cfg)).map_or(PC, |p| p.id.as_str());
        let about = Described { title, year, external_ids, ..Default::default() };
        let id = d.item_id.clone().unwrap_or_else(|| game_id(on, &about));
        let sha1 = read.held.hashes.as_ref().map(|h| h.sha1.as_str());
        let known =
            |g: &&GameRecord| sha1.is_some_and(|s| g.sha1.as_deref() == Some(s)) || g.is(&id, &about.external_ids);
        let is = |g: &GameRecord| {
            let titled = match g.is_owned() {
                true => palantarr_titles::same_title(&g.about.title, &about.title),
                false => same_game(&g.about.title, &about.title),
            };
            titled
                && g.about.year.zip(about.year).is_none_or(|(ours, theirs)| ours == theirs)
                && platform.is_none_or(|p| g.on(&p.id))
        };
        let says = Says {
            external_ids: about.external_ids.clone(),
            year: about.year,
            releases: palantarr_manager::names_of(d, file),
        };
        let whole = || wholly_named(&kept, &item.name).filter(|g| platform.is_none_or(|p| g.on(&p.id)));
        let whose = match (kept.iter().find(known), picked) {
            (Some(g), _) => Whose::One(g),
            (None, Some(c)) => picked_among(&kept, c, is).map_or(Whose::NoOne, Whose::One),
            (None, None) => whole().map_or_else(|| says.whose(&kept, is), Whose::One),
        };
        let rec = match whose {
            Whose::One(g) => g.clone(),
            Whose::Several(games) => {
                ask_which(self, file, &games).await;
                return Ok(None);
            }
            Whose::NoOne => GameRecord {
                id,
                about,
                platform: on.to_owned(),
                status: "downloading".into(),
                monitored: true,
                updated_at: Utc::now().to_rfc3339(),
                ..Default::default()
            },
        };
        Ok(Some((rec, found)))
    }

    /// [`Self::import_file_with`], the files `read` already; what only adds
    /// to a game that's here is put beside it. With `may_hold`, a file that
    /// doesn't read as the game surely enough waits for a person instead
    /// ([`palantarr_manager::weigh_import`]): none. What the file may be, when it's been `found` already; else
    /// it's identified here.
    async fn import_read(
        &self,
        cfg: &GamesConfig,
        read: &Read,
        rec: GameRecord,
        may_hold: bool,
        found: Option<Vec<Candidate>>,
    ) -> Result<Option<GameRecord>, PluginError> {
        let src_path = &read.brought.file();
        let asked = rec.about.candidate(MEDIA_TYPE);
        let title = rec.about.title.clone();
        let doubt = Doubt::of_import(&asked, src_path, found, |item| {
            identify::identify_with(item, Some(&read.held), &read.dats, std::slice::from_ref(&rec), cfg)
        })
        .await;
        let Some(doubts) = doubt.weighed(ID, &title, asked, src_path, may_hold, &self.history).await else {
            return Ok(None);
        };
        let to = rec.file_path.clone().unwrap_or_default();
        if let Some(kind) = sets::adds(&src_path.to_string_lossy(), &to).filter(|_| !to.is_empty()) {
            return Box::pin(self.import_beside(cfg, src_path, rec, &to, kind)).await.map(Some);
        }

        let ext = src_path.extension().and_then(|e| e.to_str()).unwrap_or("bin").to_ascii_lowercase();
        let platform_folder = folder_for(cfg, &rec.platform).await?;

        let quality = palantarr_titles::quality::label_of(&src_path.file_name().unwrap_or_default().to_string_lossy());
        let ctx = palantarr_file_ops::TemplateContext::new()
            .with("platform", platform_folder)
            .with("title", &rec.about.title)
            .with_opt("year", rec.about.year.map(|y| y.to_string()))
            .with("quality", &quality)
            .with("ext", &ext);

        let (with, kinds): (Vec<_>, Vec<_>) = read.brought.others().unzip();
        let placing = cfg.placing(&ctx, src_path);
        let (mut placed, others) =
            placing.place_with(&self.history, &title, &with, |at| self.held_by(cfg, &rec, at)).await?;
        // A game kept already holding that file is this one.
        let (mut rec, gone) = one_holding(rec, &self.games.list().await?, &placed.path);
        rec.quality = Some(quality);
        let known = with.iter().position(|w| *w == read.brought.known()).map_or(&placed.path, |i| &others[i].path);
        let bytes = Bytes::placed(&Path::new(&cfg.library_root).join(known), read.held.hashes.clone()).await;
        placed.size_bytes = bytes.stamp.map(|(size, _)| size);
        let files = others.into_iter().zip(kinds).map(|(p, kind)| GameFile {
            path: p.path,
            kind: kind.to_owned(),
            size_bytes: p.size_bytes,
        });
        let had = std::mem::replace(&mut rec.files, files.collect());
        rec.brought = rec.files.iter().filter(|f| !is_part(&f.kind)).cloned().collect();
        rec.took(bytes);
        rec.asset_types = palantarr_manager::assets::file_types(&placed.path, read.held.archive.as_deref());
        if let Some((dir, wanted)) = crate::gamelist::box_art(&placed.path) {
            let ids = rec.grabs.art_ids(&rec.about.external_ids);
            let title = palantarr_manager::art::Titled::by_ids(MEDIA_TYPE, &ids);
            palantarr_manager::art::fetch(&title, &cfg.library_root, &dir, &[wanted]).await;
        }
        let (art, unlisted) = listed(cfg, &placed.path, &rec.about).await;
        rec.about.art = art;
        if let Some(why) = unlisted {
            self.history.record_failure(&title, format!("Couldn't add it to its gamelist: {why}")).await;
        }
        for id in gone {
            self.games.delete(&id).await?;
        }
        // What the file replaced can't do without goes with it; the rest
        // stays beside the new one.
        let (parts, rest): (Vec<_>, Vec<_>) = had.into_iter().partition(|f| is_part(&f.kind));
        let mut rec = rec.with_files(rest);
        rec.files.retain(|f| f.path != placed.path);
        let rec = self.games.file_placed(&self.history, cfg.shelves(), rec, &placed, &doubts).await?;
        let parts: Vec<String> = parts.into_iter().map(|f| f.path).filter(|p| !rec.has(p)).collect();
        if let Err(e) = self.games.recycle(cfg.shelves(), &rec.id, parts).await {
            self.history.record_failure(&title, format!("Couldn't recycle the rest of what was replaced: {e}")).await;
        }
        tracing::info!(id = %rec.id, dest = %placed.path, method = ?placed.method, "imported game file");

        rec.about
            .announce(&cfg.library_root, MEDIA_TYPE, &rec.id, &placed.path, rec.quality.clone(), rec.size_bytes)
            .await;

        Ok(Some(rec))
    }
}

impl Games {
    /// `src`, a `kind` of file that adds to the game `rec`, put beside its
    /// file `to`.
    async fn import_beside(
        &self,
        cfg: &GamesConfig,
        src: &Path,
        mut rec: GameRecord,
        to: &str,
        kind: &str,
    ) -> Result<GameRecord, PluginError> {
        let title = rec.about.title.clone();
        let placed = match cfg.shelves().place_beside(to, src).await {
            Ok(placed) => placed,
            Err(e) => {
                let why = format!("Couldn't import {}: {e}", src.display());
                self.history.record_failure(&title, why).await;
                return Err(e);
            }
        };
        rec.files.retain(|f| f.path != placed.path);
        let added = GameFile { path: placed.path.clone(), kind: kind.to_owned(), size_bytes: placed.size_bytes };
        rec.files.push(added.clone());
        rec.brought.retain(|f| f.path != added.path);
        rec.brought.push(added);
        // Its file's own release stays what it was.
        rec.grabs = rec.grabs.held(true);
        rec.status = palantarr_manager::standing(true, false).into();
        if let Err(e) = Judge::new(MEDIA_TYPE).settle(&mut rec).await {
            self.history.record_failure(&title, format!("Couldn't judge its quality: {e}")).await;
        }
        self.games.put(&rec).await?;
        self.history.imported(&title, None, &placed, &[]).await;
        Ok(rec)
    }

    /// The game kept, another than `rec` ([`GameRecord::may_be`]), whose
    /// file is at `at` in the library.
    async fn held_by(&self, cfg: &GamesConfig, rec: &GameRecord, at: String) -> Result<Option<String>, PluginError> {
        let kept = self.games.list().await?;
        let others = kept.iter().filter(|g| g.id != rec.id && !g.may_be(rec));
        let files = others.flat_map(|g| {
            let all = g.file_path.as_deref().into_iter().chain(g.files.iter().map(|f| f.path.as_str()));
            all.map(|path| (path, format!("{} ({})", g.about.title, g.id)))
        });
        palantarr_manager::holder_of(&cfg.library_root, &at, files.collect()).await
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The library's folder for `platform`'s games, found on a blocking thread.
async fn folder_for(cfg: &GamesConfig, platform: &str) -> Result<String, PluginError> {
    let (own, root, id) = (cfg.own.clone(), cfg.library_root.clone(), platform.to_owned());
    let found = palantarr_manager::off_runtime(move || own.folder_in(Path::new(&root), &id)).await?;
    Ok(found.unwrap_or_else(|| if platform.is_empty() { PC } else { platform }.to_owned()))
}

/// Adds the game placed at `placed` to its system's gamelist, as `about`
/// says: its art there, if any, and why it couldn't be added.
async fn listed(
    cfg: &GamesConfig,
    placed: &str,
    about: &palantarr_manager::Described,
) -> (Option<String>, Option<String>) {
    let (lib, placed, about) = (cfg.library_root.clone(), placed.to_owned(), about.clone());
    palantarr_sdk::runtime::blocking(move || {
        let unlisted = crate::gamelist::add(&lib, &placed, &about).err().map(|e| e.to_string());
        let art = crate::gamelist::system_of(&placed)
            .and_then(|system| crate::gamelist::art_of(&lib, &placed, &crate::gamelist::read(&lib, system)));
        (art, unlisted)
    })
    .await
    .unwrap_or_else(|e| (None, Some(e.to_string())))
}

#[cfg(test)]
mod tests {
    use palantarr_manager::Scans as _;
    use palantarr_sdk::testing::{FakeServer, TempDir};

    use super::*;

    /// Nor is it taken for the one of its name that's here already.
    #[tokio::test]
    async fn an_addition_whose_size_cant_be_read_is_a_failure_and_the_rest_go_on() {
        FakeServer::serving(async {
            let tmp = TempDir::new("addition-unread");
            let library = tmp.path().join("library");
            std::fs::create_dir_all(library.join("switch")).expect("a folder");
            std::fs::write(library.join("switch/Orbit Racer.nsp"), b"game").expect("a file");
            let cfg = GamesConfig { library_root: library.to_string_lossy().into_owned(), ..GamesConfig::default() };
            let games = Games::default();
            games.scan_library_with(&cfg).await.expect("a scan");
            let addition = |name: &str| {
                let at = tmp.path().join(name);
                std::fs::write(&at, name).expect("a file");
                at
            };
            let update = addition("Orbit Racer (Update).nsp");
            let add = async |waiting: Vec<PathBuf>| {
                let mut summary = ScanSummary::default();
                games.import_additions(&cfg, waiting, &mut summary).await.expect("they're gone through");
                summary
            };
            assert_eq!(add(vec![update.clone()]).await.imported_downloads, 1);

            // One of its name is here, of no known size: that's no match for it.
            let mut game = games.games.list().await.expect("the games").remove(0);
            game.files.iter_mut().chain(&mut game.brought).for_each(|f| f.size_bytes = None);
            games.games.put(&game).await.expect("kept");
            // Gone since its folder was read.
            if update.exists() {
                std::fs::remove_file(&update).expect("removed");
            }
            let said = add(vec![update, addition("Orbit Racer (DLC).nsp")]).await;
            assert_eq!((said.failures.len(), said.imported_downloads, said.skipped.len()), (1, 1, 0), "{said:?}");
            assert!(said.failures[0].contains("Orbit Racer (Update).nsp: "), "{said:?}");
        })
        .await;
    }
}
