//! Files plugins keep for a user, past what a document holds: bytes by
//! their SHA-256 under `files/` beside the database, one for all who keep
//! the same, each named by a document ([`UserFile::named_in`]).
//!
//! A file is written a part at a time where nothing reads it, checked
//! against its digest once it's whole, and only then put in its place and
//! recorded, in one transaction. The database's one writer is the only lock:
//! what puts bytes in place and what takes them away both hold it, so a
//! recorded file's bytes are there.
//!
//! One no document names any more is kept for a while ([`FileLimits`]):
//! what a document named before it was written over, and what's sent before
//! its document. In a backup the bytes are in the database itself, and put
//! beside it when it's restored.

use std::{
    fs::{self, OpenOptions},
    io::{self, Read as _, Seek as _, SeekFrom, Write as _},
    path::{Path, PathBuf},
    time::SystemTime,
};

use chrono::{DateTime, TimeDelta, Utc};
use palantarr_sdk::{
    USER_FILE_MAX_BYTES, USER_FILES_MAX_BYTES, UserFile, UserFileState,
    disk::{discard, discard_folder, sync_folder},
};
use sha2::{Digest as _, Sha256};
use sqlx::{SqliteConnection, SqlitePool};

use crate::{Result, Store, StoreError, plugin_data::Scope};

/// The folder of users' files, beside the database.
pub const FILES_DIR: &str = "files";
/// In it, those not whole yet.
const PARTS: &str = "parts";
/// Files begun for one user at a time, whichever plugins': past it, the one
/// written to longest ago is begun again.
const BEGUN_MAX: usize = 8;
/// How much of a file a row of a backup holds.
const ROW_BYTES: usize = 1 << 20;
/// The files a document of theirs names.
/// (What a device sent is kept as it came, JSON or not.)
const NAMED: &str = "SELECT plugin, owner, sha256 FROM (
         SELECT plugin, owner, CASE WHEN json_valid(value) THEN json_extract(value, '$.file.sha256') END AS sha256
           FROM plugin_data WHERE owner <> '' AND plugin IN (SELECT plugin FROM user_files))
     WHERE sha256 IS NOT NULL";

/// The most a user's settings take, with when each was written, in bytes:
/// they're read whole wherever they are.
pub const SETTINGS_MAX_BYTES: usize = 512 << 10;
/// The most of a user's that's read into memory together, wherever it's
/// listed: their places and tags, and what files and collections they have.
/// About what it takes there, as the schema's `user_bytes` counts it: some
/// 70,000 places, or 130,000 files.
pub const LISTED_MAX_BYTES: u64 = 64 << 20;
/// What's left free on the disk, unless it's set.
pub const RESERVE: u64 = 200 << 20;

/// What's kept of users' files, and for how long once nothing names one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileLimits {
    /// The largest file, in bytes.
    pub file: u64,
    /// All one user has here: files, those begun too, documents and tags.
    pub user: u64,
    /// Of it, what's read into memory together ([`LISTED_MAX_BYTES`]).
    pub listed: u64,
    /// Left free on the disk: past it no user's file is taken, and past half
    /// of it none of their documents, so that the server's own data still is.
    pub reserve: u64,
    /// How long one nothing names is kept.
    pub unnamed: TimeDelta,
    /// How long it is even when its room is wanted: longer than a document
    /// takes to be written after it.
    pub spared: TimeDelta,
}

impl Default for FileLimits {
    fn default() -> Self {
        FileLimits {
            file: USER_FILE_MAX_BYTES,
            user: USER_FILES_MAX_BYTES,
            listed: LISTED_MAX_BYTES,
            reserve: RESERVE,
            unnamed: TimeDelta::days(30),
            spared: TimeDelta::hours(1),
        }
    }
}

/// Why a file, or a part of one, isn't taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("not a SHA-256 in lowercase hex")]
    NotADigest,
    #[error("the file is larger than one may be")]
    TooLarge,
    #[error("what's kept for the user here is as much as may be: something of it has to go first")]
    NoRoom,
    #[error("there are as many places, tags and files kept for the user here as may be: some have to go first")]
    TooMany,
    #[error("the server's disk is nearly full: whoever runs it has to make room first")]
    DiskFull,
    #[error("the bytes aren't the file's: they don't match its digest and size")]
    Differs,
}

/// How much of a file is there once a part is taken, or why it isn't.
pub type Kept = std::result::Result<UserFileState, Refused>;

