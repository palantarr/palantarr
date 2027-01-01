//! Media asset content-type inference and HTTP Range file streaming for native
//! managers (`service::ASSETS`).

use std::{
    collections::HashMap,
    io::{Read as _, Seek as _, SeekFrom},
    path::{Path, PathBuf},
};

use palantarr_file_ops::fs::canonicalize;
use palantarr_sdk::{
    AssetRole, AssetsResponse, Item, MediaAsset, content_types, file_version, plugin::AssetBytes, runtime::PluginError,
};
use palantarr_titles::disc;

use crate::{Config, Fetched, Keeper, extras::is_extra, file_tags, files::off_runtime, inside::Opened, subtitles};

/// Maximum bytes read for an open-ended `Range: bytes=start-` request so video
/// streams smoothly in Range chunks without loading multi-GB files into RAM.
const MAX_RANGE_CHUNK: u64 = 4 * 1024 * 1024;

/// A file's content type and role by its extension, an unknown one an
/// `application/octet-stream` of no particular role.
pub fn content_type_for_path(path: &str) -> (&'static str, AssetRole) {
    palantarr_sdk::asset_kind(path).unwrap_or(("application/octet-stream", AssetRole::Other))
}

fn is_zip_path(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

/// The archive at `path`, or none, a failure to read it logged.
fn read_archive(path: &Path) -> Option<palantarr_probe::Archive> {
    match palantarr_probe::archive(path) {
        Ok(arch) => arch,
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "unreadable archive: its contents aren't listed");
            None
        }
    }
}

/// Whether a comic's page is small enough to be answered by itself,
/// whichever archive it's in.
fn unpackable(entry: &palantarr_probe::Entry) -> bool {
    entry.size <= palantarr_probe::ENTRY_MAX as u64
}

fn is_primary(entry: &palantarr_probe::Entry) -> bool {
    content_type_for_path(&entry.name).1 == AssetRole::Primary
}

/// What comes with media and isn't any: notes, metadata, checksums, links.
const ASIDES: [&str; 13] =
    ["txt", "md", "nfo", "xml", "json", "opf", "diz", "sfv", "md5", "sha1", "url", "htm", "html"];

/// Whether an archive's entry may go unlisted with nothing lost: art, or
/// one of [`ASIDES`]. One of a format not known here may not.
fn is_aside(entry: &palantarr_probe::Entry) -> bool {
    let ext = Path::new(&entry.name).extension().and_then(|e| e.to_str()).unwrap_or_default();
    match palantarr_sdk::asset_kind(&entry.name) {
        Some((_, role)) => role == AssetRole::Other,
        None => ASIDES.iter().any(|a| a.eq_ignore_ascii_case(ext)),
    }
}

/// Those of a zip's `entries` that are primary media, with their content
/// types: each is answered in parts, however large.
fn primary_entries(entries: &[palantarr_probe::Entry]) -> Vec<(&str, &'static str)> {
    entries.iter().filter(|e| is_primary(e)).map(|e| (e.name.as_str(), content_type_for_path(&e.name).0)).collect()
}

/// `rel` inside `library_root`, or none, a refusal logged.
fn archive_path(library_root: &str, rel: &str) -> Option<PathBuf> {
    resolve_inside(library_root, rel)
        .inspect_err(|e| tracing::warn!(file = rel, error = %e, "archive not opened: its contents aren't listed"))
        .ok()
}

fn push_unique(types: &mut Vec<String>, ct: &str) {
    if !types.iter().any(|t| t == ct) {
        types.push(ct.to_owned());
    }
}

/// The asset types of the file `name`: its own, when it's primary media;
/// a zip's primary media inside, as `entries` (its directory, read as it
/// was scanned or imported) list them. A record keeps these, so a listing
/// never opens the archive.
pub fn file_types(name: &str, entries: Option<&[palantarr_probe::Entry]>) -> Vec<String> {
    let (ct, role) = content_type_for_path(name);
    if role == AssetRole::Primary {
        return vec![ct.to_owned()];
    }
    let mut types = Vec::new();
    if is_zip_path(name) {
        for (_, inner) in primary_entries(entries.unwrap_or_default()) {
            push_unique(&mut types, inner);
        }
    }
    types
}

/// Populates `item.asset_types`, if not already set (its record's, kept),
/// from its owned `item.files`' names, its extras aside: no file is opened.
pub fn populate_asset_types(item: &mut Item) {
    if !item.asset_types.is_empty() {
        return;
    }
    for f in item.files.iter().filter(|f| !is_extra(f)) {
        let (ct, role) = content_type_for_path(&f.name);
        if role == AssetRole::Primary {
            push_unique(&mut item.asset_types, ct);
        }
    }
}

/// `item`, of a manager whose discs are films, opening as one too when it
/// has one among its files.
pub fn with_discs(mut item: Item) -> Item {
    if item.files.iter().any(|f| disc::is_disc(&f.name) && !is_extra(f)) {
        populate_asset_types(&mut item);
        push_unique(&mut item.asset_types, content_types::VIDEO_DISC);
    }
    item
}

