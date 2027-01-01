//! What an archive holds, from its directory: a zip's (`.zip`, `.cbz`), a
//! RAR's (`.rar`, `.cbr`, RAR4 and RAR5) or a 7z's (`.7z`, `.cb7`) entries,
//! each its path inside, size and CRC-32, and a comic's `ComicInfo.xml`.
//! Only the directory (a RAR's headers) is read, and the one small file
//! unpacked: never the rest. A zip's cover ([`cover`]) is its one page
//! unpacked.

use std::io::{self, BufReader, Read, Seek, SeekFrom};

use crate::bytes::{le16, le32, le64};
use crate::{Broken, Inside, read_up_to};

/// One file in an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its path inside, `/`-separated: its folders are evidence too.
    pub name: String,
    /// Its size, uncompressed.
    pub size: u64,
    /// The IEEE CRC-32 of its bytes, as DAT files list a ROM's; none when
    /// the archive doesn't say (a 7z may not; a RAR's split file).
    pub crc32: Option<u32>,
}

/// What a comic's `ComicInfo.xml` says of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComicInfo {
    pub series: Option<String>,
    /// The issue's number, as written: `3`, `3.1`, `Annual 1`.
    pub number: Option<String>,
    pub volume: Option<String>,
    pub title: Option<String>,
    pub year: Option<i32>,
    pub publisher: Option<String>,
    /// Where it's catalogued, often a link naming its id.
    pub web: Option<String>,
    /// Whom it's for, in its schema's words: `Teen`, `Mature 17+`.
    pub age_rating: Option<String>,
    /// Which page is its front cover, counting its pages from 0 in their
    /// order ([`pages`]): its `<Page Type="FrontCover">`'s `Image`.
    pub front_cover: Option<usize>,
}

/// What an archive's directory says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Archive {
    /// Its files, in its directory's order; folders are in their paths.
    pub entries: Vec<Entry>,
    pub comic_info: Option<ComicInfo>,
}

/// The archives this reads.
pub(crate) enum Format {
    Rar4,
    Rar5,
    SevenZ,
    Zip,
}

/// The archive a file starting `magic` (its first 8 bytes) is, if it's one.
pub(crate) fn format(magic: &[u8]) -> Option<Format> {
    if magic.starts_with(crate::rar::RAR4) {
        Some(Format::Rar4)
    } else if magic.starts_with(crate::rar::RAR5) {
        Some(Format::Rar5)
    } else if magic.starts_with(crate::sevenz::MAGIC) {
        Some(Format::SevenZ)
    } else if magic.starts_with(b"PK\x03\x04") || magic.starts_with(b"PK\x05\x06") {
        Some(Format::Zip)
    } else {
        None
    }
}

/// The archive at `path`, read; none if it's no archive this reads.
pub fn archive(path: &std::path::Path) -> io::Result<Option<Archive>> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    archive_reader(&mut f, len)
}

fn sniff_format<R: Read + Seek>(r: &mut R) -> io::Result<Option<Format>> {
    let mut magic = [0u8; 8];
    r.seek(SeekFrom::Start(0))?;
    let got = read_up_to(r, &mut magic)?;
    Ok(format(&magic[..got]))
}

fn read_zip_central<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Option<Vec<Central>>> {
    let Some((at, size)) = directory(r, len)? else { return Ok(None) };
    let mut dir = vec![0u8; size as usize];
    r.seek(SeekFrom::Start(at))?;
    let got = read_up_to(r, &mut dir)?;
    dir.truncate(got);
    Ok(Some(central(&dir)))
}

/// `r` (`len` bytes long), read as an archive; none if it's no archive
/// this reads. Read through a buffer, as [`crate::probe_reader`] is.
pub fn archive_reader<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Option<Archive>> {
    let r = &mut BufReader::new(r);
    match sniff_format(r)? {
        None => return Ok(None),
        Some(Format::Rar4) => return crate::rar::v4(r, len).map(Some),
        Some(Format::Rar5) => return crate::rar::v5(r, len).map(Some),
        Some(Format::SevenZ) => return Ok(Some(crate::sevenz::read(r))),
        Some(Format::Zip) => {}
    }
    let Some(entries) = read_zip_central(r, len)? else { return Ok(Some(Archive::default())) };
    let mut archive = Archive::default();
    let mut comic = None;
    for e in entries {
        if e.name.ends_with('/') {
            continue;
        }
        if is_comic_info(&e.name) && comic.is_none() {
            comic = Some(e.clone());
        }
        archive.entries.push(Entry { name: e.name, size: e.size, crc32: Some(e.crc32) });
    }
    if let Some(e) = comic {
        archive.comic_info = contents(r, &e, SMALL_MAX)?.map(|xml| comic_info(&String::from_utf8_lossy(&xml)));
    }
    Ok(Some(archive))
}

