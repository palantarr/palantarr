//! An archive someone sent, read by the names its format has: nothing in
//! it says where anything is written. Held to limits as it's read, whatever
//! it says of itself: small when packed, it may be anything once read, so
//! what's kept in memory of it has a limit too ([`tests`] hold it to one).

use std::{
    cell::Cell,
    fmt,
    fs::File,
    io::{self, BufRead as _, BufReader, Read, Seek, SeekFrom},
    marker::PhantomData,
    path::Path,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use palantarr_sdk::DOC_MAX_BYTES;
use serde::{
    Deserializer as _,
    de::{DeserializeOwned, Error as _, SeqAccess, Visitor},
};
use tokio::sync::mpsc;
use zip::{ZipArchive, result::ZipError};

/// The most an archive's list of entries may be, in bytes, and entries.
const LIST_MAX: u64 = 64 << 20;
const ENTRIES_MAX: u64 = 200_000;
/// What's read past the list to find it.
const LIST_BESIDE: u64 = 1 << 20;
/// All that's read of one, unpacked.
const READ_MAX: u64 = 12 << 30;
/// A line of one: a document with its envelope.
pub const LINE_MAX: usize = DOC_MAX_BYTES + (256 << 10);
/// What a list in it is: things, bytes, and the bytes of one.
pub const THINGS_MAX: usize = 200_000;
const THINGS_BYTES: u64 = 64 << 20;
const THING_MAX: u64 = 64 << 10;
/// What's passed on of a file at a time.
const PART: usize = 1 << 20;

/// The archive's file, read by several at once, each where it is.
#[derive(Clone)]
struct Shared {
    file: Arc<Mutex<File>>,
    at: u64,
    len: u64,
    /// What may still be read, while its list is.
    left: Arc<AtomicU64>,
}

impl Read for Shared {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        file.seek(SeekFrom::Start(self.at))?;
        let n = file.read(buf)?;
        self.at += n as u64;
        take_off(&self.left, n, "its list isn't what its end says")?;
        Ok(n)
    }
}

impl Seek for Shared {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.len.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = at.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

#[derive(Clone)]
pub struct Archive {
    zip: ZipArchive<Shared>,
    /// What may still be read of it.
    left: Arc<AtomicU64>,
}

/// One of an archive's, as its list has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub crc: u32,
}

fn unreadable(e: impl std::fmt::Display) -> String {
    format!("the archive can't be read: {e}")
}

/// The number at `at` in `b`, `N` bytes, least first.
fn number<const N: usize>(b: &[u8], at: usize) -> u64 {
    b.get(at..at + N).unwrap_or_default().iter().rev().fold(0, |n, byte| n << 8 | u64::from(*byte))
}

/// How many entries the file's end says it lists, in how many bytes: asked
/// before the list is read, which takes memory for each.
fn listed(file: &mut (impl Read + Seek), len: u64) -> io::Result<Option<(u64, u64)>> {
    let mut tail = vec![];
    // The end's record (22 bytes), and before it where a larger one's is (20).
    file.seek(SeekFrom::Start(len.saturating_sub(42)))?;
    file.take(42).read_to_end(&mut tail)?;
    let Some(end) = tail.len().checked_sub(22).filter(|&end| tail[end..].starts_with(b"PK\x05\x06")) else {
        return Ok(None);
    };
    // With a comment, there may be another end in it, or before: none here has.
    if number::<2>(&tail, end + 20) != 0 {
        return Ok(None);
    }
    let (entries, bytes) = (number::<2>(&tail, end + 10), number::<4>(&tail, end + 12));
    if entries != 0xFFFF && bytes != 0xFFFF_FFFF && number::<4>(&tail, end + 16) != 0xFFFF_FFFF {
        return Ok(Some((entries, bytes)));
    }
    if end < 20 || !tail[end - 20..].starts_with(b"PK\x06\x07") {
        return Ok(None);
    }
    let mut record = vec![];
    file.seek(SeekFrom::Start(number::<8>(&tail, end - 12)))?;
    file.take(56).read_to_end(&mut record)?;
    let is_one = record.len() == 56 && record.starts_with(b"PK\x06\x06");
    Ok(is_one.then(|| (number::<8>(&record, 32), number::<8>(&record, 40))))
}

