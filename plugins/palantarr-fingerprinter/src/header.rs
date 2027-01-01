//! What a file's own bytes say it is: its format, and the platform it's for.

use std::io::{self, Cursor, Read, Seek};
use std::path::Path;

use palantarr_probe::{ENTRY_MAX, Entry, HEAD};
use palantarr_sdk::file_tag::READ;
use palantarr_titles::platform::{PLATFORMS, SHARED_EXTENSIONS};

use crate::source::Source;
use crate::{cartridge, disc, sheet};

/// How sure a header is.
pub const HEADER: u8 = READ + 5;
/// The most ROMs inside an archive that are read.
const LOOKED_INTO: usize = 3;

/// What a file's bytes say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The extensions its content may carry, the likeliest first.
    pub formats: &'static [&'static str],
    pub platform: For,
    pub confidence: u8,
    /// What said so.
    pub why: String,
}

/// Which platform a file is for, as its bytes say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    /// This one.
    Platform(&'static str),
    /// None: it's another kind of file.
    None,
    /// They don't say.
    Unsaid,
}

impl Header {
    pub fn of(formats: &'static [&'static str], platform: &'static str, why: impl Into<String>) -> Self {
        Header { formats, platform: For::Platform(platform), confidence: HEADER, why: why.into() }
    }

    /// One that says its format, and `platform` of what it's for.
    pub fn format(formats: &'static [&'static str], platform: For, why: impl Into<String>) -> Self {
        Header { formats, platform, confidence: HEADER, why: why.into() }
    }
}

/// What the file at `path` says, `src` its bytes; none when they say
/// nothing known here. A sheet's tracks are read beside it.
pub fn read<R: Read + Seek>(src: &mut Source<R>, path: &Path) -> io::Result<Option<Header>> {
    if let Some(h) = alone(src)? {
        return Ok(Some(h));
    }
    sheet::read(src, path)
}

/// What `src` says by itself.
fn alone<R: Read + Seek>(src: &mut Source<R>) -> io::Result<Option<Header>> {
    let head = src.at(0, HEAD)?;
    match palantarr_probe::kinds(&head) {
        [] => {}
        formats @ ["zip" | "rar" | "7z", ..] => return archive(src, formats).map(Some),
        formats => return Ok(Some(Header::format(formats, For::None, format!("a {} file's header", formats[0])))),
    }
    if let Some(formats) = other_media(&head) {
        return Ok(Some(Header::format(formats, For::None, format!("a {} file's header", formats[0]))));
    }
    match disc::read(src, &head)? {
        Some(h) => Ok(Some(h)),
        None => cartridge::read(src, &head),
    }
}

/// Formats `palantarr-probe` doesn't read: pictures and books.
fn other_media(head: &[u8]) -> Option<&'static [&'static str]> {
    let at = |from: usize, magic: &[u8]| head.get(from..from + magic.len()) == Some(magic);
    match () {
        () if at(0, &[0xFF, 0xD8, 0xFF]) => Some(&["jpg", "jpeg"]),
        () if at(0, b"\x89PNG\r\n\x1a\n") => Some(&["png"]),
        () if at(0, b"GIF8") => Some(&["gif"]),
        () if at(0, b"RIFF") && at(8, b"WEBP") => Some(&["webp"]),
        () if at(60, b"BOOKMOBI") => Some(&["mobi", "azw3", "azw"]),
        () => None,
    }
}

/// Whether a file named `name` is some platform's: by an extension other
/// media don't share, or a cartridge's or disc's image.
fn is_rom(name: &str) -> bool {
    let ext = extension(name);
    let own = !SHARED_EXTENSIONS.contains(&ext.as_str()) && PLATFORMS.iter().any(|p| p.keeps(&ext));
    own || ["bin", "iso", "img"].contains(&ext.as_str())
}

/// `name`'s extension, lower case; empty for none.
pub fn extension(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// An archive goes by the first ROM inside it that says what it's for, else
/// by one's extension. Pages and nothing else are a comic's.
fn archive<R: Read + Seek>(src: &mut Source<R>, formats: &'static [&'static str]) -> io::Result<Header> {
    let len = src.len;
    let said = |platform, why: String| Header::format(formats, platform, why);
    // A damaged directory is no failure to read the file.
    let entries = match palantarr_probe::archive_reader(src.inner(), len) {
        Ok(Some(a)) => a.entries,
        _ => return Ok(said(For::Unsaid, format!("a {} archive's header", formats[0]))),
    };
    let roms: Vec<&Entry> = entries.iter().filter(|e| is_rom(&e.name)).take(LOOKED_INTO).collect();
    for rom in roms.iter().filter(|e| e.size <= ENTRY_MAX as u64) {
        let Ok(Some(bytes)) = palantarr_probe::read_entry_reader(src.inner(), len, &rom.name) else { continue };
        let inside = Source::new(Cursor::new(bytes)).and_then(|mut s| {
            let head = s.at(0, HEAD)?;
            Ok(disc::read(&mut s, &head)?.or(cartridge::read(&mut s, &head)?))
        })?;
        if let Some(Header { platform: platform @ For::Platform(_), why, confidence, .. }) = inside {
            return Ok(Header { formats, platform, confidence, why: format!("{}, inside it: {why}", rom.name) });
        }
    }
    for rom in roms {
        let ext = extension(&rom.name);
        if let Some(only) = only_keeping(&ext) {
            let why = format!("{}, inside it: only its files are .{ext}", rom.name);
            return Ok(Header { formats, platform: For::Platform(only), confidence: crate::judge::EXTENSION, why });
        }
    }
    let pages = entries.iter().filter(|e| palantarr_probe::is_page(&e.name)).count();
    let comic = pages > 0 && entries.iter().all(|e| palantarr_probe::is_page(&e.name) || e.name.ends_with(".xml"));
    let platform = if comic { For::None } else { For::Unsaid };
    Ok(said(platform, format!("a {} archive's header", formats[0])))
}

/// The one platform whose files have extension `ext`, where other media
/// don't share it; none for several.
pub fn only_keeping(ext: &str) -> Option<&'static str> {
    if SHARED_EXTENSIONS.contains(&ext) || palantarr_titles::platform::FOLDER_ONLY.contains(&ext) {
        return None;
    }
    let mut keeping = PLATFORMS.iter().filter(|p| p.keeps(ext));
    match (keeping.next(), keeping.next()) {
        (Some(only), None) => Some(only.id),
        _ => None,
    }
}