/// Resolves `rel` safely inside `library_root`, rejecting absolute paths,
/// traversal (`..`), and symlinks.
pub fn resolve_inside(library_root: &str, rel: &str) -> Result<PathBuf, PluginError> {
    let rel_path = Path::new(rel);
    if rel_path.is_absolute()
        || rel_path.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::RootDir))
    {
        return Err(PluginError::BadRequest("invalid file path".into()));
    }
    let root = canonicalize(library_root.as_ref())
        .map_err(|e| PluginError::Upstream(format!("library root unavailable: {e}")))?;
    let candidate = root.join(rel_path);
    let meta = std::fs::symlink_metadata(&candidate).map_err(|_| PluginError::BadRequest("file not found".into()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(PluginError::BadRequest("not a regular file".into()));
    }
    let canonical = canonicalize(&candidate).map_err(|_| PluginError::BadRequest("file not found".into()))?;
    if !canonical.starts_with(&root) {
        return Err(PluginError::BadRequest("file outside library root".into()));
    }
    Ok(canonical)
}

/// Parses an HTTP `Range: bytes=...` header against a file of `total` bytes.
pub fn parse_range(header: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?.split(',').next()?.trim();
    let (start_s, end_s) = spec.split_once('-')?;
    if start_s.is_empty() {
        let suffix: u64 = end_s.trim().parse().ok()?;
        if suffix == 0 {
            return None;
        }
        return Some(capped(total.saturating_sub(suffix), total - 1));
    }
    let start: u64 = start_s.trim().parse().ok()?;
    if start >= total {
        return None;
    }
    let asked = if end_s.trim().is_empty() { total - 1 } else { end_s.trim().parse::<u64>().ok()?.min(total - 1) };
    (asked >= start).then(|| capped(start, asked))
}

/// `start`..=`end` cut to one chunk: a server may answer less than asked,
/// and no range reads more than [`MAX_RANGE_CHUNK`] into memory.
fn capped(start: u64, end: u64) -> (u64, u64) {
    (start, end.min(start + MAX_RANGE_CHUNK - 1))
}

/// The bytes `range` asks for of `total`, first and last, and whether
/// they're a part: with none, all of them, or the first chunk where they're
/// `held`.
pub(crate) fn span(range: Option<&str>, total: u64, held: bool) -> Result<(u64, u64, bool), PluginError> {
    Ok(match range {
        Some(hdr) => {
            let (s, e) = parse_range(hdr, total).ok_or_else(|| PluginError::BadRequest("invalid Range".into()))?;
            (s, e, true)
        }
        None if total == 0 => (0, 0, false),
        None if held => (0, (MAX_RANGE_CHUNK - 1).min(total - 1), total > MAX_RANGE_CHUNK),
        None => (0, total - 1, false),
    })
}

fn open_for_range(
    path: &Path,
    range: Option<&str>,
    cap_full: bool,
) -> Result<(std::fs::File, u64, u64, u64, bool), PluginError> {
    let file = std::fs::File::open(path).map_err(|e| PluginError::Upstream(format!("open failed: {e}")))?;
    let total = file.metadata().map_err(|e| PluginError::Upstream(format!("stat failed: {e}")))?.len();
    let (start, end, is_partial) = span(range, total, cap_full)?;
    Ok((file, total, start, end, is_partial))
}

/// Reads an asset file (or requested byte range) from disk, on a blocking
/// thread ([`off_runtime`]).
pub async fn read_file_range(
    path: &Path,
    range: Option<&str>,
    content_type: &str,
    filename: &str,
) -> Result<AssetBytes, PluginError> {
    let (path, range) = (path.to_path_buf(), range.map(str::to_owned));
    let (content_type, filename) = (content_type.to_owned(), filename.to_owned());
    off_runtime(move || read_range_now(&path, range.as_deref(), &content_type, &filename)).await?
}

/// [`read_file_range`], on the thread it's called on.
fn read_range_now(
    path: &Path,
    range: Option<&str>,
    content_type: &str,
    filename: &str,
) -> Result<AssetBytes, PluginError> {
    let (mut file, total, start, end, is_partial) = open_for_range(path, range, true)?;
    let is = file.metadata().map_err(|e| PluginError::Upstream(format!("{}: {e}", path.display())))?;
    let version = file_version(&is);
    let buf = if total == 0 {
        vec![]
    } else {
        file.seek(SeekFrom::Start(start)).map_err(|e| PluginError::Upstream(format!("seek failed: {e}")))?;
        let mut b = vec![0u8; (end - start + 1) as usize];
        file.read_exact(&mut b).map_err(|e| PluginError::Upstream(format!("read failed: {e}")))?;
        b
    };
    Ok(AssetBytes {
        bytes: buf,
        content_type: content_type.to_owned(),
        filename: Some(filename.to_owned()),
        etag: version.map(|v| format!("\"{v}\"")),
        total_size: Some(total),
        content_range: is_partial.then(|| format!("bytes {start}-{end}/{total}")),
    })
}

/// The last part of the path `rel`.
pub(crate) fn base_name(rel: &str) -> &str {
    Path::new(rel).file_name().and_then(|n| n.to_str()).unwrap_or(rel)
}