impl Archive {
    pub async fn open(path: &Path) -> Result<Archive, String> {
        let path = path.to_owned();
        on_disk(move || {
            let mut file = File::open(path).map_err(unreadable)?;
            let len = file.metadata().map_err(unreadable)?.len();
            let (entries, bytes) = match listed(&mut file, len).map_err(unreadable)? {
                None => return Err("it isn't an archive palantarr made, or it was cut short".into()),
                Some((entries, bytes)) if entries > ENTRIES_MAX || bytes > LIST_MAX => {
                    return Err("it lists more files than an archive of someone's data has".into());
                }
                Some(listed) => listed,
            };
            // The end found may be another than the one looked at: no more is
            // read than that one said, and it's as many.
            let left = Arc::new(AtomicU64::new(bytes + LIST_BESIDE));
            let shared = Shared { file: Arc::new(Mutex::new(file)), at: 0, len, left: left.clone() };
            let zip = ZipArchive::new(shared).map_err(unreadable)?;
            if zip.len() as u64 != entries {
                return Err(unreadable("its list isn't what its end says"));
            }
            left.store(u64::MAX, Ordering::Relaxed);
            Ok(Archive { zip, left: Arc::new(AtomicU64::new(READ_MAX)) })
        })
        .await
    }

    /// The names after `folder` and before `ending` of the entries so named.
    pub fn named(&self, folder: &str, ending: &str) -> Vec<String> {
        let named = |n: &str| Some(n.strip_prefix(folder)?.strip_suffix(ending)?.to_owned());
        let mut names: Vec<String> = self.zip.file_names().filter_map(|n| named(&n.ok()?)).collect();
        names.sort();
        names
    }

    /// Every entry, in its list's order.
    pub async fn entries(&self) -> Result<Vec<Entry>, String> {
        let mut archive = self.clone();
        on_disk(move || {
            let count = archive.zip.len();
            let one = |i| {
                let e = archive.zip.by_index_raw(i).map_err(unreadable)?;
                Ok(Entry { name: e.name().map_err(unreadable)?.into_owned(), size: e.size(), crc: e.crc32() })
            };
            (0..count).map(one).collect()
        })
        .await
    }