/// The SHA-256 of `bytes`, in lowercase hex.
pub fn digest_of(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Where users' files are.
#[derive(Debug)]
pub(crate) struct Files {
    dir: PathBuf,
    /// A store in memory's: gone with it.
    temporary: bool,
    /// Held while a part is added to one.
    adding: tokio::sync::Mutex<()>,
}

impl Files {
    pub(crate) fn beside(dir: &Path) -> Files {
        Files { dir: dir.join(FILES_DIR), temporary: false, adding: Default::default() }
    }

    /// For a store in memory; nothing is made until a file is kept.
    pub(crate) fn temporary() -> Files {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let name = format!("palantarr-files-{}-{now}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        Files { dir: std::env::temp_dir().join(name), temporary: true, adding: Default::default() }
    }

    /// Where the bytes of `sha256`, a digest, are.
    fn at(&self, sha256: &str) -> PathBuf {
        self.dir.join(&sha256[..2]).join(sha256)
    }

    /// Where those of a file not whole yet are, `s`'s own.
    fn part_at(&self, s: Scope<'_>, sha256: &str) -> PathBuf {
        let plugin = &digest_of(s.plugin.as_bytes())[..16];
        self.dir.join(PARTS).join(format!("{}-{plugin}-{sha256}", whose(s.owner)))
    }

    /// Whether all `size` bytes of `sha256` are there.
    fn whole(&self, sha256: &str, size: u64) -> bool {
        fs::metadata(self.at(sha256)).is_ok_and(|m| m.is_file() && m.len() == size)
    }

    /// The digests there are bytes for.
    fn there(&self) -> Vec<String> {
        let names = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten().collect::<Vec<_>>();
        let folders = names(&self.dir).into_iter().filter(|e| e.file_name() != PARTS);
        folders.flat_map(|f| names(&f.path())).filter_map(|e| e.file_name().into_string().ok()).collect()
    }

    /// Those begun and not whole, oldest written first, with when.
    fn begun(&self) -> Vec<(PathBuf, SystemTime)> {
        let entries = fs::read_dir(self.dir.join(PARTS)).into_iter().flatten().flatten();
        let mut begun: Vec<_> = entries
            // told: one whose age can't be read goes as the oldest.
            .map(|e| (e.path(), e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)))
            .collect();
        begun.sort_by_key(|(_, at)| *at);
        begun
    }

    /// What `owner`'s begun and not whole take, but for the one at `except`.
    fn begun_by(&self, owner: &str, except: Option<&Path>) -> u64 {
        let mine = whose(owner);
        let others =
            self.begun().into_iter().map(|(p, _)| p).filter(|p| is_of(p, &mine) && Some(p.as_path()) != except);
        // told: one gone meanwhile takes nothing.
        others.map(|p| fs::metadata(p).map_or(0, |m| m.len())).sum()
    }

    /// Whether the disk has `bytes` and `reserve` more.
    fn disk_leaves(&self, bytes: u64, reserve: u64) -> bool {
        if reserve == 0 {
            return true;
        }
        let on = self.dir.ancestors().find(|d| d.is_dir()).unwrap_or(&self.dir);
        match fs4::available_space(on) {
            Ok(free) => free >= bytes.saturating_add(reserve),
            Err(e) => {
                tracing::warn!(error = %e, "how much of the disk is free can't be read: written to it all the same");
                true
            }
        }
    }

    /// Puts the whole file `part` in the place of `sha256`'s bytes.
    fn put(&self, part: &Path, sha256: &str, size: u64) -> io::Result<()> {
        let to = self.at(sha256);
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir)?;
            sync_folder(&self.dir);
        }
        match fs::rename(part, &to) {
            Ok(()) => {
                to.parent().into_iter().for_each(sync_folder);
                Ok(())
            }
            // There already, and being read: Windows won't have it replaced.
            Err(_) if self.whole(sha256, size) => fs::remove_file(part),
            Err(e) => Err(e),
        }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        if self.temporary {
            discard_folder(&self.dir);
        }
    }
}

/// `owner` as the names of the files begun for them begin.
fn whose(owner: &str) -> String {
    digest_of(owner.as_bytes())[..16].to_owned()
}

fn failed(path: &Path) -> impl FnOnce(io::Error) -> StoreError {
    let path = path.display().to_string();
    move |e| StoreError::File(format!("{path}: {e}"))
}