/// One listed of what's in `archive`, its bytes another version when the
/// archive is.
fn part(archive: &MediaAsset, id: &str, role: AssetRole, name: &str, content_type: &str) -> MediaAsset {
    MediaAsset {
        version: archive.version.clone(),
        kind: archive.kind.clone(),
        ..MediaAsset::new(format!("{}:{id}", archive.id), role, base_name(name), content_type)
    }
}

/// `parts`, `inside` the `archive` when they're all its media (`whole`):
/// an archive with media not among them is kept as well as they are.
fn inside(archive: &MediaAsset, whole: bool, parts: impl Iterator<Item = MediaAsset>) -> Vec<MediaAsset> {
    let holder = whole.then(|| archive.id.clone());
    parts.map(|p| MediaAsset { inside: holder.clone(), ..p }).collect()
}

/// The pages of `archive`, the file `rel`.
fn archive_pages(archive: &MediaAsset, library_root: &str, rel: &str) -> Vec<MediaAsset> {
    let Some(arch) = archive_path(library_root, rel).and_then(|path| read_archive(&path)) else { return vec![] };
    let pages = palantarr_probe::pages(&arch.entries).into_iter().enumerate();
    let whole =
        arch.entries.iter().all(|e| if palantarr_probe::is_page(&e.name) { unpackable(e) } else { is_aside(e) });
    let parts = pages
        .map(|(n, name)| part(archive, &format!("page:{n}"), AssetRole::Other, name, content_type_for_path(name).0));
    inside(archive, whole, parts)
}

/// The primary media inside `archive`, the zip `rel`.
fn zip_primary_assets(archive: &MediaAsset, library_root: &str, rel: &str) -> Vec<MediaAsset> {
    let Some(arch) = archive_path(library_root, rel).and_then(|path| read_archive(&path)) else { return vec![] };
    let entries = primary_entries(&arch.entries).into_iter().enumerate();
    let whole = arch.entries.iter().all(|e| is_primary(e) || is_aside(e));
    let parts = entries.map(|(n, (name, ct))| part(archive, &format!("entry:{n}"), AssetRole::Primary, name, ct));
    inside(archive, whole, parts)
}

/// Lists downloadable/playable assets for `item_id` in `keeper`, an
/// archive's pages or entries read from its directory on a blocking
/// thread ([`off_runtime`]).
pub async fn list<K: Keeper>(
    keeper: &K,
    cfg: &Config<K>,
    media_type: &str,
    item_id: &str,
) -> Result<AssetsResponse, PluginError> {
    let Some(item) = keeper.item_with(cfg, media_type, item_id).await? else {
        return Err(PluginError::BadRequest(format!("no {media_type} {item_id}")));
    };
    let root = cfg.library_root.clone();
    let types = file_tags::content_types(item.files.iter().map(|f| f.name.as_str())).await?;
    let assets = off_runtime(move || assets_of(&item, &root, &types)).await?;
    Ok(AssetsResponse { assets })
}

/// The version of the file `rel` as its folder has it ([`file_version`]);
/// none for one not there now, or that can't be read, which is logged.
fn version_of(library_root: &str, rel: &str) -> Option<String> {
    let path = resolve_inside(library_root, rel).ok()?;
    file_version(&crate::files::found(&path, std::fs::metadata(&path))?)
}

/// `item`'s assets: each of its files, and what's inside those that are
/// archives under `library_root`; one among `types` of that content type,
/// whatever its name says.
fn assets_of(item: &Item, library_root: &str, types: &HashMap<String, String>) -> Vec<MediaAsset> {
    let mut assets = Vec::new();
    // What a subtitle sidecar is named after.
    let video = item.files.iter().find(|f| content_type_for_path(&f.name).1 == AssetRole::Primary);
    let films_disc = item.asset_types.iter().any(|t| t == content_types::VIDEO_DISC);
    // A disc's folder is no one file to download: its index alone is no use.
    let kept = item.files.iter().enumerate().filter(|(_, f)| disc::folder(&f.name).is_none());
    for (idx, f) in kept {
        let (ct, role) = match types.get(&f.name) {
            Some(ct) => (ct.as_str(), AssetRole::Primary),
            None if films_disc && disc::is_disc(&f.name) => (content_types::VIDEO_DISC, AssetRole::Primary),
            None => content_type_for_path(&f.name),
        };
        let language =
            video.filter(|_| role == AssetRole::Subtitle).and_then(|v| subtitles::language(&v.name, &f.name));
        let named = MediaAsset::new(format!("{}:{idx}", item.id), role, base_name(&f.name), ct);
        let file = MediaAsset {
            size_bytes: f.size_bytes,
            language,
            part_id: f.parts.first().cloned(),
            kind: f.kind.clone(),
            version: version_of(library_root, &f.name),
            ..named
        };
        let within = if ct == "application/vnd.comicbook-rar" {
            archive_pages(&file, library_root, &f.name)
        } else if is_zip_path(&f.name) {
            zip_primary_assets(&file, library_root, &f.name)
        } else {
            vec![]
        };
        assets.push(file);
        assets.extend(within);
    }
    assets
}

