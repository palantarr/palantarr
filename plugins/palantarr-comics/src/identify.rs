//! `identify`: what a file or release is, if it's a comic book. From the
//! file alone, keyless: its ComicInfo, its name, the folders inside it
//! (its pages') and above it, its pages; then the type its history gives,
//! catalogue ids already known and the library.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use palantarr_manager::{Named, Weighed, path};
use palantarr_probe::Archive;
use palantarr_sdk::{Candidate, IdentifyItem};
use palantarr_titles::comic::{self, ParsedComic};

use crate::record::issue_among;
use crate::scan::Issue;
use crate::{ComicRecord, Comics, ComicsConfig, MEDIA_TYPE};

impl palantarr_manager::Identifies for Comics {
    /// Each file, its archive read, among the comics kept.
    async fn identified_with(
        &self,
        cfg: &ComicsConfig,
        payload: serde_json::Value,
    ) -> Result<palantarr_sdk::Identified, palantarr_sdk::runtime::PluginError> {
        let library = self.comics.list().await?;
        let roots = cfg.roots();
        let asked = serde_json::from_value::<palantarr_sdk::IdentifyRequest>(payload.clone());
        let paths = asked.into_iter().flat_map(|a| a.items).filter_map(|i| i.path.map(PathBuf::from));
        let archives = archives(paths.collect()).await;
        palantarr_manager::identify(payload, |item| identify(item, &archives, &library, &roots)).await
    }
}

/// The archive each of `paths` is, by its path (those that aren't one, or
/// can't be read, left out): read on a blocking thread.
pub async fn archives(paths: Vec<PathBuf>) -> HashMap<PathBuf, Archive> {
    let read = |p: PathBuf| {
        let a = palantarr_probe::archive(&p).ok().flatten()?;
        Some((p, a))
    };
    palantarr_sdk::runtime::blocking(move || paths.into_iter().filter_map(read).collect()).await.unwrap_or_default()
}

/// What `item` may be, if a comic: its archive, among `archives` by its
/// path ([`archives`]), if it has one ([`identify_with`]).
pub fn identify(
    item: &IdentifyItem,
    archives: &HashMap<PathBuf, Archive>,
    library: &[ComicRecord],
    roots: &[PathBuf],
) -> Option<Candidate> {
    let archive = item.path.as_deref().and_then(|p| archives.get(Path::new(p)));
    identify_with(item, archive, library, roots)
}

/// What `item` may be, if a comic; `archive` is what its file holds,
/// `library` the comics kept, and `roots` the manager's folders, which name
/// no comic.
pub fn identify_with(
    item: &IdentifyItem,
    archive: Option<&Archive>,
    library: &[ComicRecord],
    roots: &[PathBuf],
) -> Option<Candidate> {
    let own = comic::parse(&item.name);
    let info = archive.and_then(|a| a.comic_info.as_ref());
    let pages = archive.map(pages);
    let a_video = palantarr_titles::is_video_file(Path::new(&item.name));
    let reads = !a_video
        && (comic::is_comic_file(Path::new(&item.name))
            || info.is_some()
            || pages.is_some_and(|p| p > 0)
            || own.number.is_some());
    let mut w = Weighed::start(item, MEDIA_TYPE, reads, "not a comic book's file")?;

    let inside = archive.map(|a| path::inside(&a.entries)).unwrap_or_default();
    let above = [inside, path::above_item(item, roots)].concat();
    let name = named(&own);
    let embedded = info.and_then(|i| {
        let series = i.series.clone()?;
        let ids = i.web.as_deref().map(comic::web_ids).unwrap_or_default();
        Some(Named { title: series, year: i.year, external_ids: ids })
    });
    let named = match embedded {
        Some(e) => w.embedded("ComicInfo", e, name, &above, |f| Some(self::named(&comic::parse(f)))),
        None => w.named(name, &above, |f| Some(self::named(&comic::parse(f))))?,
    };

    // Its issue: as its ComicInfo says, else its name, else the folder its
    // pages are in, else a folder above naming its series (a release's).
    // Its volume: as those say, else a folder above it.
    let folders: Vec<ParsedComic> = above.iter().map(|a| comic::parse(&a.name)).collect();
    let mut inner = above.iter().zip(&folders).filter(|(a, _)| a.up == 0).map(|(_, f)| f);
    let mut naming = folders.iter().filter(|f| palantarr_titles::same_title(&f.series, &named.title));
    let number = info
        .and_then(|i| i.number.as_deref().and_then(comic::number))
        .or_else(|| own.number.clone())
        .or_else(|| inner.find_map(|f| f.number.clone()))
        .or_else(|| naming.find_map(|f| f.number.clone()));
    let volume = info
        .and_then(|i| i.volume.as_deref()?.trim().parse().ok())
        .or(own.volume)
        .or_else(|| folders.iter().find_map(|f| f.volume));
    if let Some(n) = &number {
        w.signal("number", format!("issue {n}"), 10);
    }
    match pages {
        Some(0) => w.signal("pages", "no pages in it", -30),
        Some(p) => w.signal("pages", format!("{p} pages"), 10),
        None => {}
    }
    let parts = part(volume, number.as_deref()).into_iter().collect();
    Some(w.candidate(item, MEDIA_TYPE, named, parts, Default::default(), |n| {
        let (series, external_ids) = (n.title.clone(), n.external_ids.clone());
        let rec = issue_among(library, &Issue { series, volume, number: number.clone(), year: n.year, external_ids })?;
        Some(Named { title: rec.series.clone(), year: rec.about.year, external_ids: rec.about.external_ids.clone() })
    }))
}

/// A comic's name read as what names it.
fn named(c: &ParsedComic) -> Named {
    Named { title: c.series.clone(), year: c.year, external_ids: c.external_ids.clone() }
}

/// How many pages `archive` holds: its images.
pub fn pages(archive: &Archive) -> u32 {
    archive.entries.iter().filter(|e| palantarr_probe::is_page(&e.name)).count() as u32
}

/// The part of its series an issue is, as a candidate names it: `13`,
/// `v2-13`, or a volume alone, `v2`.
pub fn part(volume: Option<u32>, number: Option<&str>) -> Option<String> {
    match (volume, number) {
        (Some(v), Some(n)) => Some(format!("v{v}-{n}")),
        (None, Some(n)) => Some(n.to_owned()),
        (Some(v), None) => Some(format!("v{v}")),
        (None, None) => None,
    }
}

/// The volume and number a candidate's part names ([`part`]).
pub fn of_part(part: &str) -> (Option<u32>, Option<String>) {
    let volume = |v: &str| v.strip_prefix('v').and_then(|n| n.parse().ok());
    match part.split_once('-') {
        Some((v, n)) if volume(v).is_some() => (volume(v), Some(n.to_owned())),
        _ => match volume(part) {
            Some(v) => (Some(v), None),
            None => (None, Some(part.to_owned())),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_names_its_volume_and_number_and_reads_back() {
        for (v, n, p) in [(Some(2), Some("13"), "v2-13"), (None, Some("1.5"), "1.5"), (Some(1), None, "v1")] {
            assert_eq!(part(v, n).as_deref(), Some(p));
            assert_eq!(of_part(p), (v, n.map(str::to_owned)));
        }
        assert_eq!(part(None, None), None);
    }
}
