//! A program's file unpacked from the archive it's published in
//! ([`ProgramSource::member`](palantarr_sdk::ProgramSource::member)): the
//! one member named, and nothing else. A member that isn't a plain path, is
//! missing, a link or a folder, or is past the most a program may be is
//! refused, saying which. Nothing in the archive is ever written where its
//! own names say: only the member's bytes, to where the caller keeps it.

use std::{
    fs::File,
    io::{BufReader, Read, Write as _},
    path::Path,
};

use palantarr_sdk::{ArchiveKind, programs::is_member_path};

/// Unpacks `member` of the `kind` archive at `archive` to `to`, a file of
/// the caller's, at most `max` bytes: its size, or why not, with nothing
/// left at `to`. Reads as it goes: a tar's members until the one named.
pub fn unpack(archive: &Path, kind: ArchiveKind, member: &str, to: &Path, max: u64) -> Result<u64, String> {
    if !is_member_path(member) {
        return Err(format!("{member:?} isn't a plain path inside the archive"));
    }
    let file = File::open(archive).map_err(|e| format!("{} can't be read: {e}", archive.display()))?;
    let file = BufReader::new(file);
    let unpacked = match kind {
        ArchiveKind::Zip => from_zip(file, member, to, max),
        ArchiveKind::TarXz => from_tar(lzma_rust2::XzReader::new(file, true), member, to, max),
        ArchiveKind::TarGz => from_tar(flate2::read::GzDecoder::new(file), member, to, max),
    };
    if unpacked.is_err() {
        palantarr_sdk::disk::discard(to);
    }
    unpacked
}

fn from_zip(file: BufReader<File>, member: &str, to: &Path, max: u64) -> Result<u64, String> {
    let mut zip = zip::ZipArchive::new(file).map_err(unreadable)?;
    let entry = match zip.by_name(member) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Err(missing(member)),
        Err(e) => return Err(unreadable(e)),
    };
    fits(member, entry.is_dir(), entry.is_symlink(), entry.size(), max)?;
    copy(entry, member, to, max)
}

fn from_tar(reader: impl Read, member: &str, to: &Path, max: u64) -> Result<u64, String> {
    let mut tar = tar::Archive::new(reader);
    for entry in tar.entries().map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        let named = entry.path_bytes();
        let named = named.strip_prefix(b"./").unwrap_or(&named);
        if named.strip_suffix(b"/").unwrap_or(named) != member.as_bytes() {
            continue;
        }
        let kind = entry.header().entry_type();
        fits(member, kind.is_dir(), kind.is_symlink() || kind.is_hard_link(), entry.size(), max)?;
        if !kind.is_file() && kind != tar::EntryType::Continuous {
            return Err(format!("{member} isn't a plain file in it"));
        }
        return copy(entry, member, to, max);
    }
    Err(missing(member))
}

/// Why `member`, as its archive lists it, isn't the program's file.
fn fits(member: &str, folder: bool, link: bool, size: u64, max: u64) -> Result<(), String> {
    if link {
        Err(format!("{member} is a link in it, not the program's own file"))
    } else if folder {
        Err(format!("{member} is a folder in it, not the program's file"))
    } else if size > max {
        Err(too_big(member, max))
    } else {
        Ok(())
    }
}

/// `member`'s bytes from `from` to `to`, held to `max` whatever its
/// archive said: its size.
fn copy(from: impl Read, member: &str, to: &Path, max: u64) -> Result<u64, String> {
    let mut out = File::create(to).map_err(|e| format!("{} can't be written: {e}", to.display()))?;
    let size = std::io::copy(&mut from.take(max + 1), &mut out).map_err(unreadable)?;
    if size > max {
        return Err(too_big(member, max));
    }
    out.flush().and_then(|()| out.sync_all()).map_err(|e| format!("{} can't be written: {e}", to.display()))?;
    Ok(size)
}

fn missing(member: &str) -> String {
    format!("{member} isn't in it")
}

fn too_big(member: &str, max: u64) -> String {
    format!("{member} is more than the {max} bytes a program may be")
}

fn unreadable(e: impl std::fmt::Display) -> String {
    format!("it couldn't be unpacked: {e}")
}

#[cfg(test)]
pub(crate) mod testing {
    //! Tiny archives, built in a test.

    use std::io::Write as _;

    /// One entry of a test archive.
    pub enum Entry<'a> {
        File(&'a str, &'a [u8]),
        Dir(&'a str),
        Link(&'a str, &'a str),
    }

    /// A zip of `entries`, the files deflated.
    pub fn zip(entries: &[Entry]) -> Vec<u8> {
        use zip::write::SimpleFileOptions;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for e in entries {
            match e {
                Entry::File(name, bytes) => {
                    w.start_file(*name, options).unwrap();
                    w.write_all(bytes).unwrap();
                }
                Entry::Dir(name) => w.add_directory(*name, options).unwrap(),
                Entry::Link(name, target) => w.add_symlink(*name, *target, options).unwrap(),
            }
        }
        w.finish().unwrap().into_inner()
    }

