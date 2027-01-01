//! The one artwork cache (principle 9): thumbnails of art for titles not
//! held, there or here (wanted, upcoming), kept in [`super::ART_CACHE`]
//! so they show offline. A picture is scaled to [`THUMBNAIL_SIDE`] at most
//! before it's kept, the whole kept to a cap by dropping the one read least
//! lately, and an entry dropped once its title is held (its art then beside
//! its media). Never sent anywhere but this device's own pages.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Cursor,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::SystemTime,
};

use axum::body::Bytes;
use image::{ImageReader, Limits, codecs::jpeg::JpegEncoder};
use palantarr_sdk::sync::{Locked as _, RwLocked as _};

use super::{ItemKey, Listing, Offline, Record};

/// A thumbnail's longest side, in pixels.
pub const THUMBNAIL_SIDE: u32 = 342;
/// A thumbnail's JPEG quality.
const QUALITY: u8 = 80;
/// The most a picture may take, decoded, to be scaled.
const DECODED_MAX: u64 = 128 << 20;
/// A thumbnail's extension, and one being written's.
const JPG: &str = "jpg";
const PARTIAL: &str = "partial";

/// One thumbnail kept: its size, and when it was last read (in reads).
struct Entry {
    size: u64,
    read: u64,
}

/// The thumbnails kept, by their file's name, and the reads so far.
#[derive(Default)]
struct Index {
    entries: HashMap<String, Entry>,
    reads: u64,
}

impl Index {
    /// The next read's turn.
    fn turn(&mut self) -> u64 {
        self.reads += 1;
        self.reads
    }

    fn size(&self) -> u64 {
        self.entries.values().map(|e| e.size).sum()
    }
}

pub(super) struct ArtCache {
    dir: PathBuf,
    cap: u64,
    index: Mutex<Index>,
}

impl ArtCache {
    /// The thumbnails in `dir`, read last in the order they were last
    /// written or read, kept to `cap` at once; one half written is dropped.
    pub(super) fn open(dir: PathBuf, cap: u64) -> ArtCache {
        let mut found: Vec<(SystemTime, String, u64)> = super::entries(&dir).filter_map(|e| found(&e)).collect();
        found.sort();
        let mut index = Index::default();
        for (_, name, size) in found {
            let read = index.turn();
            index.entries.insert(name, Entry { size, read });
        }
        let cache = ArtCache { dir, cap, index: Mutex::new(index) };
        cache.evict(&mut cache.index.locked(), 0);
        cache
    }

    /// Keeps `picture` for `key`, scaled to a thumbnail: whether it was
    /// (not, when even it is larger than the cap); an error, when it can't
    /// be read as a picture or written.
    pub(super) fn keep(&self, key: &str, picture: &[u8]) -> Result<bool, String> {
        let thumbnail = thumbnail(picture)?;
        let size = thumbnail.len() as u64;
        if size > self.cap {
            return Ok(false);
        }
        let name = file_name(key);
        let at = self.dir.join(&name);
        let failed = |e: std::io::Error| format!("write {}: {e}", at.display());
        std::fs::create_dir_all(&self.dir).map_err(failed)?;
        let mut index = self.index.locked();
        index.entries.remove(&name);
        self.evict(&mut index, size);
        let partial = at.with_extension(PARTIAL);
        std::fs::write(&partial, &thumbnail).map_err(failed)?;
        std::fs::rename(&partial, &at).map_err(failed)?;
        let read = index.turn();
        index.entries.insert(name, Entry { size, read });
        Ok(true)
    }

    /// Whether `key` has a thumbnail kept.
    fn has(&self, key: &str) -> bool {
        self.index.locked().entries.contains_key(&file_name(key))
    }

