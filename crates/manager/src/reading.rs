//! How much of a library's files a scan reads: each to its end once, for
//! its hashes, for so long a scan; or none of them, a file then known by
//! its size and its ends ([`FileRecord::content`]).

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use palantarr_sdk::{Resolved, Setting, SettingKind, runtime::PluginError};

use crate::file_tags::{self, FileRecord};
use crate::hash::{Hashes, Stamp, hash_file, stamp_of, stand};
use crate::{Collection, Graded, History, Own, Read, ScanSummary};

/// How long a scan reads files for, before it keeps what it has: the rest
/// are read by the next scans.
const READING_FOR: Duration = Duration::from_secs(600);

/// How a manager that knows its titles by their files' bytes reads them: its
/// `wholeFiles` setting.
#[derive(Clone, Debug)]
pub struct Reading {
    /// Whether a scan reads each file whole, for its hashes; else only what
    /// its name, its header and an archive's directory say.
    pub whole_files: bool,
    /// How long one scan reads for (no setting).
    pub reading_for: Duration,
}

impl Default for Reading {
    fn default() -> Self {
        Self { whole_files: true, reading_for: READING_FOR }
    }
}

impl Own for Reading {
    fn read(settings: &Resolved) -> Self {
        Self { whole_files: settings.bool("wholeFiles").unwrap_or(true), ..Self::default() }
    }

    fn settings(every: Vec<Setting>, template: Setting) -> Vec<Setting> {
        [every, vec![Self::setting(), template]].concat()
    }
}

impl Reading {
    /// Its setting, for a manager with others of its own.
    pub fn setting() -> Setting {
        Setting::new("wholeFiles", "Read whole files", SettingKind::Bool).default_value(true).describe(
            "Read every file to its end when it's first scanned, for its hashes. Off, only its name, its header and an archive's list of files are read: much quicker over a network.",
        )
    }

    /// Follows the files moved among those `read` of the library at `root`
    /// ([`Collection::follow_moves`]): by their hashes where files are read
    /// whole, else by their content's.
    pub async fn follow<T: Graded + OfBytes + PartialEq>(
        &self,
        titles: &Collection<T>,
        history: &History,
        kept: &mut Vec<T>,
        root: &Path,
        read: impl Iterator<Item = (&str, &Bytes)>,
    ) -> Result<(), PluginError> {
        let whole = self.whole_files;
        let read: Vec<_> = read
            .filter_map(|(path, b)| {
                let hash = if whole { b.hashes.as_ref().map(|h| h.sha1.as_str()) } else { b.content.as_deref() };
                Some(Read { path, hash: hash? })
            })
            .collect();
        titles.follow_moves(history, kept, root, &read, if whole { T::sha1 } else { T::content }).await
    }
}

/// A library's file as a scan read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bytes {
    /// As it was when it was read.
    pub stamp: Option<Stamp>,
    /// None: it wasn't read whole.
    pub hashes: Option<Hashes>,
    /// [`FileRecord::content`], where it's kept.
    pub content: Option<String>,
}

impl Bytes {
    /// The library's file at `path`, just put there, its bytes hashed to
    /// `hashes` if they were: as the next scan reads it.
    pub async fn placed(path: &Path, hashes: Option<Hashes>) -> Self {
        let content = match file_tags::hashed(path).await {
            Ok(content) => Some(content),
            Err(e) => {
                tracing::warn!(file = %path.display(), error = %e, "its content wasn't read: the next scan does");
                None
            }
        };
        Self { stamp: stamp_of(path).await, hashes, content }
    }
}

/// A record of a file, known by its bytes ([`of_bytes!`](crate::of_bytes)).
pub trait OfBytes {
    fn sha1(&self) -> Option<&str>;
    fn content(&self) -> Option<&str>;
    /// Its file's hashes, if they were read when the file was as `now` says.
    fn hashed_at(&self, now: Option<Stamp>) -> Option<Hashes>;
    /// Whether its file isn't as it was when last read: changed, or read
    /// whole only now.
    fn changed(&self, read: &Bytes) -> bool;
    /// Its file as it was `read`.
    fn took(&mut self, read: Bytes);