/// Runs `work`, which waits on a disk, where that holds up nothing else.
async fn on_disk<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(|e| StoreError::File(e.to_string()))
}

/// The digest of the file at `path`, each piece of it given to `each` too.
fn read_whole(path: &Path, mut each: impl FnMut(&[u8])) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let (mut hash, mut piece) = (Sha256::new(), Vec::with_capacity(ROW_BYTES));
    loop {
        piece.clear();
        if (&mut file).take(ROW_BYTES as u64).read_to_end(&mut piece)? == 0 {
            return Ok(hex::encode(hash.finalize()));
        }
        hash.update(&piece);
        each(&piece);
    }
}

/// Adds `bytes` at `at` to the file not whole yet at `path`, unless it's
/// got to elsewhere; how much of it there is then.
fn add_part(path: &Path, at: u64, bytes: &[u8]) -> io::Result<u64> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut file = OpenOptions::new().write(true).create(true).truncate(false).open(path)?;
    let got = file.metadata()?.len();
    if got != at {
        return Ok(got);
    }
    file.seek(SeekFrom::Start(at))?;
    if let Err(e) = file.write_all(bytes) {
        // A full disk: as it was, to go on from.
        let _ = file.set_len(at);
        return Err(e);
    }
    file.sync_all()?;
    Ok(at + bytes.len() as u64)
}

impl Store {
    /// The same store, keeping users' files to `limits`.
    pub fn limiting_files(self, limits: FileLimits) -> Self {
        Store { file_limits: limits, ..self }
    }

    /// How much of `file` is kept for `s`; one that's held is kept a while
    /// longer, for a document to name it.
    pub async fn user_file_state(&self, s: Scope<'_>, file: &UserFile) -> Result<UserFileState> {
        if !file.is_sound() {
            return Ok(UserFileState::default());
        }
        let held: Option<(i64,)> = sqlx::query_as(
            "UPDATE user_files SET seen_at = ? WHERE plugin = ? AND owner = ? AND sha256 = ? RETURNING size",
        )
        .bind(Utc::now())
        .bind(s.plugin)
        .bind(s.owner)
        .bind(&file.sha256)
        .fetch_optional(&self.write)
        .await?;
        if let Some((size,)) = held
            && self.files.whole(&file.sha256, size.unsigned_abs())
        {
            return Ok(UserFileState { held: true, got: size.unsigned_abs() });
        }
        let got = fs::metadata(self.files.part_at(s, &file.sha256)).map_or(0, |m| m.len());
        Ok(UserFileState { held: false, got })
    }

    /// Adds `part` of `file` at `at` for `s`: how much is there then, held
    /// once that's all of it. A part of what's there already, or past it,
    /// changes nothing.
    pub async fn add_to_user_file(&self, s: Scope<'_>, file: &UserFile, at: u64, part: Vec<u8>) -> Result<Kept> {
        if !file.is_sound() {
            return Ok(Err(Refused::NotADigest));
        }
        if file.size > self.file_limits.file {
            return Ok(Err(Refused::TooLarge));
        }
        let to = at.saturating_add(part.len() as u64);
        let state = self.user_file_state(s, file).await?;
        if to > file.size || (state.held && state.got != file.size) {
            return Ok(Err(Refused::Differs));
        }
        if state.held {
            return Ok(Ok(state));
        }
        if !self.disk_leaves(file.size.saturating_sub(state.got)) {
            return Ok(Err(Refused::DiskFull));
        }
        let path = self.files.part_at(s, &file.sha256);
        // One at a time: what's begun is counted, then added to.
        let adding = self.files.adding.lock().await;
        if !self.has_room(s.owner, &path, file.size).await? {
            removed(&path);
            return Ok(Err(Refused::NoRoom));
        }
        let (files, mine, whole) = (self.files.clone(), whose(s.owner), file.clone());
        let written = on_disk(move || {
            let others = files.begun().into_iter().map(|(p, _)| p).filter(|p| *p != path && is_of(p, &mine));
            let others: Vec<PathBuf> = others.collect();
            for old in others.iter().take((others.len() + 1).saturating_sub(BEGUN_MAX)) {
                discard(old);
            }
            let got = add_part(&path, at, &part)?;
            if got < whole.size {
                return Ok((got, true));
            }
            let is_it = got == whole.size && read_whole(&path, |_| {})? == whole.sha256;
            if !is_it {
                fs::remove_file(&path)?;
            }
            Ok((got, is_it))
        })
        .await?;
        drop(adding);
        match written.map_err(failed(&self.files.dir))? {
            (_, false) => Ok(Err(Refused::Differs)),
            (got, true) if got < file.size => Ok(Ok(UserFileState { held: false, got })),
            (_, true) => self.keep_whole(s, file).await,
        }
    }