/// The file `<item_id>:<idx>` names, relative to the library.
async fn file_of<K: Keeper>(keeper: &K, cfg: &Config<K>, asset_id: &str) -> Result<String, PluginError> {
    let Some((item_id, idx_s)) = asset_id.rsplit_once(':') else {
        return Err(PluginError::BadRequest("invalid asset id".into()));
    };
    let idx: usize = idx_s.parse().map_err(|_| PluginError::BadRequest("invalid asset index".into()))?;
    let media_type = <K::Title as Fetched>::MEDIA_TYPE;
    let Some(mut item) = keeper.item_with(cfg, media_type, item_id).await? else {
        return Err(PluginError::BadRequest(format!("no {media_type} {item_id}")));
    };
    if idx >= item.files.len() {
        return Err(PluginError::BadRequest("asset index out of range".into()));
    }
    Ok(item.files.swap_remove(idx).name)
}

/// Why the entry `name`, `size` bytes long, isn't answered by itself.
fn refused(name: &str, size: u64) -> PluginError {
    let most = palantarr_probe::ENTRY_MAX >> 20;
    PluginError::BadRequest(if size > palantarr_probe::ENTRY_MAX as u64 {
        format!(
            "{name} is {} MiB, and no more than {most} MiB of what's in a RAR or a 7z is unpacked: \
             its archive can be downloaded whole",
            size.div_ceil(1 << 20)
        )
    } else {
        format!(
            "{name} can't be unpacked by itself: it's encrypted, damaged, packed in a way not known here, \
             or packed after more than {most} MiB: its archive can be downloaded whole"
        )
    })
}

/// The entry of the archive at `path`, held whole: `size` bytes long, as
/// its directory says.
fn extract_named_entry(path: &Path, entry_name: &str, size: u64) -> Result<AssetBytes, PluginError> {
    let bytes = palantarr_probe::read_entry(path, entry_name)
        .map_err(|e| PluginError::Upstream(format!("archive extract failed: {e}")))?
        .ok_or_else(|| refused(entry_name, size))?;
    let (ct, _) = content_type_for_path(entry_name);
    let total = bytes.len() as u64;
    Ok(AssetBytes {
        bytes,
        content_type: ct.to_owned(),
        filename: Some(base_name(entry_name).to_owned()),
        etag: None,
        total_size: Some(total),
        content_range: None,
    })
}

/// Page `page_idx` of the comic at `path`: its name in it, and its size.
fn archive_page(path: &Path, page_idx: usize) -> Result<(String, u64), PluginError> {
    let arch = palantarr_probe::archive(path)
        .map_err(|e| PluginError::Upstream(format!("archive read failed: {e}")))?
        .ok_or_else(|| PluginError::BadRequest("not a readable comic archive".into()))?;
    let page = palantarr_probe::pages(&arch.entries).get(page_idx).map(|name| (*name).to_owned());
    sized(page, &arch).ok_or_else(|| PluginError::BadRequest("page out of range".into()))
}

/// Primary entry `entry_idx` of the archive at `path`: its name in it, and
/// its size.
fn archive_entry(path: &Path, entry_idx: usize) -> Result<(String, u64), PluginError> {
    let found = read_archive(path).and_then(|arch| {
        let entry = primary_entries(&arch.entries).get(entry_idx).map(|(name, _)| (*name).to_owned());
        sized(entry, &arch)
    });
    found.ok_or_else(|| PluginError::BadRequest("archive entry out of range".into()))
}

/// The entry `name` of `arch`, with its size.
fn sized(name: Option<String>, arch: &palantarr_probe::Archive) -> Option<(String, u64)> {
    let name = name?;
    let size = arch.entries.iter().find(|e| e.name == name)?.size;
    Some((name, size))
}

/// Where an asset's bytes are, in an item's file (relative to the
/// library): a page or an entry inside it, an archive; or the file.
enum Located {
    Page(String, usize),
    Entry(String, usize),
    /// With its content type.
    File(String, String),
}

impl Located {
    /// The archive it's inside, its name there and its size.
    fn entry(&self, library_root: &str) -> Result<(PathBuf, String, u64), PluginError> {
        let (rel, of): (_, fn(&Path, usize) -> _) = match self {
            Self::Page(rel, idx) => ((rel, *idx), archive_page),
            Self::Entry(rel, idx) => ((rel, *idx), archive_entry),
            Self::File(rel, _) => return Err(PluginError::BadRequest(format!("{rel} is inside no archive"))),
        };
        let path = resolve_inside(library_root, rel.0)?;
        let (name, size) = of(&path, rel.1)?;
        Ok((path, name, size))
    }
}

/// Finds one manager asset: `<item_id>:<idx>`, `<item_id>:<idx>:page:<p>`
/// or `<item_id>:<idx>:entry:<e>`.
async fn locate<K: Keeper>(keeper: &K, cfg: &Config<K>, asset_id: &str) -> Result<Located, PluginError> {
    let inside = asset_id
        .split_once(":page:")
        .map(|(file, idx)| (file, idx, true))
        .or_else(|| asset_id.split_once(":entry:").map(|(file, idx)| (file, idx, false)));
    let Some((file_id, idx_s, is_page)) = inside else {
        let rel = file_of(keeper, cfg, asset_id).await?;
        let told = file_tags::content_types([rel.as_str()].into_iter()).await?.remove(&rel);
        let content_type = told.unwrap_or_else(|| content_type_for_path(&rel).0.to_owned());
        return Ok(Located::File(rel, content_type));
    };
    let idx: usize = idx_s.parse().map_err(|_| PluginError::BadRequest("invalid archive index".into()))?;
    let rel = file_of(keeper, cfg, file_id).await?;
    Ok(if is_page { Located::Page(rel, idx) } else { Located::Entry(rel, idx) })
}