    /// Reads `name` with `read`, off the runtime's threads: none, there's
    /// no such entry.
    async fn reading<T: Send + 'static>(
        &self,
        name: &str,
        read: impl FnOnce(&mut dyn Read) -> Result<T, String> + Send + 'static,
    ) -> Result<Option<T>, String> {
        let (mut archive, name) = (self.clone(), name.to_owned());
        on_disk(move || {
            let entry = match archive.zip.by_name(&name) {
                Ok(entry) => entry,
                Err(ZipError::FileNotFound) => return Ok(None),
                Err(e) => return Err(unreadable(e)),
            };
            read(&mut Counted { from: entry, left: &archive.left }).map(Some)
        })
        .await
    }

    /// The JSON in `name`, at most `max` bytes: its default, if it isn't there.
    pub async fn json<T: DeserializeOwned + Default + Send + 'static>(
        &self,
        name: &str,
        max: u64,
    ) -> Result<T, String> {
        let said = name.to_owned();
        let read = move |entry: &mut dyn Read| {
            let mut bytes = vec![];
            entry.take(max + 1).read_to_end(&mut bytes).map_err(unreadable)?;
            if bytes.len() as u64 > max {
                return Err(format!("{said} is larger than it may be"));
            }
            serde_json::from_slice(&bytes).map_err(|e| format!("{said} isn't as it should be: {e}"))
        };
        Ok(self.reading(name, read).await?.unwrap_or_default())
    }

    /// The things in the list `name`, one at a time: none, it isn't there.
    pub fn things<T: DeserializeOwned + Send + 'static>(&self, name: &str) -> mpsc::Receiver<Result<T, String>> {
        self.passed_on(name, Missing::Empty, |entry, tx| {
            let left = Cell::new(THING_MAX);
            let entry = OneByOne { from: BufReader::new(entry.take(THINGS_BYTES)), left: &left };
            let things = Things { tx, left: &left, of: PhantomData };
            serde_json::Deserializer::from_reader(entry)
                .deserialize_seq(things)
                .map_err(|e| format!("it isn't as it should be: {e}"))
        })
    }

    /// The lines of `name`, as they're read.
    pub fn lines(&self, name: &str) -> mpsc::Receiver<Result<Line, String>> {
        self.passed_on(name, Missing::Fails, |entry, tx| {
            let mut entry = BufReader::new(entry);
            loop {
                let mut line = vec![];
                let n = (&mut entry).take(LINE_MAX as u64 + 1).read_until(b'\n', &mut line).map_err(unreadable)?;
                if n == 0 {
                    return Ok(());
                }
                let long = n > LINE_MAX;
                if long && line.last() != Some(&b'\n') {
                    entry.skip_until(b'\n').map_err(unreadable)?;
                }
                let line = if long { Line::TooLong } else { Line::Whole(line) };
                if tx.blocking_send(Ok(line)).is_err() {
                    return Ok(());
                }
            }
        })
    }

    /// The bytes of `name`, a part at a time, at most `max`.
    pub fn parts(&self, name: &str, max: u64) -> mpsc::Receiver<Result<Vec<u8>, String>> {
        self.passed_on(name, Missing::Fails, move |entry, tx| {
            let mut entry = entry.take(max);
            loop {
                let mut part = Vec::with_capacity(PART);
                (&mut entry).take(PART as u64).read_to_end(&mut part).map_err(unreadable)?;
                if part.is_empty() || tx.blocking_send(Ok(part)).is_err() {
                    return Ok(());
                }
            }
        })
    }

    fn passed_on<T: Send + 'static>(
        &self,
        name: &str,
        missing: Missing,
        read: impl FnOnce(&mut dyn Read, &mpsc::Sender<Result<T, String>>) -> Result<(), String> + Send + 'static,
    ) -> mpsc::Receiver<Result<T, String>> {
        let (tx, rx) = mpsc::channel(2);
        let (archive, name) = (self.clone(), name.to_owned());
        tokio::spawn(async move {
            let into = tx.clone();
            let why = match archive.reading(&name, move |entry| read(entry, &into)).await {
                Ok(Some(())) => return,
                Ok(None) if missing == Missing::Empty => return,
                Ok(None) => format!("{name} isn't in it"),
                Err(why) => format!("{name}: {why}"),
            };
            let _ = tx.send(Err(why)).await;
        });
        rx
    }
}

/// A line of an entry's.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    Whole(Vec<u8>),
    /// Longer than a document may be, and passed over.
    TooLong,
}

/// What an entry that isn't there is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Missing {
    Empty,
    Fails,
}

/// Reads a list, each thing of it no longer than it may be.
struct OneByOne<'a, R> {
    from: R,
    left: &'a Cell<u64>,
}

impl<R: Read> Read for OneByOne<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.from.read(buf)?;
        let left = self.left.get().checked_sub(n as u64);
        self.left.set(left.ok_or_else(|| io::Error::other("one thing in it is larger than it may be"))?);
        Ok(n)
    }
}

/// Passes a list's things on as they're read.
struct Things<'a, T> {
    tx: &'a mpsc::Sender<Result<T, String>>,
    left: &'a Cell<u64>,
    of: PhantomData<T>,
}