    /// Up to `len` bytes of `sha256` from `from` on, as kept for `s`; none,
    /// it isn't.
    pub async fn user_file_part(&self, s: Scope<'_>, sha256: &str, from: u64, len: u64) -> Result<Option<Vec<u8>>> {
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT size FROM user_files WHERE plugin = ? AND owner = ? AND sha256 = ?")
                .bind(s.plugin)
                .bind(s.owner)
                .bind(sha256)
                .fetch_optional(&self.read)
                .await?;
        if row.is_none() {
            return Ok(None);
        }
        let path = self.files.at(sha256);
        let (named, read) = (path.clone(), move || {
            let mut file = fs::File::open(&path)?;
            file.seek(SeekFrom::Start(from))?;
            let mut part = vec![];
            file.take(len).read_to_end(&mut part)?;
            io::Result::Ok(part)
        });
        match on_disk(read).await? {
            Ok(part) => Ok(Some(part)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                tracing::error!(file = %named.display(), "a user's file is recorded, and its bytes are gone");
                Ok(None)
            }
            Err(e) => Err(failed(&named)(e)),
        }
    }

    /// The files `s`'s documents in `collection` name that aren't kept for
    /// them.
    pub async fn files_not_held(&self, s: Scope<'_>, collection: &str) -> Result<Vec<UserFile>> {
        let sql = "SELECT value FROM plugin_data WHERE plugin = ?1 AND owner = ?2 AND collection = ?3
             AND CASE WHEN json_valid(value) THEN json_extract(value, '$.file.sha256') END
                 NOT IN (SELECT sha256 FROM user_files WHERE plugin = ?1 AND owner = ?2)";
        let rows: Vec<(String,)> =
            sqlx::query_as(sql).bind(s.plugin).bind(s.owner).bind(collection).fetch_all(&self.read).await?;
        Ok(rows.iter().filter_map(|(text,)| UserFile::named_in(text)).collect())
    }

    /// Drops, as if it were `now`, the files no document has named for long
    /// ([`FileLimits::unnamed`]), those begun and left for a day, and bytes
    /// recorded for no one.
    pub async fn tidy_user_files(&self, now: DateTime<Utc>) -> Result<()> {
        const LEFT: TimeDelta = TimeDelta::days(1);
        let mut conn = self.write.acquire().await?;
        drop_unnamed(&mut conn, None, now - self.file_limits.unnamed).await?;
        let kept: Vec<(String,)> =
            sqlx::query_as("SELECT DISTINCT sha256 FROM user_files").fetch_all(&mut *conn).await?;
        let kept: std::collections::HashSet<String> = kept.into_iter().map(|(d,)| d).collect();
        let files = self.files.clone();
        // While the writer is held: nothing is put in place meanwhile.
        on_disk(move || {
            for sha256 in files.there().into_iter().filter(|d| !kept.contains(d)) {
                removed(&files.dir.join(sha256.get(..2).unwrap_or_default()).join(&sha256));
            }
            for (path, at) in files.begun() {
                if DateTime::<Utc>::from(at) < now - LEFT {
                    removed(&path);
                }
            }
        })
        .await
    }

    /// Records `file`, whole, for `s`, and puts its bytes in place.
    async fn keep_whole(&self, s: Scope<'_>, file: &UserFile) -> Result<Kept> {
        let part = self.files.part_at(s, &file.sha256);
        let mut tx = self.write.begin().await?;
        // A write first: a read first would let another writer in between.
        sqlx::query(
            "INSERT INTO user_files (plugin, owner, sha256, size, seen_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT DO UPDATE SET size = excluded.size, seen_at = excluded.seen_at",
        )
        .bind(s.plugin)
        .bind(s.owner)
        .bind(&file.sha256)
        .bind(size_of(file.size))
        .bind(Utc::now())
        .execute(&mut *tx)
        .await?;
        if held_by(&mut tx, s.owner).await?.saturating_add(self.files.begun_by(s.owner, Some(&part)))
            > self.file_limits.user
        {
            tx.rollback().await?;
            removed(&part);
            return Ok(Err(Refused::NoRoom));
        }
        if !self.listed_within(&mut tx, s.owner).await? {
            tx.rollback().await?;
            removed(&part);
            return Ok(Err(Refused::TooMany));
        }
        let (files, of) = (self.files.clone(), file.clone());
        let put = on_disk(move || files.put(&part, &of.sha256, of.size)).await?;
        put.map_err(failed(&self.files.dir))?;
        tx.commit().await?;
        Ok(Ok(UserFileState { held: true, got: file.size }))
    }