/// What's inside an archive, found there: opened, when it can be read in
/// parts; else its archive, its name there and its size.
type Found = Result<Opened, (PathBuf, String, u64)>;

/// `located`, inside an archive under `library_root`, looked for on a
/// blocking thread ([`off_runtime`]).
async fn found(located: Located, library_root: String) -> Result<Found, PluginError> {
    off_runtime(move || {
        let (path, name, size) = located.entry(&library_root)?;
        Ok(Opened::at(&path, &name)?.ok_or((path, name, size)))
    })
    .await?
}

/// Serves bounded bytes for one manager asset (see [`locate`]), read on a
/// blocking thread ([`off_runtime`]): `range` of it, or its first part.
pub async fn serve<K: Keeper>(
    keeper: &K,
    cfg: &Config<K>,
    asset_id: &str,
    range: Option<&str>,
) -> Result<AssetBytes, PluginError> {
    let located = locate(keeper, cfg, asset_id).await?;
    let root = cfg.library_root.clone();
    if let Located::File(rel, ct) = located {
        let range = range.map(str::to_owned);
        let read = move || read_range_now(&resolve_inside(&root, &rel)?, range.as_deref(), &ct, base_name(&rel));
        return off_runtime(read).await?;
    }
    match found(located, root).await? {
        Ok(opened) => opened.part(range).await,
        Err((path, name, size)) => off_runtime(move || extract_named_entry(&path, &name, size)).await?,
    }
}

/// Streams a file (or requested byte range) in 64 KiB chunks so full
/// downloads never buffer in memory, opened on a blocking thread
/// ([`off_runtime`]).
#[cfg(not(target_arch = "wasm32"))]
pub async fn stream_file_range(
    path: &Path,
    range: Option<&str>,
    content_type: &str,
    filename: &str,
) -> Result<palantarr_sdk::plugin::AssetStream, PluginError> {
    let (path, range) = (path.to_path_buf(), range.map(str::to_owned));
    let (content_type, filename) = (content_type.to_owned(), filename.to_owned());
    off_runtime(move || stream_now(&path, range.as_deref(), &content_type, &filename)).await?
}

/// [`stream_file_range`], opened on the thread it's called on (one of the
/// runtime's, or its blocking threads').
#[cfg(not(target_arch = "wasm32"))]
fn stream_now(
    path: &Path,
    range: Option<&str>,
    content_type: &str,
    filename: &str,
) -> Result<palantarr_sdk::plugin::AssetStream, PluginError> {
    let (mut file, total, start, end, is_partial) = open_for_range(path, range, false)?;
    file.seek(SeekFrom::Start(start)).map_err(|e| PluginError::Upstream(format!("seek failed: {e}")))?;
    let count = if total == 0 { 0 } else { end - start + 1 };
    Ok(palantarr_sdk::plugin::AssetStream {
        content_type: content_type.to_owned(),
        filename: Some(filename.to_owned()),
        etag: None,
        total_size: Some(total),
        content_range: is_partial.then(|| format!("bytes {start}-{end}/{total}")),
        chunks: sent(file, count),
    })
}

/// The next `remaining` bytes of `from`, read on a blocking thread as
/// they're taken.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sent(
    mut from: impl std::io::Read + Send + 'static,
    mut remaining: u64,
) -> tokio::sync::mpsc::Receiver<Result<Vec<u8>, String>> {
    let (tx, chunks) = tokio::sync::mpsc::channel(4);
    if remaining == 0 {
        return chunks;
    }
    tokio::task::spawn_blocking(move || {
        let mut buf = vec![0u8; 64 * 1024];
        while remaining > 0 {
            let want = usize::try_from(remaining).map_or(buf.len(), |left| buf.len().min(left));
            match from.read(&mut buf[..want]) {
                Ok(0) => break,
                Ok(n) => {
                    remaining -= n as u64;
                    if tx.blocking_send(Ok(buf[..n].to_vec())).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.blocking_send(Err(e.to_string()));
                    break;
                }
            }
        }
    });
    chunks
}