/// The most of a directory read: a zip of many thousand files.
const DIRECTORY_MAX: u64 = 16 * 1024 * 1024;
/// The most of a `ComicInfo.xml` read, either side of unpacking.
pub(crate) const SMALL_MAX: usize = 1024 * 1024;

/// Whether an entry's path names a comic's `ComicInfo.xml`.
pub(crate) fn is_comic_info(name: &str) -> bool {
    name.rsplit('/').next().unwrap_or(name).eq_ignore_ascii_case("ComicInfo.xml")
}

/// The end of `r` (`len` bytes long), and where in it a zip's end record
/// is, if it's there.
fn ending<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<(Vec<u8>, Option<usize>)> {
    // The end record (22 bytes) and a comment of up to 64 KiB, with room
    // for a zip64 locator before it.
    let tail_len = len.min(22 + 65_535 + 20);
    let tail = crate::read_at(r, len - tail_len, tail_len, len)?;
    let end = tail.windows(4).rposition(|w| w == b"PK\x05\x06");
    Ok((tail, end))
}

/// Why a zip of `len` bytes can't be whole, if its end says so: no end
/// record, or a directory that would end after it. One of several volumes,
/// or whose sizes are its zip64 record's to say, is let be.
pub(crate) fn zip_broken<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Option<Broken>> {
    let (tail, end) = ending(r, len)?;
    let Some(record) = end.and_then(|end| tail.get(end..end + 22)) else { return Ok(Some(Broken::NoIndex)) };
    let (Some(size), Some(at)) = (le32(record, 12), le32(record, 16)) else { return Ok(None) };
    if le16(record, 4) != Some(0) || size == u32::MAX || at == u32::MAX {
        return Ok(None);
    }
    let record_at = len - tail.len() as u64 + end.unwrap_or_default() as u64;
    Ok((u64::from(at) + u64::from(size) > record_at).then_some(Broken::CutShort))
}

/// Where the directory is and how long, from the end record (and its
/// zip64 one); none when there's no end record, or it points outside.
fn directory<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Option<(u64, u64)>> {
    let (tail, end) = ending(r, len)?;
    let Some(end) = end else { return Ok(None) };
    let (mut size, mut at) = (le32(&tail, end + 12).map(u64::from), le32(&tail, end + 16).map(u64::from));
    if (size == Some(0xFFFF_FFFF) || at == Some(0xFFFF_FFFF)) && end >= 20 && &tail[end - 20..end - 16] == b"PK\x06\x07"
    {
        let record = le64(&tail, end - 12).unwrap_or(u64::MAX);
        let mut z = [0u8; 56];
        if record < len {
            r.seek(SeekFrom::Start(record))?;
            if read_up_to(r, &mut z)? == 56 && &z[..4] == b"PK\x06\x06" {
                (size, at) = (le64(&z, 40), le64(&z, 48));
            }
        }
    }
    Ok(match (at, size) {
        (Some(at), Some(size)) if at.checked_add(size).is_some_and(|e| e <= len) => Some((at, size.min(DIRECTORY_MAX))),
        _ => None,
    })
}

/// A directory entry, with where its data is.
#[derive(Clone)]
pub(crate) struct Central {
    name: String,
    pub(crate) size: u64,
    pub(crate) compressed: u64,
    crc32: u32,
    pub(crate) method: u16,
    pub(crate) encrypted: bool,
    offset: u64,
}

/// Each entry in the directory `dir`, while they parse.
fn central(dir: &[u8]) -> Vec<Central> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while dir.get(at..at + 4) == Some(b"PK\x01\x02") {
        let (Some(flags), Some(method), Some(crc32), Some(compressed), Some(size)) =
            (le16(dir, at + 8), le16(dir, at + 10), le32(dir, at + 16), le32(dir, at + 20), le32(dir, at + 24))
        else {
            break;
        };
        let (Some(name_len), Some(extra_len), Some(comment_len), Some(offset)) =
            (le16(dir, at + 28), le16(dir, at + 30), le16(dir, at + 32), le32(dir, at + 42))
        else {
            break;
        };
        let name_at = at + 46;
        let extra_at = name_at + usize::from(name_len);
        let next = extra_at + usize::from(extra_len) + usize::from(comment_len);
        let (Some(name), Some(extra)) =
            (dir.get(name_at..extra_at), dir.get(extra_at..extra_at + usize::from(extra_len)))
        else {
            break;
        };
        let mut e = Central {
            name: String::from_utf8_lossy(name).replace('\\', "/"),
            size: u64::from(size),
            compressed: u64::from(compressed),
            crc32,
            method,
            encrypted: flags & 1 == 1,
            offset: u64::from(offset),
        };
        zip64(extra, &mut e);
        out.push(e);
        at = next;
    }
    out
}

