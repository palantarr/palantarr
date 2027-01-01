//! A game's other copies, and one of them taken as its file.

use std::path::Path;

use palantarr_manager::hash::stamp_of;
use palantarr_manager::{Bytes, Judge, Keyed as _, OfBytes as _, TitleCopy};
use palantarr_sdk::runtime::PluginError;
use palantarr_titles::quality::label_of;

use crate::record::GameFile;
use crate::sets::{self, File, Set};
use crate::together::{files_of, known_by, named};
use crate::{GameRecord, Games, GamesConfig, MEDIA_TYPE, held_as};

impl Games {
    /// The copies game `id` has besides the one it opens.
    pub(crate) async fn copies_of(&self, cfg: &GamesConfig, id: &str) -> Result<Vec<TitleCopy>, PluginError> {
        let rec = self.games.kept(id).await?;
        let Some((set, held)) = whole(cfg, &rec).await? else { return Ok(vec![]) };
        let size = |path: &str| rec.files.iter().find(|f| f.path == path).and_then(|f| f.size_bytes);
        let others = set.editions.iter().enumerate().filter(|(i, _)| *i != held);
        let copy = |(_, edition): (usize, &Vec<sets::Member>)| TitleCopy {
            path: edition[0].0.clone(),
            with: edition.iter().skip(1).map(|(path, _)| path.clone()).collect(),
            size_bytes: edition.iter().map(|(path, _)| size(path)).sum(),
        };
        Ok(others.map(copy).collect())
    }

    /// Has the copy of game `id` whose first file is at `path` be the one it
    /// opens: a person's pick. Its hashes are the next scan's to read.
    pub(crate) async fn open_copy(&self, cfg: &GamesConfig, id: &str, path: &str) -> Result<(), PluginError> {
        let _held = self.games.held(id).await?;
        let rec = self.games.kept(id).await?;
        let of = |set: &Set| set.editions.iter().position(|e| e[0].0 == path);
        let found = whole(cfg, &rec).await?.and_then(|(set, _)| Some((of(&set)?, set)));
        let (copy, set) = found.ok_or_else(|| PluginError::BadRequest(format!("{path} is no copy of {id}")))?;

        let root = Path::new(&cfg.library_root);
        let mut files = files_of(root, set.beside(copy), &Default::default()).await;
        if stamp_of(&root.join(path)).await.is_none() {
            return Err(PluginError::BadRequest(format!("{path} isn't there any more: scan the library again")));
        }
        let taken: Vec<&str> = set.paths().collect();
        files.extend(rec.files.iter().filter(|f| !taken.contains(&f.path.as_str())).cloned());
        let size = |path: &str| files.iter().find(|f: &&GameFile| f.path == path).and_then(|f| f.size_bytes);
        let known = root.join(known_by(&set.editions[copy], size));
        let inside = held_as(root.join(path), None).await.archive;

        let had = rec.file_path.clone().unwrap_or_default();
        let grabs = palantarr_manager::Grabs { picked: true, ..rec.grabs.clone().held(false) };
        let mut rec = GameRecord {
            quality: Some(label_of(path)),
            grabs,
            asset_types: palantarr_manager::assets::file_types(path, inside.as_deref()),
            file_path: Some(path.to_owned()),
            files,
            dat_match: None,
            ..rec
        };
        rec.took(Bytes { stamp: stamp_of(&known).await, ..Default::default() });
        Judge::new(MEDIA_TYPE).settle(&mut rec).await?;
        let rec = rec.touched();
        self.games.put(&rec).await?;
        self.history
            .append(
                "picked",
                &rec.about.title,
                rec.quality.clone(),
                Some(format!("{path} is opened in place of {had}")),
            )
            .await;
        Ok(())
    }
}

/// The files of `rec` put together ([`sets::of`]), and which of the copies is
/// the one it opens; none without a file.
async fn whole(cfg: &GamesConfig, rec: &GameRecord) -> Result<Option<(Set, usize)>, PluginError> {
    let Some(file) = rec.file_path.as_deref() else { return Ok(None) };
    let paths = || std::iter::once(file).chain(rec.files.iter().map(|f| f.path.as_str()));
    let names = named(Path::new(&cfg.library_root), paths()).await?;
    let files: Vec<File> = paths()
        .map(|path| {
            let root = path.split_once('/').map_or("", |(first, _)| first);
            let mut file = File::at(path, root, Some(&rec.about.title), &[]);
            (file.platform, file.owner) = (Some(rec.platform.clone()), Some(rec.id.clone()));
            file.names = names.get(path).cloned().unwrap_or_default();
            file
        })
        .collect();
    let holding = |set: Set| Some((set.editions.iter().position(|e| e.iter().any(|(p, _)| p == file))?, set));
    Ok(sets::of(&files).into_iter().find_map(holding).map(|(at, set)| (set, at)))
}
