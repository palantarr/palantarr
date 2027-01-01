//! A 7z's (`.7z`, `.cb7`) entries, from its header (`sevenz-rust2`, which
//! unpacks the header when it's compressed), and one entry's bytes. An
//! entry is unpacked only when it and everything before it in its block
//! are within a limit (small, for its `ComicInfo.xml`): a solid block is
//! unpacked from its start, and never the whole archive.

use std::io::{self, Read, Seek};

use sevenz_rust2::{BlockDecoder, Password};

use crate::archive::{Archive, ENTRY_MAX, Entry, SMALL_MAX, comic_info, is_comic_info};

pub(crate) const MAGIC: &[u8] = b"7z\xBC\xAF\x27\x1C";

/// The most memory unpacking the header, or a block, may take, in KiB: in a
/// WebAssembly component, what [`ENTRY_MAX`] leaves.
const MEMORY_KB: usize = if cfg!(target_arch = "wasm32") { 32 << 10 } else { 64 << 10 };

/// A 7z's entries; an empty one if its header can't be read (encrypted,
/// damaged).
pub(crate) fn read<R: Read + Seek>(r: &mut R) -> Archive {
    let Some(a) = header(r) else { return Archive::default() };
    let entries = a
        .files
        .iter()
        .filter(|f| !f.is_directory && !f.is_anti_item)
        .map(|f| Entry { name: f.name.replace('\\', "/"), size: f.size, crc32: f.has_crc.then_some(f.crc as u32) })
        .collect();
    let comic_info = a
        .files
        .iter()
        .position(|f| f.has_stream && !f.is_directory && is_comic_info(&f.name))
        // Its entries are listed all the same: one of them damaged says so when it's read.
        .and_then(|i| unpacked(r, &a, i, SMALL_MAX as u64).ok().flatten())
        .map(|xml| comic_info(&String::from_utf8_lossy(&xml)));
    Archive { entries, comic_info }
}

/// Entry `name`'s bytes, if unpacking its block up to it is within
/// [`ENTRY_MAX`]; an error when it can't be unpacked (damaged, or packed in
/// a way not known here).
pub(crate) fn entry<R: Read + Seek>(r: &mut R, name: &str) -> io::Result<Option<Vec<u8>>> {
    let Some(a) = header(r) else { return Ok(None) };
    let named = |f: &sevenz_rust2::ArchiveEntry| f.has_stream && !f.is_directory && f.name.replace('\\', "/") == name;
    let Some(i) = a.files.iter().position(named) else { return Ok(None) };
    unpacked(r, &a, i, ENTRY_MAX as u64)
}

/// The archive's header, if it can be read.
fn header<R: Read + Seek>(r: &mut R) -> Option<sevenz_rust2::Archive> {
    sevenz_rust2::Archive::read_with_memory_limit(r, &Password::empty(), MEMORY_KB).ok()
}

/// File `i`'s bytes, if unpacking its block up to it is `max` at most.
fn unpacked<R: Read + Seek>(r: &mut R, a: &sevenz_rust2::Archive, i: usize, max: u64) -> io::Result<Option<Vec<u8>>> {
    let block = a.stream_map.file_block_index.get(i).copied().flatten();
    let Some((block, first)) = block.and_then(|b| Some((b, *a.stream_map.block_first_file_index.get(b)?))) else {
        return Ok(None);
    };
    let upto: u64 = a.files.iter().take(i + 1).skip(first).map(|f| f.size).sum();
    if upto > max || a.is_file_encrypted(i) {
        return Ok(None);
    }
    let target = &a.files[i].name;
    let password = Password::empty();
    let mut found = None;
    let decoder = BlockDecoder::new_with_memory_limit(1, MEMORY_KB, block, a, &password, r);
    let read = decoder.for_each_entries(&mut |e, body: &mut dyn Read| {
        if &e.name != target {
            std::io::copy(&mut body.take(max), &mut std::io::sink())?;
            return Ok(true);
        }
        let mut bytes = Vec::with_capacity(e.size.min(max) as usize);
        body.take(max).read_to_end(&mut bytes)?;
        found = Some(bytes);
        Ok(false)
    });
    read.map_err(io::Error::other)?;
    Ok(found)
}