/// The sizes and offset a zip64 extra field gives, for those its entry
/// leaves at their most.
fn zip64(extra: &[u8], e: &mut Central) {
    let mut at = 0;
    while let (Some(id), Some(len)) = (le16(extra, at), le16(extra, at + 2)) {
        let body = extra.get(at + 4..at + 4 + usize::from(len)).unwrap_or_default();
        if id == 1 {
            let mut fields = body.as_chunks::<8>().0.iter().map(|c| u64::from_le_bytes(*c));
            for v in [&mut e.size, &mut e.compressed, &mut e.offset] {
                if *v == 0xFFFF_FFFF {
                    match fields.next() {
                        Some(f) => *v = f,
                        None => break,
                    }
                }
            }
            return;
        }
        at += 4 + usize::from(len);
    }
}

impl Central {
    /// Where its packed bytes start; none when it isn't where the
    /// directory says.
    pub(crate) fn body<R: Read + Seek>(&self, r: &mut R) -> io::Result<Option<u64>> {
        let mut local = [0u8; 30];
        r.seek(SeekFrom::Start(self.offset))?;
        if read_up_to(r, &mut local)? < 30 || &local[..4] != b"PK\x03\x04" {
            return Ok(None);
        }
        let skip = 30 + u64::from(le16(&local, 26).unwrap_or(0)) + u64::from(le16(&local, 28).unwrap_or(0));
        Ok(Some(self.offset + skip))
    }
}

/// The entry `name` of `r` (`len` bytes long), if it's a zip and has it.
pub(crate) fn zip_entry<R: Read + Seek>(r: &mut R, len: u64, name: &str) -> io::Result<Option<Central>> {
    if !matches!(sniff_format(r)?, Some(Format::Zip)) {
        return Ok(None);
    }
    Ok(read_zip_central(r, len)?.and_then(|entries| entries.into_iter().find(|e| e.name == name)))
}

/// `e`'s bytes, if they're no more than `max`, stored or deflated, and
/// neither encrypted nor damaged.
fn contents<R: Read + Seek>(r: &mut R, e: &Central, max: usize) -> io::Result<Option<Vec<u8>>> {
    if e.size > max as u64 {
        return Ok(None);
    }
    let Some(mut entry) = Inside::of(r, e)? else { return Ok(None) };
    let mut bytes = Vec::with_capacity(e.size as usize);
    match entry.read_to_end(&mut bytes) {
        Ok(_) => Ok((crc32fast::hash(&bytes) == e.crc32).then_some(bytes)),
        Err(e) if matches!(e.kind(), io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof) => Ok(None),
        Err(e) => Err(e),
    }
}

/// What a `ComicInfo.xml` says: its elements' text, by name.
pub(crate) fn comic_info(xml: &str) -> ComicInfo {
    let field = |tag: &str| -> Option<String> {
        let open = format!("<{tag}>");
        let start = xml.find(&open)? + open.len();
        let end = start + xml[start..].find('<')?;
        Some(palantarr_xml::unescape(xml[start..end].trim())).filter(|t| !t.is_empty())
    };
    ComicInfo {
        series: field("Series"),
        number: field("Number"),
        volume: field("Volume"),
        title: field("Title"),
        year: field("Year").and_then(|y| y.parse().ok()).filter(|y| *y > 0),
        publisher: field("Publisher"),
        web: field("Web"),
        age_rating: field("AgeRating"),
        front_cover: front_cover(xml),
    }
}

/// The page a `ComicInfo.xml` names its front cover, if it parses and names one.
fn front_cover(xml: &str) -> Option<usize> {
    let doc = palantarr_xml::parse(xml).ok()?;
    doc.descendants()
        .filter(|e| e.name == "Page" && e.attr("Type").is_some_and(|t| t.eq_ignore_ascii_case("FrontCover")))
        .find_map(|e| e.attr("Image")?.trim().parse().ok())
}

/// Image file extensions, as a comic's pages are kept.
const PAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "avif", "jxl", "bmp", "tif", "tiff"];