    /// Whether its file's bytes are those `read`: by their hash where both
    /// were read whole.
    fn is_of(&self, read: &Bytes) -> bool {
        match (&read.hashes, self.sha1()) {
            (Some(theirs), Some(ours)) => theirs.sha1 == ours,
            _ => read.content.is_some() && read.content.as_deref() == self.content(),
        }
    }
}

/// [`OfBytes`] for a record keeping its file's `crc32`, `sha1`, `content`,
/// `size_bytes` and `file_modified`.
#[macro_export]
macro_rules! of_bytes {
    ($record:ty) => {
        impl $crate::OfBytes for $record {
            fn sha1(&self) -> Option<&str> {
                self.sha1.as_deref()
            }
            fn content(&self) -> Option<&str> {
                self.content.as_deref()
            }
            fn hashed_at(&self, now: Option<$crate::hash::Stamp>) -> Option<$crate::hash::Hashes> {
                if !$crate::hash::stand(now, self.size_bytes, self.file_modified) {
                    return None;
                }
                let (crc32, sha1) = self.crc32.clone().zip(self.sha1.clone())?;
                Some($crate::hash::Hashes { crc32, sha1, size: self.size_bytes? })
            }
            fn changed(&self, read: &$crate::Bytes) -> bool {
                !$crate::hash::stand(read.stamp, self.size_bytes, self.file_modified)
                    || (read.hashes.is_some() && self.sha1.is_none())
            }
            fn took(&mut self, read: $crate::Bytes) {
                self.size_bytes = read.stamp.map(|(size, _)| size).or(read.hashes.as_ref().map(|h| h.size));
                self.file_modified = read.stamp.map(|(_, modified)| modified);
                (self.crc32, self.sha1) = read.hashes.map(|h| (h.crc32, h.sha1)).unzip();
                self.content = read.content;
            }
        }
    };
}

/// One scan's reading of the files of the library at `root`, whose `tags`
/// are what's kept of each ([`file_tags::library_tags`]).
#[derive(Debug)]
pub struct Reader<'a> {
    reading: &'a Reading,
    root: &'a Path,
    tags: &'a HashMap<String, FileRecord>,
    since: Option<Instant>,
}

impl<'a> Reader<'a> {
    pub fn new(reading: &'a Reading, root: &'a Path, tags: &'a HashMap<String, FileRecord>) -> Self {
        Self { reading, root, tags, since: None }
    }

    /// The library's file at `rel`, which `kept` holds if any title does. It's
    /// read whole only when it isn't as it was when last read, by this title
    /// or by a scan that kept none for it, and while there's time (one file
    /// at least). None: left for the next scan, or it can't be read, either
    /// said in `summary`.
    pub async fn read<T: OfBytes>(&mut self, rel: &str, kept: Option<&T>, summary: &mut ScanSummary) -> Option<Bytes> {
        let path = self.root.join(rel);
        let stamp = stamp_of(&path).await;
        let tagged = self.tags.get(rel).filter(|t| stand(stamp, t.size_bytes, t.modified));
        let hashes = kept.and_then(|k| k.hashed_at(stamp)).or_else(|| tagged?.hashes.clone());
        let read = Bytes { stamp, hashes, content: tagged.map(|t| t.content.clone()) };
        if read.hashes.is_some() || !self.reading.whole_files {
            return Some(read);
        }
        if self.since.is_some_and(|since| since.elapsed() >= self.reading.reading_for) {
            summary.unread += 1;
            return None;
        }
        self.since.get_or_insert_with(Instant::now);
        let hashes = match hash_file(path).await {
            Ok(hashes) => hashes,
            Err(e) => {
                summary.failures.push(format!("{rel}: {e}"));
                return None;
            }
        };
        if let Err(e) = file_tags::keep_hashes(rel, stamp, &hashes).await {
            tracing::warn!(file = rel, error = %e, "its hashes weren't kept: it's read again if no title is");
        }
        Some(Bytes { hashes: Some(hashes), ..read })
    }
}