    /// Whether the disk has room for `bytes` more of a user's, and what's
    /// kept free of it.
    pub fn disk_leaves(&self, bytes: u64) -> bool {
        self.files.disk_leaves(bytes, self.file_limits.reserve)
    }

    /// Refuses, for its transaction to be given up, what's just been written
    /// on `conn` for `owner` if they've more now than they may: once what
    /// nothing names is dropped, if it takes that.
    pub(crate) async fn kept_within(&self, conn: &mut SqliteConnection, owner: &str) -> Result<()> {
        if owner.is_empty() {
            return Ok(());
        }
        if !self.files.disk_leaves(0, self.file_limits.reserve / 2) {
            return Err(StoreError::NoRoom(Refused::DiskFull));
        }
        if !self.listed_within(conn, owner).await? {
            return Err(StoreError::NoRoom(Refused::TooMany));
        }
        let most = self.file_limits.user;
        let held = held_by(conn, owner).await?;
        // Far from it, what's begun isn't looked up.
        if held.saturating_add(self.file_limits.file.saturating_mul(BEGUN_MAX as u64)) <= most {
            return Ok(());
        }
        let begun = self.files.begun_by(owner, None);
        if held.saturating_add(begun) <= most {
            return Ok(());
        }
        drop_unnamed(conn, Some(owner), Utc::now() - self.file_limits.spared).await?;
        match held_by(conn, owner).await?.saturating_add(begun) <= most {
            true => Ok(()),
            false => Err(StoreError::NoRoom(Refused::NoRoom)),
        }
    }

    /// Whether the file of `size` begun at `part` may be kept for `owner`
    /// whole: once what nothing names is dropped, if it takes that.
    async fn has_room(&self, owner: &str, part: &Path, size: u64) -> Result<bool> {
        let mut conn = self.write.acquire().await?;
        let more = size.saturating_add(self.files.begun_by(owner, Some(part)));
        let fits = |held: u64| held.saturating_add(more) <= self.file_limits.user;
        if fits(held_by(&mut conn, owner).await?) {
            return Ok(true);
        }
        drop_unnamed(&mut conn, Some(owner), Utc::now() - self.file_limits.spared).await?;
        Ok(fits(held_by(&mut conn, owner).await?))
    }

    /// Whether what's read of `owner`'s together is no more than it may be:
    /// once what nothing names is dropped, if it takes that.
    async fn listed_within(&self, conn: &mut SqliteConnection, owner: &str) -> Result<bool> {
        if listed_of(conn, owner).await? <= self.file_limits.listed {
            return Ok(true);
        }
        drop_unnamed(conn, Some(owner), Utc::now() - self.file_limits.spared).await?;
        Ok(listed_of(conn, owner).await? <= self.file_limits.listed)
    }

    /// Puts the files a restored backup holds in its database beside it.
    /// Cut short, the rest are the next time.
    pub(crate) async fn unpack_user_files(&self) -> Result<()> {
        let packed: Vec<(String,)> =
            sqlx::query_as("SELECT DISTINCT sha256 FROM user_file_bytes").fetch_all(&self.write).await?;
        if packed.is_empty() {
            return Ok(());
        }
        tracing::info!(files = packed.len(), "restoring users' files");
        for (sha256,) in packed {
            let part = self.files.dir.join(PARTS).join(format!("restored-{sha256}"));
            removed(&part);
            let mut got = 0;
            for n in 0i64.. {
                let row: Option<(Vec<u8>,)> =
                    sqlx::query_as("SELECT bytes FROM user_file_bytes WHERE sha256 = ? AND part = ?")
                        .bind(&sha256)
                        .bind(n)
                        .fetch_optional(&self.write)
                        .await?;
                let Some((bytes,)) = row else { break };
                got = add_part(&part, got, &bytes).map_err(failed(&part))?;
            }
            if read_whole(&part, |_| {}).map_err(failed(&part))? == sha256 {
                self.files.put(&part, &sha256, got).map_err(failed(&part))?;
            } else {
                tracing::error!(%sha256, "a user's file in the backup isn't what its digest says: left out");
                removed(&part);
            }
            sqlx::query("DELETE FROM user_file_bytes WHERE sha256 = ?").bind(&sha256).execute(&self.write).await?;
        }
        // The room they took in the database.
        sqlx::query("VACUUM").execute(&self.write).await?;
        Ok(())
    }
}