    /// `key`'s thumbnail, if kept: now the one read last.
    pub(super) fn read(&self, key: &str) -> Option<Vec<u8>> {
        let name = file_name(key);
        let mut index = self.index.locked();
        index.entries.get(&name)?;
        let at = self.dir.join(&name);
        match std::fs::read(&at) {
            Ok(bytes) => {
                let read = index.turn();
                if let Some(e) = index.entries.get_mut(&name) {
                    e.read = read;
                }
                // So the order holds when opened again; at worst, it's older.
                let touched = std::fs::File::options().write(true).open(&at);
                if let Err(e) = touched.and_then(|f| f.set_modified(SystemTime::now())) {
                    tracing::debug!(at = %at.display(), error = %e, "a thumbnail read isn't kept as the last one read");
                }
                Some(bytes)
            }
            Err(e) => {
                tracing::warn!(at = %at.display(), error = %e, "a kept thumbnail is gone: kept again when next seen");
                index.entries.remove(&name);
                None
            }
        }
    }

    /// Drops every thumbnail but those of `wanted`'s keys.
    pub(super) fn keep_only(&self, wanted: &HashSet<String>) {
        let wanted: HashSet<String> = wanted.iter().map(|k| file_name(k)).collect();
        let mut index = self.index.locked();
        let unwanted: Vec<String> = index.entries.keys().filter(|n| !wanted.contains(*n)).cloned().collect();
        for name in unwanted {
            self.drop_one(&mut index, &name);
        }
    }

    /// What the thumbnails take.
    pub(super) fn size(&self) -> u64 {
        self.index.locked().size()
    }

    /// Drops the thumbnails read least lately until `more` fits under the cap.
    fn evict(&self, index: &mut Index, more: u64) {
        while index.size() + more > self.cap {
            let Some(oldest) = index.entries.iter().min_by_key(|(_, e)| e.read).map(|(n, _)| n.clone()) else { return };
            self.drop_one(index, &oldest);
        }
    }

    fn drop_one(&self, index: &mut Index, name: &str) {
        index.entries.remove(name);
        let at = self.dir.join(name);
        if let Err(e) = std::fs::remove_file(&at)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(at = %at.display(), error = %e, "a thumbnail couldn't be removed");
        }
    }
}

impl Offline {
    /// Works out again which titles are held neither there nor here, and
    /// drops the thumbnails of any others: the listing or what's kept here
    /// changed.
    pub(super) fn art_held_again(&self) {
        // What's kept, then the listing: the order `items` takes them in.
        let unheld = {
            let kept = self.kept.reading();
            unheld_art(&self.listing.reading(), &kept)
        };
        self.art.keep_only(&unheld);
        *self.unheld_art.writing() = unheld;
    }

    /// Whether the picture at `key` (its address here) is to be kept as a
    /// thumbnail and isn't yet: of a title held neither there nor here.
    pub(crate) fn wants_art(&self, key: &str) -> bool {
        self.unheld_art.reading().contains(key) && !self.art.has(key)
    }

    /// The thumbnail kept of the picture at `key`, if it's of a title not held.
    pub(crate) fn cached_art(&self, key: &str) -> Option<Vec<u8>> {
        self.unheld_art.reading().contains(key).then(|| self.art.read(key)).flatten()
    }

    /// The picture at `key`, passed through from the server: a thumbnail
    /// of it kept, in the background, when [`Offline::wants_art`] it.
    pub(crate) fn art_seen(self: &Arc<Self>, key: String, picture: Bytes) {
        if !self.wants_art(&key) {
            return;
        }
        let me = self.clone();
        tokio::task::spawn_blocking(move || match me.art.keep(&key, &picture) {
            Ok(true) => tracing::debug!(%key, cache_bytes = me.art.size(), "a thumbnail kept of a title not held"),
            Ok(false) => tracing::warn!(%key, "a thumbnail larger than the art cache's cap: not kept"),
            Err(e) => tracing::warn!(%key, error = %e, "a thumbnail couldn't be kept: a placeholder offline"),
        });
    }
}

/// The art of the listing's titles held neither there (`available`) nor
/// here (kept), by its address here ([`art_key`]); art a held title shares
/// is held.
fn unheld_art(listing: &Listing, kept: &BTreeMap<ItemKey, Record>) -> HashSet<String> {
    let (mut held, mut unheld) = (HashSet::new(), HashSet::new());
    for i in &listing.items {
        let into = if i.item.available || kept.contains_key(&ItemKey::of(i)) { &mut held } else { &mut unheld };
        into.extend(i.item.image.iter().chain(i.item.artwork.values()).filter_map(|u| art_key(u)));
    }
    for e in &listing.calendar {
        let into = if e.item.available { &mut held } else { &mut unheld };
        into.extend(e.item.image.iter().filter_map(|u| art_key(u)));
    }
    unheld.retain(|k| !held.contains(k));
    unheld
}