/// Whether an entry's path names a page: an image.
pub fn is_page(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| PAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Its pages' paths, in reading order: by name, case aside, as readers
/// and `ComicInfo.xml`'s page numbers count them.
pub fn pages(entries: &[Entry]) -> Vec<&str> {
    let mut pages: Vec<&str> = entries.iter().map(|e| e.name.as_str()).filter(|n| is_page(n)).collect();
    pages.sort_by_cached_key(|n| (n.to_lowercase(), n.to_string()));
    pages
}

/// The most of an entry unpacked whole: [`read_entry`] answers none bigger.
/// A WebAssembly component has 64 MiB for it, what it's unpacked from and
/// what its format's unpacking takes, together.
pub const ENTRY_MAX: usize = if cfg!(target_arch = "wasm32") { 16 << 20 } else { 32 << 20 };

/// Unpacks one named entry from a ZIP, RAR4, RAR5 or 7z archive (up to
/// [`ENTRY_MAX`]; a 7z's, with all before it in its solid block). A zip's
/// is read however large by [`Inside`].
pub fn read_entry(path: &std::path::Path, name: &str) -> io::Result<Option<Vec<u8>>> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    read_entry_reader(&mut f, len, name)
}

/// [`read_entry`], of `r` (`len` bytes long).
pub fn read_entry_reader<R: Read + Seek>(r: &mut R, len: u64, name: &str) -> io::Result<Option<Vec<u8>>> {
    let r = &mut BufReader::new(r);
    match sniff_format(r)? {
        Some(Format::Rar4) => crate::rar::entry_v4(r, len, name, ENTRY_MAX as u64),
        Some(Format::Rar5) => crate::rar::entry_v5(r, len, name, ENTRY_MAX as u64),
        Some(Format::SevenZ) => crate::sevenz::entry(r, name),
        Some(Format::Zip) => {
            let Some(entries) = read_zip_central(r, len)? else { return Ok(None) };
            let Some(entry) = entries.iter().find(|e| e.name == name) else { return Ok(None) };
            contents(r, entry, ENTRY_MAX)
        }
        _ => Ok(None),
    }
}

/// The comic at `path`'s cover: the page its `ComicInfo.xml` names its
/// front cover, else its first ([`pages`]). Works for ZIP (`.cbz`),
/// RAR4/RAR5 (`.cbr`) and 7z (`.cb7`) archives, a page up to [`ENTRY_MAX`].
pub fn cover(path: &std::path::Path) -> io::Result<Option<Vec<u8>>> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    cover_reader(&mut f, len)
}

/// The page that is `arch`'s cover: the one its `ComicInfo.xml` names its
/// front cover, else its first.
fn cover_page(arch: &Archive) -> Option<&str> {
    let pages = pages(&arch.entries);
    arch.comic_info.as_ref().and_then(|i| i.front_cover).and_then(|n| pages.get(n)).or(pages.first()).copied()
}

/// [`cover`], of `r` (`len` bytes long).
pub fn cover_reader<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Option<Vec<u8>>> {
    let r = &mut BufReader::new(r);
    match sniff_format(r)? {
        Some(Format::Rar4) => {
            let arch = crate::rar::v4(r, len)?;
            let Some(name) = cover_page(&arch) else { return Ok(None) };
            crate::rar::entry_v4(r, len, name, ENTRY_MAX as u64)
        }
        Some(Format::Rar5) => {
            let arch = crate::rar::v5(r, len)?;
            let Some(name) = cover_page(&arch) else { return Ok(None) };
            crate::rar::entry_v5(r, len, name, ENTRY_MAX as u64)
        }
        Some(Format::SevenZ) => {
            let arch = crate::sevenz::read(r);
            cover_page(&arch).map_or(Ok(None), |name| crate::sevenz::entry(r, name))
        }
        Some(Format::Zip) => {
            let Some(raw) = read_zip_central(r, len)? else { return Ok(None) };
            let central: Vec<Central> = raw.into_iter().filter(|e| !e.name.ends_with('/')).collect();
            let info = match central.iter().find(|e| is_comic_info(&e.name)) {
                Some(e) => contents(r, e, SMALL_MAX)?.map(|xml| comic_info(&String::from_utf8_lossy(&xml))),
                None => None,
            };
            let entries: Vec<Entry> =
                central.iter().map(|e| Entry { name: e.name.clone(), size: e.size, crc32: Some(e.crc32) }).collect();
            let pages = pages(&entries);
            let chosen = info.and_then(|i| i.front_cover).and_then(|n| pages.get(n)).or(pages.first());
            let Some(page) = chosen.and_then(|name| central.iter().find(|e| e.name == *name)) else { return Ok(None) };
            contents(r, page, ENTRY_MAX)
        }
        _ => Ok(None),
    }
}
