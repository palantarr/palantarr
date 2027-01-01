//! The platform a file's tag names, among those configured.

use std::path::Path;

use palantarr_manager::Keyed;
use palantarr_manager::file_tags::{self, FileRecord};
use palantarr_sdk::runtime::PluginError;
use palantarr_titles::platform::named;

use crate::identify::by_extension;
use crate::names::match_platform_for_rel;
use crate::{GameRecord, GameSettings, Games, GamesConfig, PC, PlatformConfig};

/// The tag of a game's platform: `platform:<id>`, its field's id.
pub const PLATFORM: &str = "platform";

/// The platform the file kept as `record`, in the `folder` of a platform or
/// of none, is for: the one a person said; else the one it's tagged, but in
/// a folder set aside for a platform of the owner's own, which no tag could
/// name; else its folder's. In no platform's folder, only a person's word or
/// the file's own bytes make it a game's, never its extension alone. A tag
/// naming none configured says nothing.
pub fn platform_of<'a>(
    own: &'a GameSettings,
    folder: Option<&'a PlatformConfig>,
    record: Option<&FileRecord>,
) -> Option<&'a PlatformConfig> {
    let said = record.and_then(|r| {
        let (tag, corrected) = r.said(PLATFORM)?;
        (folder.is_some() || r.is_certain(PLATFORM)).then_some(())?;
        Some((own.platform_for_folder(tag)?, corrected))
    });
    let owners = folder.is_some_and(|p| named(&p.id).is_none() && named(&p.name).is_none());
    match said {
        Some((tagged, corrected)) if corrected || !owners => Some(tagged),
        _ => folder,
    }
}

/// The platform of the library's file at `rel`, kept as `record`: what
/// [`platform_of`] says; else, in a platform's folder that keeps no such
/// files, the one other platform that does (a `.gbc` among `.gb`s). Never
/// [`PC`] by that: a program beside a game is no game of its own.
pub(crate) fn platform_at<'a>(
    cfg: &'a GamesConfig,
    rel: &Path,
    record: Option<&FileRecord>,
) -> Option<&'a PlatformConfig> {
    platform_of(&cfg.own, match_platform_for_rel(cfg, rel), record).or_else(|| {
        let mut folders = rel.parent()?.iter();
        cfg.own.platform_for_folder(folders.next()?.to_str()?)?;
        by_extension(rel.extension()?.to_str()?.to_ascii_lowercase().as_str().into(), None, cfg).filter(|p| p.id != PC)
    })
}

impl Games {
    /// The game `id`, whose file at `path` a person said something of, on
    /// the platform it's for now. Its id and its file stay as they are.
    pub(crate) async fn platform_corrected(&self, cfg: &GamesConfig, id: &str, path: &str) -> Result<(), PluginError> {
        let _held = self.games.held(id).await?;
        let Some(game) = self.games.get(id).await?.filter(|g| g.file_path.as_deref() == Some(path)) else {
            return Ok(());
        };
        let tagged = file_tags::record(path).await?;
        match platform_at(cfg, Path::new(path), tagged.as_ref()) {
            Some(p) if p.id != game.platform => {
                self.games.put(&GameRecord { platform: p.id.clone(), ..game }.touched()).await
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::{FileTag, TaggedFile, file_tag};
    use serde::Deserialize;

    use super::*;

    fn read() -> u8 {
        file_tag::READ
    }

    #[derive(Deserialize)]
    struct Case {
        case: String,
        folder: Option<String>,
        tag: Option<String>,
        /// How sure the plugin was; by the file's own bytes when not said.
        #[serde(default = "read")]
        confidence: u8,
        #[serde(default)]
        corrected: bool,
        platform: Option<String>,
    }

    #[test]
    fn a_persons_word_then_the_files_then_its_folders() {
        let mut own = GameSettings::default();
        own.platforms.retain(|p| p.id != "wii");
        own.platforms.push(PlatformConfig {
            id: "homebrew".into(),
            name: "Made at home".into(),
            folder: "homebrew".into(),
            extensions: ".nes".into(),
            icon: None,
        });
        let cases: Vec<Case> = serde_json::from_str(include_str!("../tests/tagged_corpus.json")).unwrap();
        let wrong: Vec<String> = cases
            .into_iter()
            .filter_map(|c| {
                let tags: Vec<String> = c.tag.into_iter().collect();
                let corrected = if c.corrected { tags.clone() } else { vec![] };
                let said = |tag: &String| FileTag { tag: tag.clone(), confidence: c.confidence, ..Default::default() };
                let detected = TaggedFile { tags: tags.iter().map(said).collect(), ..Default::default() };
                let detected = (!c.corrected).then_some(detected);
                let record = FileRecord { tags, corrected, detected, ..Default::default() };
                let folder = c.folder.as_deref().and_then(|f| own.platform_for_folder(f));
                let got = platform_of(&own, folder, Some(&record)).map(|p| p.id.clone());
                (got != c.platform).then(|| format!("{}: {got:?}", c.case))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}