/// Streams a manager asset in 64 KiB chunks, so full downloads never
/// buffer in memory: a file opened on a blocking thread ([`off_runtime`]),
/// what's in a zip as it's unpacked, or `range` of it held, and another
/// archive's entry unpacked whole once there's room for it
/// ([`crate::unpacked`]).
#[cfg(not(target_arch = "wasm32"))]
pub async fn serve_stream<K: Keeper>(
    keeper: &K,
    cfg: &Config<K>,
    asset_id: &str,
    range: Option<&str>,
) -> Result<palantarr_sdk::plugin::AssetStream, PluginError> {
    let located = locate(keeper, cfg, asset_id).await?;
    let root = cfg.library_root.clone();
    if let Located::File(rel, ct) = located {
        let range = range.map(str::to_owned);
        let open = move || stream_now(&resolve_inside(&root, &rel)?, range.as_deref(), &ct, base_name(&rel));
        return off_runtime(open).await?;
    }
    match found(located, root).await? {
        Ok(opened) if range.is_none() => Ok(opened.stream()),
        Ok(opened) => Ok(palantarr_sdk::plugin::AssetStream::whole(opened.part(range).await?)),
        Err((path, name, size)) => {
            crate::unpacked::ROOM.stream(size, move || extract_named_entry(&path, &name, size)).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use palantarr_sdk::{ItemFile, testing::TempDir};

    #[test]
    fn content_type_for_path_recognizes_rom_extensions_as_primary() {
        assert_eq!(content_type_for_path("uCity.gbc"), ("application/x-gameboy-color-rom", AssetRole::Primary));
        assert_eq!(content_type_for_path("Shock Lobster.gb"), ("application/x-gameboy-rom", AssetRole::Primary));
        assert_eq!(content_type_for_path("demo.nes"), ("application/x-nes-rom", AssetRole::Primary));
        assert_eq!(content_type_for_path("demo.sfc"), ("application/x-snes-rom", AssetRole::Primary));
        assert_eq!(content_type_for_path("demo.gba"), ("application/x-gba-rom", AssetRole::Primary));
        assert_eq!(content_type_for_path("demo.sms"), ("application/x-sms-rom", AssetRole::Primary));
        assert_eq!(content_type_for_path("demo.gg"), ("application/x-gamegear-rom", AssetRole::Primary));
    }

    #[test]
    fn populate_asset_types_infers_primary_media_and_skips_subtitles() {
        let mut item = Item {
            id: "m1".into(),
            media_type: "movie".into(),
            title: "Clip".into(),
            files: vec![
                ItemFile::new("Clip (2020)/Clip.mp4", Some(100)),
                ItemFile::new("Clip (2020)/Clip.en.srt", Some(10)),
            ],
            ..Default::default()
        };
        populate_asset_types(&mut item);
        assert_eq!(item.asset_types, vec!["video/mp4"]);
    }

    #[test]
    fn a_files_types_are_its_own_or_a_zips_primary_media_as_listed() {
        let entry = |name: &str, size| palantarr_probe::Entry { name: name.into(), size, crc32: None };
        assert_eq!(file_types("gba/Golden Sun.gba", None), ["application/x-gba-rom"]);
        assert_eq!(file_types("Clip.en.srt", None), Vec::<String>::new());
        let held = [entry("readme.txt", 10), entry("a.gb", 10), entry("b.gb", 10), entry("huge.gba", u64::MAX)];
        let types = ["application/x-gameboy-rom", "application/x-gba-rom"];
        assert_eq!(file_types("pack.zip", Some(&held)), types, "however large");
        assert_eq!(file_types("pack.zip", None), Vec::<String>::new());
        assert_eq!(file_types("pack.rar", Some(&held)), Vec::<String>::new());
    }

    #[test]
    fn a_listing_infers_types_from_names_and_keeps_a_records() {
        let mut zipped = Item { files: vec![ItemFile::new("gb/pack.zip", Some(1))], ..Default::default() };
        populate_asset_types(&mut zipped);
        assert!(zipped.asset_types.is_empty(), "a zip isn't opened: {:?}", zipped.asset_types);
        let mut kept = Item { asset_types: vec!["application/x-gameboy-rom".into()], ..zipped };
        populate_asset_types(&mut kept);
        assert_eq!(kept.asset_types, ["application/x-gameboy-rom"]);
    }

    #[test]
    fn parse_range_handles_explicit_open_and_suffix_ranges() {
        assert_eq!(parse_range("bytes=0-3", 10), Some((0, 3)));
        assert_eq!(parse_range("bytes=4-", 10), Some((4, 9)));
        assert_eq!(parse_range("bytes=-3", 10), Some((7, 9)));
        assert_eq!(parse_range("bytes=15-20", 10), None);
    }

    #[test]
    fn no_range_reads_more_than_a_chunk_into_memory() {
        let big = 10 * MAX_RANGE_CHUNK;
        assert_eq!(parse_range("bytes=0-99999999999", big), Some((0, MAX_RANGE_CHUNK - 1)));
        assert_eq!(parse_range(&format!("bytes=-{big}"), big), Some((0, MAX_RANGE_CHUNK - 1)));
        assert_eq!(parse_range("bytes=100-", big), Some((100, 100 + MAX_RANGE_CHUNK - 1)));
    }

    #[tokio::test]
    async fn resolve_inside_rejects_traversal_and_reads_valid_range() {
        let dir = std::env::temp_dir().join(format!("palantarr-mgr-assets-{}", std::process::id()));
        let _ = std::fs::create_dir_all(dir.join("Sub"));
        let f = dir.join("Sub").join("movie.mp4");
        std::fs::write(&f, b"0123456789").unwrap();

        assert!(resolve_inside(dir.to_str().unwrap(), "../etc/passwd").is_err());
        let ok = resolve_inside(dir.to_str().unwrap(), "Sub/movie.mp4").unwrap();
        let bytes = read_file_range(&ok, Some("bytes=2-5"), "video/mp4", "movie.mp4").await.unwrap();
        assert_eq!(bytes.bytes, b"2345");
        assert_eq!(bytes.content_range.as_deref(), Some("bytes 2-5/10"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn stream_file_range_yields_full_and_ranged_chunks() {
        let dir = std::env::temp_dir().join(format!("palantarr-mgr-stream-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("clip.mp4");
        std::fs::write(&f, b"abcdefghij").unwrap();

        let mut full = stream_file_range(&f, None, "video/mp4", "clip.mp4").await.unwrap();
        assert_eq!(full.total_size, Some(10));
        assert!(full.content_range.is_none());
        let mut out = Vec::new();
        while let Some(chunk) = full.chunks.recv().await {
            out.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(out, b"abcdefghij");

        let mut ranged = stream_file_range(&f, Some("bytes=3-6"), "video/mp4", "clip.mp4").await.unwrap();
        assert_eq!(ranged.content_range.as_deref(), Some("bytes 3-6/10"));
        let mut sub = Vec::new();
        while let Some(chunk) = ranged.chunks.recv().await {
            sub.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(sub, b"defg");

        let empty = dir.join("empty.mp4");
        std::fs::write(&empty, b"").unwrap();
        let mut s = stream_file_range(&empty, None, "video/mp4", "empty.mp4").await.unwrap();
        assert!(s.chunks.recv().await.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn push_zip_entry_meta(out: &mut Vec<u8>, crc: u32, data_len: usize, name_len: usize) {
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // compression (stored)
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data_len as u32).to_le_bytes());
        out.extend_from_slice(&(data_len as u32).to_le_bytes());
        out.extend_from_slice(&(name_len as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    }

    fn write_stored_zip(path: &Path, name: &str, data: &[u8]) {
        write_zip(path, &[(name, data, data.len())]);
    }

    /// A zip of `entries`, each its name, its bytes stored, and the size its
    /// directory says it has.
    fn write_zip(path: &Path, entries: &[(&str, &[u8], usize)]) {
        let (mut out, mut directory) = (Vec::new(), Vec::new());
        for (name, data, size) in entries {
            let crc = crc32_ieee(data);
            directory.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            directory.extend_from_slice(&20u16.to_le_bytes());
            directory.extend_from_slice(&20u16.to_le_bytes());
            push_zip_entry_meta(&mut directory, crc, *size, name.len());
            directory.extend_from_slice(&[0u8; 10]); // comment, disk, attrs
            directory.extend_from_slice(&(out.len() as u32).to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            push_zip_entry_meta(&mut out, crc, *size, name.len());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
        }
        let cd_offset = out.len() as u32;
        out.extend_from_slice(&directory);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0u8; 4]);
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(directory.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        std::fs::write(path, out).unwrap();
    }

    /// Each asset listed of a title of `files`, by its name, and the name
    /// of the archive it says it's inside.
    fn listed_of(dir: &Path, files: &[&str]) -> Vec<(String, Option<String>)> {
        let file = |name: &&str| ItemFile { name: (*name).into(), ..Default::default() };
        let item = Item { id: "1".into(), files: files.iter().map(file).collect(), ..Default::default() };
        let assets = assets_of(&item, dir.to_str().unwrap(), &HashMap::new());
        let named = |id: &String| assets.iter().find(|a| a.id == *id).unwrap().filename.clone();
        assets.iter().map(|a| (a.filename.clone(), a.inside.as_ref().map(named))).collect()
    }

    const TOO_BIG: usize = palantarr_probe::ENTRY_MAX + 1;

    #[test]
    fn an_archive_with_an_unlisted_part_is_kept_whole() {
        let tmp = TempDir::new("mgr-unlisted-part");
        write_zip(&tmp.path().join("Big.zip"), &[("small.gb", b"ROM", 3), ("big.xyz", b"ROM", TOO_BIG)]);
        // Media beside a comic's pages isn't listed: only its pages are.
        write_zip(&tmp.path().join("Scan.cbr"), &[("1.jpg", b"JPG", 3), ("extra.pdf", b"PDF", 3)]);
        // A format nobody here knows may be the title itself.
        write_zip(&tmp.path().join("Mixed.zip"), &[("a.gb", b"ROM", 3), ("b.xyz", b"ROM", 3)]);
        for (archive, part) in [("Big.zip", "small.gb"), ("Scan.cbr", "1.jpg"), ("Mixed.zip", "a.gb")] {
            let listed = listed_of(tmp.path(), &[archive]);
            assert_eq!(listed, [(archive.into(), None), (part.into(), None)], "the part stands for nothing else");
        }
    }

    #[test]
    fn what_isnt_unpacked_by_itself_says_why() {
        let tmp = TempDir::new("mgr-refused");
        let at = tmp.path().join("Scan.cbr");
        let big = vec![0; TOO_BIG];
        std::fs::write(&at, palantarr_probe::testing::rar5(&[palantarr_probe::testing::In("1.jpg", &big, false)]))
            .unwrap();
        let (name, size) = archive_page(&at, 0).unwrap();
        let why = extract_named_entry(&at, &name, size).unwrap_err().to_string();
        assert!(why.contains("1.jpg is 33 MiB, and no more than 32 MiB"), "{why}");
        let why = extract_named_entry(&at, "2.jpg", 1).unwrap_err().to_string();
        assert!(why.contains("2.jpg can't be unpacked by itself"), "{why}");
    }

    #[test]
    fn each_archive_of_a_title_with_other_files_stands_for_itself() {
        let tmp = TempDir::new("mgr-many-files");
        // What isn't media, whatever its size, is no part that's missing; and
        // what is is listed, whatever its size.
        let whole: &[(&str, &[u8], usize)] =
            &[("a.gb", b"ROM", TOO_BIG), ("readme.txt", b"hi", TOO_BIG), ("a.nfo", b"hi", 2)];
        write_zip(&tmp.path().join("Whole.zip"), whole);
        write_zip(&tmp.path().join("Part.zip"), &[("b.gb", b"ROM", 3), ("c.xyz", b"ROM", TOO_BIG)]);
        std::fs::write(tmp.path().join("Loose.gb"), "ROM").unwrap();
        let listed = listed_of(tmp.path(), &["Loose.gb", "Whole.zip", "Part.zip"]);
        let alone = |name: &str| (name.to_owned(), None);
        let inside = ("a.gb".to_owned(), Some("Whole.zip".to_owned()));
        assert_eq!(listed, [alone("Loose.gb"), alone("Whole.zip"), inside, alone("Part.zip"), alone("b.gb")]);
    }

    #[test]
    fn an_archive_with_no_part_listed_is_itself() {
        let tmp = TempDir::new("mgr-no-parts");
        write_zip(&tmp.path().join("Other.zip"), &[("disc.xyz", b"?", 1)]);
        std::fs::write(tmp.path().join("Broken.zip"), "not a zip").unwrap();
        for name in ["Other.zip", "Broken.zip"] {
            assert_eq!(listed_of(tmp.path(), &[name]), [(name.to_owned(), None)]);
        }
    }

    fn crc32_ieee(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }

    #[test]
    fn a_comics_pages_are_extracted_and_listed_inside_it() {
        let dir = std::env::temp_dir().join(format!("palantarr-mgr-cbz-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let cbz = dir.join("issue.cbz");
        write_stored_zip(&cbz, "01.png", b"PNGDATA");

        let (name, size) = archive_page(&cbz, 0).unwrap();
        assert_eq!(size, 7);
        let page = extract_named_entry(&cbz, &name, size).unwrap();
        assert_eq!(page.bytes, b"PNGDATA");
        assert_eq!(page.content_type, "image/png");
        assert_eq!(page.filename.as_deref(), Some("01.png"));
        assert!(archive_page(&cbz, 5).is_err());

        let comic = MediaAsset { version: Some("v1".into()), ..MediaAsset::new("c1:0", AssetRole::Primary, "", "") };
        let assets = archive_pages(&comic, dir.to_str().unwrap(), "issue.cbz");
        assert_eq!(assets.len(), 1);
        assert_eq!((assets[0].inside.as_deref(), assets[0].version.as_deref()), (Some("c1:0"), Some("v1")));
        assert_eq!(assets[0].id, "c1:0:page:0");
        assert_eq!(assets[0].content_type, "image/png");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_archives_expose_inner_primary_assets_for_detection_listing_and_extraction() {
        let dir = std::env::temp_dir().join(format!("palantarr-mgr-zip-rom-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let zip_path = dir.join("Shock Lobster.zip");
        write_stored_zip(&zip_path, "Shock Lobster.gb", b"ROMBYTES");

        let listed = palantarr_probe::archive(&zip_path).unwrap().map(|a| a.entries);
        assert_eq!(file_types("Shock Lobster.zip", listed.as_deref()), ["application/x-gameboy-rom"]);

        let file = ItemFile { name: "Shock Lobster.zip".into(), kind: Some("copy".into()), ..Default::default() };
        let item = Item { id: "g1".into(), files: vec![file], ..Default::default() };
        let listed = assets_of(&item, dir.to_str().unwrap(), &HashMap::new());
        let (zip, assets) = listed.split_first().unwrap();
        assert!(zip.version.is_some() && zip.inside.is_none(), "{zip:?}");
        assert!(listed.iter().all(|a| a.kind.as_deref() == Some("copy")), "what's in it is what it is: {listed:?}");
        assert_eq!((assets[0].version.clone(), assets[0].inside.as_ref()), (zip.version.clone(), Some(&zip.id)));
        write_stored_zip(&zip_path, "Shock Lobster.gb", b"ROMBYTES, PATCHED");
        assert_ne!(assets_of(&item, dir.to_str().unwrap(), &HashMap::new())[0].version, zip.version, "replaced");
        write_stored_zip(&zip_path, "Shock Lobster.gb", b"ROMBYTES");
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].id, "g1:0:entry:0");
        assert_eq!(assets[0].filename, "Shock Lobster.gb");
        assert_eq!(assets[0].role, AssetRole::Primary);
        assert_eq!(assets[0].content_type, "application/x-gameboy-rom");

        let extracted = extract_named_entry(&zip_path, &archive_entry(&zip_path, 0).unwrap().0, 8).unwrap();
        assert_eq!(extracted.bytes, b"ROMBYTES");
        assert_eq!(extracted.content_type, "application/x-gameboy-rom");
        assert_eq!(extracted.filename.as_deref(), Some("Shock Lobster.gb"));
        assert!(archive_entry(&zip_path, 1).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
