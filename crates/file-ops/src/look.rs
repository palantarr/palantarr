//! What a folder kept in step has on the disk, read only once it's still: a
//! program may be writing it as it's looked at.
//!
//! A file is still once its size and time have been the same for a while,
//! and are the same after it's read. Its digest is then taken for what it
//! holds until either changes; but a time is coarse on some disks, so the
//! first look after that reads it again. The clock only says when to look:
//! what changed is decided by digests.

use std::{
    fs::{File, Metadata},
    io::{self, Read as _},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use palantarr_sdk::{USER_FILE_MAX_BYTES, UserFile, byte_size};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::folder::Opened;

/// How much of a file is read at a time: a small share of what a hosted
/// call may hold.
pub const PART: u64 = 8 << 20;

pub const WRITING: &str = "it's still being written: looked at again shortly";

/// What a file looks like without reading it: compared only for being the
/// same.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    size: u64,
    modified: String,
}

impl Stamp {
    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn of(m: &Metadata) -> Stamp {
        let since = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        Stamp { size: m.len(), modified: since.map(|d| d.as_nanos().to_string()).unwrap_or_default() }
    }

    /// Of the file at `path` itself, no link followed.
    pub fn at(path: &Path) -> std::io::Result<Stamp> {
        std::fs::symlink_metadata(path).map(|m| Stamp::of(&m))
    }
}

/// A file as it was last looked at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    stamp: Stamp,
    /// Since when, in seconds, it's been so.
    since: u64,
    digest: Option<String>,
    /// Whether it was read a second time, a while after the first.
    again: bool,
}

impl Look {
    /// Of a file just put in place with the bytes `digest`: known, and read
    /// again once it's still, as any other.
    pub fn placed(stamp: Stamp, digest: &str) -> Look {
        Look { stamp, since: now(), digest: Some(digest.to_owned()), again: false }
    }

    /// The digest it's known to have, if it's still as `stamp` says.
    pub fn known(&self, stamp: &Stamp) -> Option<&str> {
        self.digest.as_deref().filter(|_| self.stamp == *stamp)
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What's found of a file on the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Gone,
    Is(UserFile),
    /// It's being written, or was just now.
    Moving,
    /// It can't be read, or kept, and why.
    Not(String),
}

/// The SHA-256 of the file at `path`, and its size.
pub fn read(path: &Path) -> io::Result<UserFile> {
    let mut file = File::open(path)?;
    let (mut hash, mut size, mut part) = (Sha256::new(), 0, Vec::new());
    loop {
        part.clear();
        let n = (&mut file).take(PART).read_to_end(&mut part)?;
        if n == 0 {
            return Ok(UserFile { sha256: hex::encode(hash.finalize()), size });
        }
        hash.update(&part);
        size += n as u64;
    }
}

/// Looks at `path` in `folder`, given how it last looked, which is noted:
/// still for `settle` seconds, it's what it is.
pub fn at(folder: &Opened, path: &str, last: &mut Option<Look>, settle: u64) -> Found {
    let real = match folder.at(path) {
        Ok(real) => real,
        Err(why) => return Found::Not(why),
    };
    let stamp = match Stamp::at(&real) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            *last = None;
            return Found::Gone;
        }
        Err(e) => return Found::Not(unread(&e)),
        Ok(stamp) => stamp,
    };
    if stamp.size() > USER_FILE_MAX_BYTES {
        return Found::Not(format!("it's larger than a shared file may be ({})", byte_size(USER_FILE_MAX_BYTES)));
    }
    let now = now();
    let fresh = |stamp: Stamp| Look { stamp, since: now, digest: None, again: false };
    // Looked at another way, or by a clock that's gone back: from now.
    let mut look = last.take().filter(|l| l.stamp == stamp && l.since <= now).unwrap_or_else(|| fresh(stamp.clone()));
    let still = now - look.since >= settle;
    let known = look.digest.clone().filter(|_| look.again || !still);
    if let Some(sha256) = known {
        *last = Some(look);
        return Found::Is(UserFile { sha256, size: stamp.size() });
    }
    if !still {
        *last = Some(look);
        return Found::Moving;
    }
    let is = match read(&real) {
        Ok(is) => is,
        Err(e) => {
            *last = Some(look);
            return Found::Not(unread(&e));
        }
    };
    let after = Stamp::at(&real).ok();
    if after.as_ref() != Some(&stamp) || is.size != stamp.size() {
        *last = after.map(fresh);
        return Found::Moving;
    }
    match look.digest.replace(is.sha256.clone()) {
        Some(before) if before != is.sha256 => {
            // Written again within one tick of the disk's clock.
            *last = Some(fresh(stamp));
            return Found::Moving;
        }
        before => (look.again, look.since) = (before.is_some(), now),
    }
    *last = Some(look);
    Found::Is(is)
}

/// Why a file there can't be read: most often, a program has it to itself.
fn unread(e: &io::Error) -> String {
    /// Windows' for a file, or a part of one, another program has.
    const HELD: [i32; 2] = [32, 33];
    match e.raw_os_error() {
        Some(code) if cfg!(windows) && HELD.contains(&code) => {
            "a program has it open: it's left until it's closed".into()
        }
        _ => format!("it can't be read, or a program has it open: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_cant_be_read_says_a_program_may_have_it() {
        assert!(unread(&io::Error::other("the disk is gone")).contains("the disk is gone"));
        let held = unread(&io::Error::from_raw_os_error(32));
        assert!(held.contains("a program has it open"), "{held}");
        assert_eq!(held.contains("until it's closed"), cfg!(windows));
    }
}
