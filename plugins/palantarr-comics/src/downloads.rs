//! Importing finished downloads: each comic file identified, placed in the
//! library and kept, a doubted one held for a person.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::Utc;
use palantarr_manager::hash::hash_file;
use palantarr_manager::{Bytes, Described, Doubt, Imports, Keeper, OfBytes, Says, Whose, ask_which, picked_among};
use palantarr_sdk::{Candidate, Download, runtime::PluginError};
use palantarr_titles::comic;

use crate::record::issue_of_another_year;
use crate::scan::Issue;
use crate::{ComicRecord, Comics, ComicsConfig, ID, MEDIA_TYPE, identify};

impl Imports for Comics {
    type Imported = ComicRecord;

    /// A comic's file.
    fn imports(file: &Path) -> bool {
        comic::is_comic_file(file)
    }

    /// Imports finished download `d`'s comic file: for the comic its client
    /// names, else the one kept that the file is identified as, else a new
    /// one. That comic; none if it holds no comic file, or it waits for a
    /// person.
    async fn import_finished(&self, cfg: &ComicsConfig, d: &Download) -> Result<Option<ComicRecord>, PluginError> {
        let Some(local) = palantarr_manager::download_path(d) else { return Ok(None) };
        let Some(file) = palantarr_manager::downloaded_one(&local, Self::imports).await? else {
            return Ok(None);
        };
        // A person's pick is imported as it; otherwise a doubted file waits.
        let settled = palantarr_manager::blind::identified_as(d, MEDIA_TYPE).is_some();
        if let Some(id) = &d.item_id
            && let Some(mut existing) = self.comics.get(id).await?
        {
            existing.grabs.picked = settled;
            return self.import_file(cfg, &file, existing, !settled, None).await;
        }
        let kept = self.comics.list().await?;
        // What the file was identified as, weighed again once it's named.
        let picked = palantarr_manager::blind::identified_as(d, MEDIA_TYPE);
        let (named, found) = match picked {
            Some(picked) => (Some(picked.clone()), None),
            None => {
                let roots = cfg.roots();
                let archives = identify::archives(vec![file.clone()]).await;
                let found = Doubt::candidates_of(MEDIA_TYPE, &(file.clone(), BTreeMap::new()), |item| {
                    identify::identify(item, &archives, &kept, &roots)
                })
                .await;
                (found.first().cloned(), Some(found))
            }
        };
        // Nothing in the file named it: the names the download goes by.
        let issue = match named {
            Some(c) => Issue::of(Some(c), &file),
            None => palantarr_manager::release_names(d)
                .map(|n| Issue::of(None, Path::new(n)))
                .find(|i| !i.series.is_empty())
                .unwrap_or_else(|| Issue::of(None, &file)),
        };
        let is = |c: &ComicRecord| c.is(&issue) && issue.agrees(c);
        let says = Says {
            external_ids: issue.external_ids.clone(),
            year: issue.year,
            releases: palantarr_manager::names_of(d, &file),
        };
        let whose = match picked {
            Some(c) => picked_among(&kept, c, is).map_or(Whose::NoOne, Whose::One),
            // One of its name but not its year is asked about as it's
            // imported ([`Self::import_file`]).
            None => match says.whose(&kept, is) {
                Whose::NoOne => issue_of_another_year(&kept, &issue).map_or(Whose::NoOne, Whose::One),
                whose => whose,
            },
        };
        let mut rec = match whose {
            Whose::One(k) => k.clone(),
            Whose::Several(comics) => {
                ask_which(self, &file, &comics).await;
                return Ok(None);
            }
            Whose::NoOne => ComicRecord {
                id: d.item_id.clone().unwrap_or_else(|| issue.id()),
                about: Described {
                    title: issue.title(),
                    year: issue.year,
                    external_ids: issue.external_ids.clone(),
                    ..Default::default()
                },
                series: issue.series,
                volume: issue.volume,
                number: issue.number,
                status: "downloading".into(),
                monitored: true,
                updated_at: Utc::now().to_rfc3339(),
                ..Default::default()
            },
        };
        rec.grabs.picked = settled;
        self.import_file(cfg, &file, rec, !settled, found).await
    }
}

impl Comics {
    /// Imports a comic file into `cfg.library_root` where its rename
    /// template says, keeps it as `rec`'s file, and emits
    /// `media.available`. What the file disagrees with is said in its
    /// history.
    pub async fn import_file_with(
        &self,
        cfg: &ComicsConfig,
        src: &Path,
        rec: ComicRecord,
    ) -> Result<ComicRecord, PluginError> {
        palantarr_manager::unheld(self.import_file(cfg, src, rec, false, None).await?)
    }

    /// [`Self::import_file_with`]; with `may_hold`, a file that doesn't
    /// read as the comic surely enough waits for a person instead
    /// ([`palantarr_manager::held`]): none. What the file may be, when
    /// it's been `found` already; else it's identified here.
    pub(crate) async fn import_file(
        &self,
        cfg: &ComicsConfig,
        src: &Path,
        mut rec: ComicRecord,
        may_hold: bool,
        found: Option<Vec<Candidate>>,
    ) -> Result<Option<ComicRecord>, PluginError> {
        let roots = cfg.roots();
        let archives = identify::archives(vec![src.to_path_buf()]).await;
        let asked = Self::candidate(&rec);
        let title = rec.about.title.clone();
        let doubt = Doubt::of_import(&asked, src, found, |item| {
            identify::identify(item, &archives, std::slice::from_ref(&rec), &roots)
        })
        .await
        .minding_year();
        let Some(doubts) = doubt.weighed(ID, &title, asked, src, may_hold, &self.history).await else {
            return Ok(None);
        };

        let hashed = hash_file(src.to_path_buf())
            .await
            .map_err(|e| PluginError::Upstream(format!("failed to read {}: {e}", src.display())))?;
        rec = rec.with_archive(archives.get(src));
        let quality = palantarr_titles::quality::label_of(&src.file_name().unwrap_or_default().to_string_lossy());
        rec.quality = Some(quality.clone());

        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("cbz").to_ascii_lowercase();
        let ctx = palantarr_file_ops::TemplateContext::new()
            .with("series", &rec.series)
            .with("title", &rec.about.title)
            .with_opt("volume", rec.volume.map(|v| v.to_string()))
            .with_opt("number", rec.number.clone())
            .with_opt("year", rec.about.year.map(|y| y.to_string()))
            .with_opt("publisher", rec.publisher.clone())
            .with("quality", &quality)
            .with("ext", &ext);
        let placed = self.comics.place(&self.history, cfg.placing(&ctx, src), &rec).await?;
        rec.took(Bytes::placed(&Path::new(&cfg.library_root).join(&placed.path), Some(hashed)).await);
        rec.about.art = self.art_of(cfg, &rec.about.title, &placed.path, true).await;
        let rec = self.comics.file_placed(&self.history, cfg.shelves(), rec, &placed, &doubts).await?;
        tracing::info!(id = %rec.id, dest = %placed.path, method = ?placed.method, "imported comic file");

        rec.about
            .announce(&cfg.library_root, MEDIA_TYPE, &rec.id, &placed.path, rec.quality.clone(), placed.size_bytes)
            .await;
        Ok(Some(rec))
    }
}