/// Whether the file begun at `path` is of `mine` ([`whose`]).
fn is_of(path: &Path, mine: &str) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(mine))
}

/// Removes a file that may not be there; one that can't be is said.
fn removed(path: &Path) {
    if let Err(e) = fs::remove_file(path)
        && e.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(file = %path.display(), error = %e, "a user's file no longer kept isn't removed");
    }
}

fn size_of(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

/// How many bytes are kept for `owner`, every plugin's: files, documents
/// and tags.
async fn held_by(conn: &mut SqliteConnection, owner: &str) -> Result<u64> {
    let sql = "SELECT (SELECT COALESCE(SUM(size), 0) FROM user_files WHERE owner = ?1)
                      + COALESCE((SELECT bytes FROM user_bytes WHERE owner = ?1), 0)";
    let sum: i64 = sqlx::query_scalar(sql).bind(owner).fetch_one(conn).await?;
    Ok(sum.unsigned_abs())
}

/// About what's read of `owner`'s together takes.
async fn listed_of(conn: &mut SqliteConnection, owner: &str) -> Result<u64> {
    let sql = "SELECT COALESCE((SELECT listed FROM user_bytes WHERE owner = ?), 0)";
    let sum: i64 = sqlx::query_scalar(sql).bind(owner).fetch_one(conn).await?;
    Ok(sum.unsigned_abs())
}

/// Forgets the files, `owner`'s or everyone's, that no document names and
/// none has since `before`; their bytes go when next tidied.
async fn drop_unnamed(conn: &mut SqliteConnection, owner: Option<&str>, before: DateTime<Utc>) -> Result<()> {
    let sql = format!(
        "DELETE FROM user_files WHERE seen_at < ?1 AND owner = COALESCE(?2, owner)
           AND (plugin, owner, sha256) NOT IN ({NAMED})"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql)).bind(before).bind(owner).execute(conn).await?;
    Ok(())
}

/// Puts in the backup at `to` the bytes, from `dir`'s files, of those its
/// documents name; how many couldn't be read, which it's then without.
pub(crate) async fn pack(files: &Files, backup: &SqlitePool) -> Result<usize> {
    let mut conn = backup.acquire().await?;
    // However lately they were sent.
    drop_unnamed(&mut conn, None, Utc::now() + TimeDelta::days(1)).await?;
    let named: Vec<(String,)> = sqlx::query_as("SELECT DISTINCT sha256 FROM user_files").fetch_all(&mut *conn).await?;
    let mut missing = 0;
    for (sha256,) in named {
        let path = files.at(&sha256);
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        let mut parts = 0i64;
        let (pieces, mut taken) = tokio::sync::mpsc::channel::<Vec<u8>>(2);
        let reading = tokio::task::spawn_blocking(move || {
            read_whole(&path, |piece| {
                // Not taken: the backup failed, and says why itself.
                let _ = pieces.blocking_send(piece.to_vec());
            })
        });
        while let Some(piece) = taken.recv().await {
            sqlx::query("INSERT INTO user_file_bytes (sha256, part, bytes) VALUES (?, ?, ?)")
                .bind(&sha256)
                .bind(parts)
                .bind(piece)
                .execute(&mut *tx)
                .await?;
            parts += 1;
        }
        let read = reading.await.map_err(|e| StoreError::File(e.to_string()))?;
        if read.as_ref().is_ok_and(|d| *d == sha256) {
            if parts == 0 {
                // An empty file is one too.
                sqlx::query("INSERT INTO user_file_bytes (sha256, part, bytes) VALUES (?, 0, x'')")
                    .bind(&sha256)
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            continue;
        }
        tracing::error!(%sha256, error = ?read.err(), "a user's file can't be backed up: its bytes are gone or changed");
        tx.rollback().await?;
        sqlx::query("DELETE FROM user_files WHERE sha256 = ?").bind(&sha256).execute(&mut *conn).await?;
        missing += 1;
    }
    Ok(missing)
}