impl<'de, T: DeserializeOwned> Visitor<'de> for Things<'_, T> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut all: A) -> Result<(), A::Error> {
        let mut count = 0;
        while let Some(one) = all.next_element()? {
            count += 1;
            if count > THINGS_MAX {
                return Err(A::Error::custom("it has more things than it may"));
            }
            self.left.set(THING_MAX);
            if self.tx.blocking_send(Ok(one)).is_err() {
                return Err(A::Error::custom("nobody reads it any more"));
            }
        }
        Ok(())
    }
}

/// Reads on, off what may still be read of the archive.
struct Counted<'a, R> {
    from: R,
    left: &'a AtomicU64,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.from.read(buf)?;
        take_off(self.left, n, "it unpacks to more than an archive may")?;
        Ok(n)
    }
}

/// Takes the `n` read off what's `left` to be: past it, it fails, as `why`.
fn take_off(left: &AtomicU64, n: usize, why: &str) -> io::Result<()> {
    let took = left.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| left.checked_sub(n as u64));
    took.map(drop).map_err(|_| io::Error::other(why))
}

/// Runs `work`, which waits on a disk, where that holds up nothing else.
async fn on_disk<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.unwrap_or_else(|e| Err(unreadable(e)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program_archives::testing::{Entry, zip};

    async fn opened(name: &str, bytes: &[u8]) -> Result<Archive, String> {
        let path = std::env::temp_dir().join(format!("palantarr-archive-{}-{name}.zip", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let archive = Archive::open(&path).await;
        // Gone now, or, where a file that's open can't go, with the machine's others.
        let _ = std::fs::remove_file(&path);
        archive
    }

    async fn all<T>(mut rx: mpsc::Receiver<Result<T, String>>) -> Result<Vec<T>, String> {
        let mut all = vec![];
        while let Some(one) = rx.recv().await {
            all.push(one?);
        }
        Ok(all)
    }

    #[tokio::test]
    async fn its_entries_are_read_by_name_two_at_once() {
        let bytes = zip(&[Entry::File("documents/a.jsonl", b"1\n2\n"), Entry::File("files/x/y", b"bytes")]);
        let archive = opened("two", &bytes).await.unwrap();
        assert_eq!(archive.named("documents/", ".jsonl"), ["a"]);
        let mut lines = archive.lines("documents/a.jsonl");
        assert_eq!(lines.recv().await, Some(Ok(Line::Whole(b"1\n".to_vec()))));
        assert_eq!(all(archive.parts("files/x/y", 3)).await, Ok(vec![b"byt".to_vec()]), "no more than asked");
        assert_eq!(lines.recv().await, Some(Ok(Line::Whole(b"2\n".to_vec()))));
        assert_eq!(archive.json::<Vec<u8>>("tags.json", 9).await, Ok(vec![]), "one it hasn't is empty");
        assert!(all(archive.lines("documents/b.jsonl")).await.unwrap_err().contains("isn't in it"));
    }

    #[tokio::test]
    async fn one_past_a_limit_is_refused_whatever_it_says() {
        let long = [vec![b' '; 3 * LINE_MAX], b"\n1\n".to_vec()].concat();
        let archive = opened("long", &zip(&[Entry::File("documents/a.jsonl", &long)])).await.unwrap();
        let read = all(archive.lines("documents/a.jsonl")).await.unwrap();
        assert_eq!(read, [Line::TooLong, Line::Whole(b"1\n".to_vec())], "the rest is read");
        assert!(archive.json::<Vec<u8>>("documents/a.jsonl", 10).await.unwrap_err().contains("larger"));
        archive.left.store(5, Ordering::Relaxed);
        assert!(all(archive.parts("documents/a.jsonl", 100)).await.unwrap_err().contains("unpacks to more"));
    }

    /// An archive's end, saying it lists `entries` in `bytes`, from `at` on.
    fn end(entries: u16, bytes: u32, at: u32, comment: u16) -> Vec<u8> {
        let mut end = b"PK\x05\x06\0\0\0\0".to_vec();
        end.extend([entries, entries].iter().flat_map(|n| n.to_le_bytes()));
        end.extend([bytes, at].iter().flat_map(|n| n.to_le_bytes()));
        end.extend(comment.to_le_bytes());
        end
    }

    /// A larger archive's end: its record saying as [`end`] does, where to
    /// find it, and an end that says to look.
    fn large_end(entries: u64, bytes: u64, at: u64, record_at: u64) -> (Vec<u8>, Vec<u8>) {
        let mut record = b"PK\x06\x06".to_vec();
        record.extend(44u64.to_le_bytes());
        record.extend([45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        record.extend([entries, entries, bytes, at].iter().flat_map(|n| n.to_le_bytes()));
        let mut found = b"PK\x06\x07\0\0\0\0".to_vec();
        found.extend(record_at.to_le_bytes());
        found.extend(1u32.to_le_bytes());
        found.extend(end(0xFFFF, 0xFFFF_FFFF, 0xFFFF_FFFF, 0));
        (record, found)
    }

    /// Whichever end a reader of archives would go by, a list longer than it
    /// may be isn't read, whatever the last one says of it.
    #[tokio::test]
    async fn a_list_past_the_limit_is_refused_however_its_end_is_forged() {
        let names: Vec<String> = (0..=ENTRIES_MAX).map(|n| n.to_string()).collect();
        let many = zip(&names.iter().map(|n| Entry::File(n, b"")).collect::<Vec<_>>());
        assert!(opened("honest-end", &many).await.err().unwrap().contains("more files"));
        let at = u32::try_from(many.len()).unwrap();
        let (small, look) = large_end(1, 46, 0, u64::from(at));
        // Its own larger end is before the last 42 bytes, where a reader looks.
        let own = many.len() - 42;
        let elsewhere = [&many[..own], &small, &many[own..]].concat();
        let mut pointed = elsewhere.clone();
        let locator = pointed.len() - 42;
        pointed[locator + 8..locator + 16].copy_from_slice(&(own as u64).to_le_bytes());
        let beside = [&small[..], &many[..own], &look].concat();
        let forged: Vec<(&str, Vec<u8>)> = vec![
            ("a comment past its end", [&many[..], &end(0, 0, 0, 1)].concat()),
            ("a comment holding another", [&many[..], &end(0, 0, 0, 22), &end(1, 46, 0, 0)].concat()),
            ("none, said last", [&many[..], &end(0, 0, 0, 0)].concat()),
            ("one that isn't there", [&many[..], &end(1, 46, at - 100, 0)].concat()),
            ("one, of many", [&many[..], &end(1, 46, 0, 0)].concat()),
            ("as many as may be", [&many[..], &end(0xFFFE, 46, 0, 0)].concat()),
            ("a larger end after its own", [&many[..], &small, &look].concat()),
            ("a larger end pointed at", pointed),
            ("a larger end before it all", beside),
        ];
        for (how, bytes) in forged {
            match opened("forged", &bytes).await {
                Err(_) => {}
                Ok(archive) => assert!(archive.zip.len() <= 1, "{how}: {} listed", archive.zip.len()),
            }
        }
    }

    #[tokio::test]
    async fn what_isnt_an_archive_or_lists_too_much_is_refused_before_its_list_is_read() {
        for bytes in [b"".to_vec(), b"PK".to_vec(), vec![0; 100]] {
            assert!(opened("none", &bytes).await.err().unwrap().contains("isn't an archive"));
        }
        let mut many = zip(&[Entry::File("a", b"1")]);
        let end = many.len() - 22;
        many[end + 12..end + 16].copy_from_slice(&u32::to_le_bytes(LIST_MAX as u32 + 1));
        assert!(opened("many", &many).await.err().unwrap().contains("more files"));
    }
}