    /// A tar of `entries`, each name written as given (even one that
    /// climbs out, as a hostile archive's would).
    pub fn tar(entries: &[Entry]) -> Vec<u8> {
        let mut b = tar::Builder::new(Vec::new());
        for e in entries {
            let mut h = tar::Header::new_gnu();
            h.set_mode(0o755);
            let (name, kind, data): (&str, _, &[u8]) = match e {
                Entry::File(name, bytes) => (name, tar::EntryType::Regular, bytes),
                Entry::Dir(name) => (name, tar::EntryType::Directory, b""),
                Entry::Link(name, target) => {
                    h.set_link_name(target).unwrap();
                    (name, tar::EntryType::Symlink, b"")
                }
            };
            h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
            h.set_entry_type(kind);
            h.set_size(data.len() as u64);
            h.set_cksum();
            b.append(&h, data).unwrap();
        }
        b.into_inner().unwrap()
    }

    /// `bytes`, xz-compressed.
    pub fn xz(bytes: &[u8]) -> Vec<u8> {
        let mut w = lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
        w.write_all(bytes).unwrap();
        w.finish().unwrap()
    }

    /// `bytes`, gzipped.
    pub fn gz(bytes: &[u8]) -> Vec<u8> {
        let mut w = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        w.write_all(bytes).unwrap();
        w.finish().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::TempDir;

    use super::{testing::Entry, *};

    const TOOL: &[u8] = b"the program's own bytes";

    /// Each kind of archive of `entries`, written in `dir`.
    fn each_kind(dir: &Path, entries: &[Entry]) -> Vec<(ArchiveKind, std::path::PathBuf)> {
        let tar = testing::tar(entries);
        [
            (ArchiveKind::Zip, "a.zip", testing::zip(entries)),
            (ArchiveKind::TarXz, "a.tar.xz", testing::xz(&tar)),
            (ArchiveKind::TarGz, "a.tar.gz", testing::gz(&tar)),
        ]
        .into_iter()
        .map(|(kind, name, bytes)| {
            let at = dir.join(name);
            std::fs::write(&at, bytes).unwrap();
            (kind, at)
        })
        .collect()
    }

    fn published() -> Vec<Entry<'static>> {
        vec![
            Entry::Dir("tool-1/"),
            Entry::File("tool-1/LICENSE", b"free"),
            Entry::Dir("tool-1/bin/"),
            Entry::File("tool-1/bin/tool", TOOL),
            Entry::Link("tool-1/bin/latest", "tool"),
            Entry::File("tool-1/bin/huge", &[7; 4096]),
        ]
    }

    #[test]
    fn only_the_member_is_unpacked_from_each_kind() {
        let dir = TempDir::new("unpack");
        for (kind, archive) in each_kind(dir.path(), &published()) {
            let to = dir.path().join(format!("{kind:?}-tool"));
            assert_eq!(unpack(&archive, kind, "tool-1/bin/tool", &to, 1024), Ok(TOOL.len() as u64), "{kind:?}");
            assert_eq!(std::fs::read(&to).unwrap(), TOOL, "{kind:?}");
        }
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left.len(), 6, "the three archives and the three programs, nothing of the archive's own: {left:?}");
    }

    #[test]
    fn a_member_missing_a_link_a_folder_or_too_big_is_refused_and_nothing_written() {
        let dir = TempDir::new("unpack-refused");
        for (kind, archive) in each_kind(dir.path(), &published()) {
            let to = dir.path().join("kept");
            let refused = |member: &str, max: u64| unpack(&archive, kind, member, &to, max).unwrap_err();
            let why = refused("tool-1/bin/nothing", 1024);
            assert!(why.contains("tool-1/bin/nothing isn't in it"), "{kind:?}: {why}");
            let why = refused("tool-1/bin/latest", 1024);
            assert!(why.contains("is a link"), "{kind:?}: {why}");
            let why = refused("tool-1/bin", 1024);
            assert!(why.contains("is a folder") || why.contains("isn't in it"), "{kind:?}: {why}");
            let why = refused("tool-1/bin/huge", 1024);
            assert!(why.contains("more than the 1024 bytes"), "{kind:?}: {why}");
            assert!(!to.exists(), "{kind:?}: nothing kept");
        }
    }

    #[test]
    fn a_member_that_climbs_out_is_refused_before_the_archive_is_read() {
        let dir = TempDir::new("unpack-climb");
        let evil = [Entry::File("../escaped", TOOL), Entry::File("/etc/tool", TOOL), Entry::File("ok/tool", TOOL)];
        for (kind, archive) in each_kind(dir.path(), &evil) {
            let to = dir.path().join("kept");
            for member in ["../escaped", "/etc/tool", "ok/../../escaped", "ok\\tool"] {
                let why = unpack(&archive, kind, member, &to, 1024).unwrap_err();
                assert!(why.contains("isn't a plain path"), "{kind:?} {member}: {why}");
            }
            assert!(!to.exists() && !dir.path().parent().unwrap().join("escaped").exists());
        }
    }

    #[test]
    fn an_archive_that_isnt_one_says_so() {
        let dir = TempDir::new("unpack-junk");
        let junk = dir.path().join("a.zip");
        std::fs::write(&junk, b"not an archive").unwrap();
        for kind in [ArchiveKind::Zip, ArchiveKind::TarXz, ArchiveKind::TarGz] {
            let why = unpack(&junk, kind, "tool", &dir.path().join("kept"), 1024).unwrap_err();
            assert!(why.contains("couldn't be unpacked") || why.contains("isn't in it"), "{kind:?}: {why}");
        }
    }
}