/// The address an image is passed through at here (a plugin's image,
/// `/api/v1/plugins/{plugin}/images/...`, without its query): the key its
/// thumbnail is kept by. None, for art elsewhere.
pub(crate) fn art_key(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    path.starts_with("/api/v1/plugins/").then(|| path.to_owned())
}

/// A thumbnail found in the folder: when it was last written or read, its
/// name and size. One half written is removed.
fn found(e: &std::fs::DirEntry) -> Option<(SystemTime, String, u64)> {
    let path = e.path();
    let extension = path.extension().and_then(|x| x.to_str());
    if extension == Some(PARTIAL) {
        palantarr_sdk::disk::discard(&path);
        return None;
    }
    if extension != Some(JPG) {
        return None;
    }
    let meta = match e.metadata() {
        Ok(meta) => meta,
        Err(e) => {
            tracing::warn!(at = %path.display(), error = %e, "a kept thumbnail can't be looked at: kept again when next seen");
            return None;
        }
    };
    if !meta.is_file() {
        return None;
    }
    Some((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), e.file_name().to_str()?.to_owned(), meta.len()))
}

/// `picture` (JPEG, PNG or WebP) as a JPEG of [`THUMBNAIL_SIDE`] at most,
/// never made larger.
pub(super) fn thumbnail(picture: &[u8]) -> Result<Vec<u8>, String> {
    let mut reader = ImageReader::new(Cursor::new(picture)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(DECODED_MAX);
    reader.limits(limits);
    let full = reader.decode().map_err(|e| format!("not a picture read here: {e}"))?;
    let small = if full.width().max(full.height()) > THUMBNAIL_SIDE {
        full.thumbnail(THUMBNAIL_SIDE, THUMBNAIL_SIDE)
    } else {
        full
    };
    let mut out = Cursor::new(vec![]);
    image::DynamicImage::ImageRgb8(small.to_rgb8())
        .write_with_encoder(JpegEncoder::new_with_quality(&mut out, QUALITY))
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// The file `key`'s thumbnail is kept in.
fn file_name(key: &str) -> String {
    use sha2::Digest as _;
    format!("{}.{JPG}", hex::encode(sha2::Sha256::digest(key.as_bytes())))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use palantarr_sdk::{CalendarEntry, FromPlugin, Item};

    use super::*;

    /// A picture `width` by `height`, as PNG.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let picture = image::RgbImage::from_fn(width, height, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 7]));
        let mut out = std::io::Cursor::new(vec![]);
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn files(dir: &Path) -> usize {
        std::fs::read_dir(dir).map(Iterator::count).unwrap_or(0)
    }

    #[test]
    fn a_full_size_image_is_scaled_to_a_thumbnail_before_it_is_kept() {
        let tmp = palantarr_sdk::testing::TempDir::new("art-cache-scaled");
        let cache = ArtCache::open(tmp.path().to_path_buf(), 10 << 20);
        let full = png(1000, 1500);
        assert!(cache.keep("/poster/1", &full).unwrap());
        let kept = cache.read("/poster/1").unwrap();
        assert_eq!(image::guess_format(&kept).unwrap(), image::ImageFormat::Jpeg);
        let thumbnail = image::load_from_memory(&kept).unwrap();
        assert_eq!((thumbnail.width(), thumbnail.height()), (228, 342));
        // A small one is never made larger.
        assert!(cache.keep("/poster/2", &png(100, 150)).unwrap());
        let small = image::load_from_memory(&cache.read("/poster/2").unwrap()).unwrap();
        assert_eq!((small.width(), small.height()), (100, 150));
        // One that isn't a picture isn't kept.
        assert!(cache.keep("/poster/3", b"not a picture").is_err());
        assert!(cache.read("/poster/3").is_none());
    }

    #[test]
    fn the_artwork_copy_stays_under_its_cap() {
        let tmp = palantarr_sdk::testing::TempDir::new("art-cache-cap");
        let dir = tmp.path().join("cache");
        let one = {
            let probe = ArtCache::open(tmp.path().join("probe"), 10 << 20);
            probe.keep("probe", &png(1000, 1500)).unwrap();
            probe.size()
        };
        let cap = one * 3 + one / 2;
        let cache = ArtCache::open(dir.clone(), cap);
        for n in 0..3 {
            assert!(cache.keep(&format!("/poster/{n}"), &png(1000, 1500)).unwrap());
        }
        // Read lately: kept over the two read least lately.
        assert!(cache.read("/poster/0").is_some());
        for n in 3..5 {
            assert!(cache.keep(&format!("/poster/{n}"), &png(1000, 1500)).unwrap());
        }
        assert!(cache.size() <= cap, "{} over {cap}", cache.size());
        let kept: Vec<bool> = (0..5).map(|n| cache.read(&format!("/poster/{n}")).is_some()).collect();
        assert_eq!(kept, [true, false, false, true, true]);
        assert_eq!(files(&dir), 3);
        // Opened again, the same, and kept to a smaller cap at once.
        let again = ArtCache::open(dir.clone(), one * 2);
        assert!(again.size() <= one * 2, "{}", again.size());
        assert_eq!(files(&dir), 2);
        assert!(again.read("/poster/1").is_none());
        // One larger than the cap is never kept.
        let tiny = ArtCache::open(tmp.path().join("tiny"), 16);
        assert!(!tiny.keep("/poster/9", &png(1000, 1500)).unwrap());
        assert_eq!(tiny.size(), 0);
    }

    #[test]
    fn a_titles_art_is_unheld_only_when_held_neither_there_nor_here() {
        let item = |id: &str, available: bool| FromPlugin {
            plugin: "vault".to_owned(),
            item: Item {
                id: id.into(),
                media_type: "film".into(),
                available,
                image: Some(format!("/api/v1/plugins/vault/images/poster/{id}?size=card")),
                ..Item::default()
            },
        };
        let entry = |id: &str, available: bool| FromPlugin {
            plugin: "vault".to_owned(),
            item: CalendarEntry {
                id: id.into(),
                media_type: "film".into(),
                available,
                image: Some(format!("/api/v1/plugins/vault/images/poster/{id}")),
                ..CalendarEntry::all_day(chrono::NaiveDate::default())
            },
        };
        let listing = Listing {
            items: vec![item("held", true), item("wanted", false), item("kept", false), item("shared", false)],
            calendar: vec![entry("upcoming", false), entry("aired", true), entry("shared", true)],
            ..Listing::default()
        };
        let record = Record::of(item("kept", false));
        let kept = [(ItemKey::new("vault", "film", "kept"), record)].into();
        let mut unheld: Vec<String> = unheld_art(&listing, &kept).into_iter().collect();
        unheld.sort();
        assert_eq!(
            unheld,
            ["/api/v1/plugins/vault/images/poster/upcoming", "/api/v1/plugins/vault/images/poster/wanted"]
        );
        assert_eq!(art_key("https://cdn.example/a.jpg"), None, "art elsewhere isn't passed through here");
    }

    #[test]
    fn only_the_wanted_are_kept() {
        let tmp = palantarr_sdk::testing::TempDir::new("art-cache-wanted");
        let cache = ArtCache::open(tmp.path().to_path_buf(), 10 << 20);
        for key in ["/a", "/b"] {
            cache.keep(key, &png(10, 10)).unwrap();
        }
        cache.keep_only(&["/b".to_owned()].into());
        assert!(cache.read("/a").is_none());
        assert!(cache.read("/b").is_some());
        assert_eq!(files(tmp.path()), 1);
        // And opened again, likewise.
        let again = ArtCache::open(tmp.path().to_path_buf(), 10 << 20);
        assert_eq!(again.size(), cache.size());
    }
}
