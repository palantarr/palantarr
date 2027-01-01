//! palantarr's persistence: SQLite through `sqlx`.
//!
//! The schema is embedded in the binary (`sqlx::migrate!`), so the first run
//! makes the schema wherever the file lands: the server's volume, or memory
//! in tests. Queries are checked at runtime, not compile time, so building
//! needs no database.
//!
//! Everything is keyed by `owner`, the signed-in user's id. Nothing here
//! knows a media type.

pub mod broker_grants;
pub mod data_versions;
pub mod history;
pub mod hosted_plugins;
pub mod jobs;
pub mod known_plugins;
pub mod own_data;
pub mod page;
pub mod plugin_accounts;
pub mod plugin_data;
pub mod plugin_settings;
pub mod plugin_trust;
pub mod pod_plugins;
mod store_bounds;
pub mod sync;
pub mod take_over;
pub mod user_files;
pub mod user_storage;
pub mod user_tags;
pub mod users;

use std::{
    path::Path,
    str::FromStr,
    sync::{Arc, Mutex},
    time::Duration,
};

use chrono::Utc;
use palantarr_sdk::disk::discard;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::{
    ConnectOptions, SqliteConnection, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

pub use user_files::FILES_DIR;

/// The file under the data directory.
pub const DB_FILE: &str = "palantarr.db";

/// A backup staged to replace the database the next time it opens (see
/// [`Store::stage_restore`]).
pub const RESTORE_FILE: &str = "palantarr.db.restore";

/// Connections for readers: as many as are reading at once, none waiting
/// on a write.
const READERS: u32 = 8;

/// How finely a `last_seen` is kept: seen again sooner, nothing is written.
pub const LAST_SEEN_RESOLUTION: chrono::TimeDelta = chrono::TimeDelta::minutes(5);

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database: {0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    /// Made by a build with another schema. Nothing is done to it.
    #[error(
        "the data here was made by another version of palantarr, and this one can't open it ({source}). It's left as it \
         was."
    )]
    OtherVersion { dir: String, source: sqlx::migrate::MigrateError },
    #[error("stored settings are not JSON: {0}")]
    Corrupt(#[from] serde_json::Error),
    #[error("instance setting {key:?} isn't what it should be: {source}")]
    Misshapen { key: String, source: serde_json::Error },
    #[error("{0}")]
    File(String),
    /// A user has as much here as they may, or the disk does.
    #[error("{0}")]
    NoRoom(user_files::Refused),
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// A user's settings: a JSON object, whatever the UI keeps in it.
pub type Settings = Map<String, Value>;

/// A connected, migrated store. Cheap to clone.
#[derive(Clone)]
pub struct Store {
    /// Readers: in WAL, never kept waiting by the writer.
    read: SqlitePool,
    /// The one writer: writes queue here, in turn, rather than each
    /// holding a connection while SQLite's busy handler retries the lock.
    write: SqlitePool,
    /// The database file, or `None` in memory.
    path: Option<std::path::PathBuf>,
    /// Users' files, beside it (see [`user_files`]).
    files: Arc<user_files::Files>,
    file_limits: user_files::FileLimits,
    grown: store_bounds::Grown,
    /// In memory, a connection held outside the pool for as long as the
    /// store lasts: the database goes with its last connection, and the
    /// pool's may close (a query cancelled mid-flight).
    _memory: Option<Arc<Mutex<SqliteConnection>>>,
}

impl Store {
    /// Opens (making it if need be) the database in `dir`, and migrates it.
    /// WAL, so readers don't wait on the one writer, and `synchronous =
    /// NORMAL`, WAL's own: a commit is not a sync (a power cut may lose the
    /// last few, never the database). Temporary tables in memory, since the
    /// image's root filesystem is read-only.
    pub async fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir).map_err(|e| StoreError::Sqlx(sqlx::Error::Io(e)))?;
        let path = dir.join(DB_FILE);
        apply_staged_restore(dir)?;
        let opts = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_secs(5))
            .foreign_keys(true)
            .row_buffer_size(page::READ_AHEAD)
            .pragma("temp_store", "memory");
        let write = SqlitePoolOptions::new().max_connections(1).connect_with(opts.clone()).await?;
        let mut store = Self::migrated(write, Some(path)).await?;
        // A write sent here by mistake fails, rather than racing the writer.
        let readers = SqlitePoolOptions::new().max_connections(READERS);
        store.read = readers.connect_with(opts.pragma("query_only", "ON")).await?;
        store.unpack_user_files().await?;
        Ok(store)
    }

    /// An online copy of the database at `to`, a file that mustn't exist yet:
    /// consistent while the server keeps writing, unlike copying the files.
    /// The files its documents name are in it; answers how many couldn't be
    /// read, which it's without.
    pub async fn backup_to(&self, to: &Path) -> Result<usize> {
        match self.path.as_deref().and_then(Path::parent) {
            // Not by a reader: query-only, it's refused `VACUUM INTO`.
            Some(dir) => Self::backup_dir(dir, to).await,
            None => {
                vacuum_into(&self.read, to).await?;
                with_user_files(&self.files, to).await
            }
        }
    }

    /// The database in `dir`, and one connection to it, read-only: for
    /// another process to read while a server runs on it.
    async fn read_only(dir: &Path) -> Result<sqlx::SqlitePool> {
        let path = dir.join(DB_FILE);
        if !path.exists() {
            return Err(StoreError::File(format!("no database at {}", path.display())));
        }
        let opts = SqliteConnectOptions::new().filename(&path).read_only(true).busy_timeout(Duration::from_secs(5));
        Ok(SqlitePoolOptions::new().max_connections(1).connect_with(opts).await?)
    }

    /// [`Store::backup_to`] from another process: the database in `dir`,
    /// opened read-only, so the backup leaves the data as the running server
    /// has it.
    pub async fn backup_dir(dir: &Path, to: &Path) -> Result<usize> {
        let pool = Self::read_only(dir).await?;
        let done = vacuum_into(&pool, to).await;
        pool.close().await;
        done?;
        with_user_files(&user_files::Files::beside(dir), to).await
    }

    /// Stages `backup` to replace the database in `dir` the next time it
    /// opens: replacing it under a running server isn't safe, so a restore
    /// takes effect on restart. Refuses a file that isn't a SQLite database.
    pub fn stage_restore(dir: &Path, backup: &Path) -> Result<()> {
        let mut file =
            std::fs::File::open(backup).map_err(|e| StoreError::File(format!("{}: {e}", backup.display())))?;
        Self::stage_restore_from(dir, &mut file).map_err(|e| StoreError::File(format!("{}: {e}", backup.display())))
    }

    /// [`Store::stage_restore`] from a stream (`restore -`), written straight
    /// into the staged file: it needs the backup's size free once, not twice.
    pub fn stage_restore_from(dir: &Path, backup: &mut impl std::io::Read) -> Result<()> {
        let io = |e: std::io::Error| StoreError::File(e.to_string());
        let mut header = [0u8; 16];
        let mut read = 0;
        while read < header.len() {
            match backup.read(&mut header[read..]).map_err(io)? {
                0 => break,
                n => read += n,
            }
        }
        if &header[..read] != b"SQLite format 3\0" {
            return Err(StoreError::File("not a SQLite database".into()));
        }
        let staging = dir.join(format!("{RESTORE_FILE}.part"));
        let written = std::fs::File::create(&staging).and_then(|mut part| {
            use std::io::Write;
            part.write_all(&header)?;
            std::io::copy(backup, &mut part)?;
            part.sync_all()
        });
        if let Err(e) = written.and_then(|()| std::fs::rename(&staging, dir.join(RESTORE_FILE))) {
            discard(&staging);
            return Err(io(e));
        }
        Ok(())
    }

    /// Migrates a copy of the database in `dir` and throws it away: whether
    /// this build can open that data, asked before switching to it. The data
    /// itself is only read.
    pub async fn check(dir: &Path) -> Result<()> {
        Self::checked_copy(dir).await?.discard().await;
        Ok(())
    }

    /// [`Self::check`], keeping the migrated copy to look into until it's
    /// [`CheckedCopy::discard`]ed.
    pub async fn checked_copy(dir: &Path) -> Result<CheckedCopy> {
        let live = Self::read_only(dir).await?;
        // Beside the data: on a read-only root it's the one place to write.
        let scratch =
            dir.join(format!(".check-{}-{}", std::process::id(), Utc::now().timestamp_nanos_opt().unwrap_or(0)));
        std::fs::create_dir_all(&scratch).map_err(|e| StoreError::File(format!("{}: {e}", scratch.display())))?;
        let copy = scratch.join(DB_FILE);
        let result = async {
            vacuum_into(&live, &copy).await?;
            live.close().await;
            let checked = Store::open(&scratch).await?;
            checked.ping().await?;
            Ok(checked)
        }
        .await;
        match result {
            Ok(store) => Ok(CheckedCopy { store, scratch }),
            Err(e) => {
                remove_copy(&scratch);
                Err(e)
            }
        }
    }

    /// A store that lasts as long as it's kept: tests, and a server run
    /// without a data directory. A database of its own (`:memory:` names a
    /// new one each time), shared by its connections.
    pub async fn in_memory() -> Result<Self> {
        let opts =
            SqliteConnectOptions::from_str("sqlite::memory:")?.row_buffer_size(page::READ_AHEAD).foreign_keys(true);
        let memory = opts.connect().await?;
        let pool = SqlitePoolOptions::new().max_connections(1).connect_with(opts).await?;
        let mut store = Self::migrated(pool, None).await?;
        store._memory = Some(Arc::new(Mutex::new(memory)));
        Ok(store)
    }

    /// The store on `pool`, migrated: its one pool, for reads too, until
    /// it's given readers of their own.
    async fn migrated(pool: SqlitePool, path: Option<std::path::PathBuf>) -> Result<Self> {
        use sqlx::migrate::MigrateError::{VersionMismatch, VersionMissing};
        let migrated = sqlx::migrate!("./migrations").run(&pool).await;
        if migrated.is_err() {
            // Let go of at once, for who moves it aside.
            pool.close().await;
        }
        migrated.map_err(|source| match (&source, path.as_deref()) {
            (VersionMismatch(_) | VersionMissing(_), Some(path)) => {
                StoreError::OtherVersion { dir: path.parent().unwrap_or(path).display().to_string(), source }
            }
            _ => StoreError::Migrate(source),
        })?;
        let files = match path.as_deref().and_then(Path::parent) {
            Some(dir) => user_files::Files::beside(dir),
            None => user_files::Files::temporary(),
        };
        let file_limits = user_files::FileLimits::default();
        let store = Self {
            read: pool.clone(),
            write: pool,
            path,
            files: Arc::new(files),
            file_limits,
            grown: Arc::default(),
            _memory: None,
        };
        store.begin_run().await?;
        Ok(store)
    }

    /// The database file, or `None` when nothing outlives the process.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The SQLite database file size in bytes, if backed by disk.
    pub fn db_size_bytes(&self) -> Option<u64> {
        // told: a gauge with no reading, where a database it can't reach fails by itself.
        self.path.as_deref().and_then(|p| std::fs::metadata(p).ok().map(|m| m.len()))
    }

    /// Answers at all (for the Doctor).
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "ping"))]
    pub async fn ping(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.read).await?;
        Ok(())
    }

    /// Closes the pools: every later call fails. For shutdown, and for
    /// tests of a store that stops answering.
    pub async fn close(&self) {
        self.read.close().await;
        self.write.close().await;
    }

    // ── Settings ─────────────────────────────────────────────────────

    /// A user's settings: empty if they've saved none.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "settings.get"))]
    pub async fn settings(&self, owner: &str) -> Result<Settings> {
        let row: Option<(String,)> = sqlx::query_as("SELECT settings FROM user_settings WHERE owner = ?")
            .bind(owner)
            .fetch_optional(&self.read)
            .await?;
        Ok(match row {
            Some((json,)) => serde_json::from_str(&json)?,
            None => Settings::new(),
        })
    }

    /// Replaces a user's settings.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "settings.put"))]
    pub async fn put_settings(&self, owner: &str, settings: &Settings) -> Result<()> {
        self.update_settings(owner, |current| current.clone_from(settings)).await?;
        Ok(())
    }

    /// Changes only the keys in `patch`: each replaces that key's value
    /// whole, and a `null` removes it. Answers the settings as saved.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "settings.patch"))]
    pub async fn patch_settings(&self, owner: &str, patch: &Settings) -> Result<Settings> {
        let (settings, ()) = self
            .update_settings(owner, |settings| {
                for (k, v) in patch {
                    if v.is_null() {
                        settings.remove(k);
                    } else {
                        settings.insert(k.clone(), v.clone());
                    }
                }
            })
            .await?;
        Ok(settings)
    }

    /// Changes a user's settings (see [`Store::update_stamped`]), each
    /// top-level key that changed (or went) stamped now.
    async fn update_settings<T>(&self, owner: &str, change: impl FnOnce(&mut Settings) -> T) -> Result<(Settings, T)> {
        let (settings, _, out) = self
            .update_stamped(owner, |settings, stamps| {
                let before = settings.clone();
                let out = change(settings);
                sync::stamp_changes(&before, settings, stamps, Utc::now());
                out
            })
            .await?;
        Ok((settings, out))
    }

    /// Reads, changes and writes a user's settings and when each top-level
    /// key was last written, as one transaction that holds the write lock
    /// from its first statement: two updates at once queue, and neither
    /// writes over the other's change.
    async fn update_stamped<T>(
        &self,
        owner: &str,
        change: impl FnOnce(&mut Settings, &mut sync::Stamps) -> T,
    ) -> Result<(Settings, sync::Stamps, T)> {
        let mut tx = self.write.begin().await?;
        // A write first: a read first would let another writer in between.
        sqlx::query(
            "INSERT INTO user_settings (owner, settings, written_at, updated_at) VALUES (?, '{}', '{}', ?)
             ON CONFLICT (owner) DO UPDATE SET updated_at = excluded.updated_at",
        )
        .bind(owner)
        .bind(Utc::now())
        .execute(&mut *tx)
        .await?;
        let (json, was): (String, String) =
            sqlx::query_as("SELECT settings, written_at FROM user_settings WHERE owner = ?")
                .bind(owner)
                .fetch_one(&mut *tx)
                .await?;
        let mut settings: Settings = serde_json::from_str(&json)?;
        let mut stamps: sync::Stamps = serde_json::from_str(&was)?;
        let out = change(&mut settings, &mut stamps);
        let (text, stamped) = (serde_json::to_string(&settings)?, serde_json::to_string(&stamps)?);
        let long = text.len() + stamped.len();
        if long > user_files::SETTINGS_MAX_BYTES && long > json.len() + was.len() {
            return Err(StoreError::NoRoom(user_files::Refused::NoRoom));
        }
        sqlx::query("UPDATE user_settings SET settings = ?, written_at = ? WHERE owner = ?")
            .bind(text)
            .bind(stamped)
            .bind(owner)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok((settings, stamps, out))
    }

    /// Everyone with settings saved.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "settings.owners"))]
    pub async fn owners(&self) -> Result<Vec<String>> {
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT owner FROM user_settings ORDER BY owner").fetch_all(&self.read).await?;
        Ok(rows.into_iter().map(|(o,)| o).collect())
    }

    // ── Instance settings ────────────────────────────────────────────

    /// One instance-wide setting by key, as a `T`, or `None` if unset. Data
    /// that isn't a `T` is an error ([`StoreError::Misshapen`]), never a
    /// default: a default saved back would write over what was kept.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "instance_setting.get"))]
    pub async fn instance_setting_as<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let row: Option<(String,)> = sqlx::query_as("SELECT value FROM instance_settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&self.read)
            .await?;
        let Some((json,)) = row else { return Ok(None) };
        let value: Value = serde_json::from_str(&json)?;
        serde_json::from_value(value).map(Some).map_err(|source| StoreError::Misshapen { key: key.to_owned(), source })
    }

    /// Writes one instance-wide JSON setting.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "instance_setting.put"))]
    pub async fn put_instance_setting(&self, key: &str, value: &Value) -> Result<()> {
        sqlx::query(
            "INSERT INTO instance_settings (key, value, updated_at) VALUES (?, ?, ?)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        )
        .bind(key)
        .bind(serde_json::to_string(value)?)
        .bind(Utc::now())
        .execute(&self.write)
        .await?;
        Ok(())
    }

    /// Reads, changes and keeps one instance-wide setting as one transaction
    /// that holds the write lock from its first statement: two changes at
    /// once queue, and neither writes over the other's. `change` gets the
    /// setting as a `S` (its default if unset); an `Err` from it keeps
    /// nothing and is answered as it is.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "instance_setting.update"))]
    pub async fn update_instance_setting_as<S, T, E>(
        &self,
        key: &str,
        change: impl FnOnce(&mut S) -> std::result::Result<T, E>,
    ) -> Result<std::result::Result<T, E>>
    where
        S: serde::de::DeserializeOwned + Serialize + Default,
    {
        let mut tx = self.write.begin().await?;
        // A write first: a read first would let another writer in between.
        sqlx::query(
            "INSERT INTO instance_settings (key, value, updated_at) VALUES (?, ?, ?)
             ON CONFLICT (key) DO UPDATE SET updated_at = excluded.updated_at",
        )
        .bind(key)
        .bind(serde_json::to_string(&S::default())?)
        .bind(Utc::now())
        .execute(&mut *tx)
        .await?;
        let (json,): (String,) =
            sqlx::query_as("SELECT value FROM instance_settings WHERE key = ?").bind(key).fetch_one(&mut *tx).await?;
        let mut setting: S =
            serde_json::from_str(&json).map_err(|source| StoreError::Misshapen { key: key.to_owned(), source })?;
        let out = match change(&mut setting) {
            Ok(out) => out,
            Err(refused) => return Ok(Err(refused)),
        };
        sqlx::query("UPDATE instance_settings SET value = ? WHERE key = ?")
            .bind(serde_json::to_string(&setting)?)
            .bind(key)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Ok(out))
    }

    /// Deletes one instance-wide JSON setting.
    #[tracing::instrument(skip_all, fields(db.system = "sqlite", db.operation = "instance_setting.delete"))]
    pub async fn delete_instance_setting(&self, key: &str) -> Result<()> {
        sqlx::query("DELETE FROM instance_settings WHERE key = ?").bind(key).execute(&self.write).await?;
        Ok(())
    }
}

// ── Export and import ────────────────────────────────────────────────
// A user's settings as a file, for backup, moving
// between servers, and seeding a stack. JSON here: palantarr's settings are
// already a JSON document.

/// The newest bundle this build reads.
pub const BUNDLE_SCHEMA: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BundleMeta {
    pub schema: u32,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub exported_at: String,
    /// Whose settings these were. Import ignores it from users (they import
    /// into themselves); a trusted seeder may use it to pick the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SettingsBundle {
    pub palantarr: BundleMeta,
    #[serde(default)]
    pub settings: Settings,
}

impl SettingsBundle {
    pub fn new(owner: &str, version: &str, settings: Settings) -> Self {
        SettingsBundle {
            palantarr: BundleMeta {
                schema: BUNDLE_SCHEMA,
                version: version.to_owned(),
                exported_at: Utc::now().to_rfc3339(),
                owner: Some(owner.to_owned()),
            },
            settings,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportSummary {
    /// Settings written.
    pub settings: usize,
    pub replaced: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("not a palantarr settings file: {0}")]
    Invalid(#[from] serde_json::Error),
    #[error("this file needs a newer palantarr (schema {0}; this build reads up to {BUNDLE_SCHEMA})")]
    TooNew(u32),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl Store {
    /// Imports a bundle into `owner` (never the bundle's own `owner`: that's
    /// for a trusted seeder to pass in). `replace` makes the bundle the whole
    /// of their settings; otherwise only settings they don't have yet are
    /// added, and theirs are kept.
    pub async fn import_settings(
        &self,
        owner: &str,
        bundle: &str,
        replace: bool,
    ) -> std::result::Result<ImportSummary, ImportError> {
        let bundle: SettingsBundle = serde_json::from_str(bundle)?;
        if bundle.palantarr.schema > BUNDLE_SCHEMA {
            return Err(ImportError::TooNew(bundle.palantarr.schema));
        }
        let written = if replace {
            self.put_settings(owner, &bundle.settings).await?;
            bundle.settings.len()
        } else {
            let (_, n) = self
                .update_settings(owner, |current| {
                    let mut n = 0;
                    for (k, v) in bundle.settings {
                        if !current.contains_key(&k) {
                            current.insert(k, v);
                            n += 1;
                        }
                    }
                    n
                })
                .await?;
            n
        };
        Ok(ImportSummary { settings: written, replaced: replace })
    }
}

/// Puts a staged restore in place of the database before it opens, and
/// drops the old one's WAL files with it.
fn apply_staged_restore(dir: &Path) -> Result<()> {
    let staged = dir.join(RESTORE_FILE);
    if !staged.exists() {
        return Ok(());
    }
    let io = |e: std::io::Error| StoreError::File(format!("restoring {}: {e}", staged.display()));
    for side in ["-wal", "-shm"] {
        match std::fs::remove_file(dir.join(format!("{DB_FILE}{side}"))) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io(e)),
            _ => {}
        }
    }
    std::fs::rename(&staged, dir.join(DB_FILE)).map_err(io)?;
    tracing::warn!(dir = %dir.display(), "restored the database from a staged backup");
    Ok(())
}

/// Moves the database in `dir`, not open, and its users' files to a new
/// folder there, `old-data-<n>`, to begin again with none; which. All of it
/// or, when some can't be moved, none.
pub fn set_aside(dir: &Path) -> Result<std::path::PathBuf> {
    let failed = |at: &Path, e: std::io::Error| StoreError::File(format!("moving {} aside: {e}", at.display()));
    let aside = (1u32..).map(|n| dir.join(format!("old-data-{n}"))).find(|at| !at.exists()).expect("a free number");
    std::fs::create_dir(&aside).map_err(|e| failed(&aside, e))?;
    let mut moved: Vec<String> = vec![];
    for name in [DB_FILE.to_owned(), format!("{DB_FILE}-wal"), format!("{DB_FILE}-shm"), FILES_DIR.to_owned()] {
        match std::fs::rename(dir.join(&name), aside.join(&name)) {
            Ok(()) => moved.push(name),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                // A database and its log are only any good together.
                for back in &moved {
                    std::fs::rename(aside.join(back), dir.join(back)).map_err(|e| failed(&aside.join(back), e))?;
                }
                // told: one it can't remove is empty, and the next takes another name.
                let _ = std::fs::remove_dir(&aside);
                return Err(failed(&dir.join(&name), e));
            }
        }
    }
    Ok(aside)
}

/// A consistent copy of the database `pool` reads at `to`, a file that
/// mustn't exist yet.
async fn vacuum_into(pool: &SqlitePool, to: &Path) -> Result<()> {
    if to.exists() {
        return Err(StoreError::File(format!("{} exists: a backup never overwrites", to.display())));
    }
    let to = to.to_str().ok_or_else(|| StoreError::File(format!("{}: not UTF-8", to.display())))?;
    sqlx::query("VACUUM INTO ?").bind(to).execute(pool).await?;
    Ok(())
}

/// Puts users' files, from `files`, in the backup at `to`; how many
/// couldn't be read. A backup it can't finish isn't left.
async fn with_user_files(files: &user_files::Files, to: &Path) -> Result<usize> {
    let pool =
        SqlitePoolOptions::new().max_connections(1).connect_with(SqliteConnectOptions::new().filename(to)).await?;
    let packed = user_files::pack(files, &pool).await;
    pool.close().await;
    if packed.is_err()
        && let Err(e) = std::fs::remove_file(to)
    {
        tracing::warn!(backup = %to.display(), error = %e, "a backup without all of users' files couldn't be removed: it isn't whole");
    }
    packed
}

/// Removes a copy of the database, `scratch`: as large as it, so one that
/// stays is said.
fn remove_copy(scratch: &Path) {
    if let Err(e) = std::fs::remove_dir_all(scratch) {
        tracing::warn!(folder = %scratch.display(), error = %e, "a copy of the database made to check couldn't be removed");
    }
}

/// A migrated copy of a data directory's database, in a scratch directory.
pub struct CheckedCopy {
    store: Store,
    scratch: std::path::PathBuf,
}

impl CheckedCopy {
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Closes the copy and removes it.
    pub async fn discard(self) {
        self.store.close().await;
        remove_copy(&self.scratch);
    }
}

/// For tests of what waits on the write lock.
#[cfg(test)]
pub(crate) mod test_support {
    use std::time::Duration;

    use sqlx::{Sqlite, pool::PoolConnection};

    use crate::Store;

    /// `v`, an object, as settings.
    pub(crate) fn obj(v: serde_json::Value) -> crate::Settings {
        let serde_json::Value::Object(settings) = v else { panic!("settings are an object") };
        settings
    }

    /// A store in a file of its own: in memory, one connection is all there is.
    pub(crate) async fn file_store() -> (palantarr_sdk::testing::TempDir, Store) {
        let tmp = palantarr_sdk::testing::TempDir::new("store");
        let s = Store::open(&tmp.path().join("data")).await.expect("a file store opens");
        (tmp, s)
    }

    /// The write lock, held until the connection is closed.
    pub(crate) async fn hold_the_write_lock(s: &Store) -> PoolConnection<Sqlite> {
        let mut held = s.write.acquire().await.expect("a connection");
        sqlx::query("BEGIN IMMEDIATE").execute(&mut *held).await.expect("the write lock");
        held
    }

    /// `f`'s answer, if it came within a second: it isn't meant to.
    pub(crate) async fn within_a_second<T>(f: impl Future<Output = T>) -> Option<T> {
        // short: for what isn't meant to come
        tokio::time::timeout(Duration::from_secs(1), f).await.ok()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::test_support::{file_store, hold_the_write_lock, obj};

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn readers_never_wait_on_writers() {
        let (_tmp, s) = file_store().await;
        s.put_settings("ada@example.com", &obj(json!({"theme": "dark"}))).await.unwrap();
        let held = hold_the_write_lock(&s).await;
        let mut writes = tokio::task::JoinSet::new();
        for i in 0..8 {
            let s = s.clone();
            writes.spawn(async move { s.put_settings(&format!("u{i}"), &Settings::new()).await });
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let mut reads = tokio::task::JoinSet::new();
        for _ in 0..16 {
            let s = s.clone();
            reads.spawn(async move { s.settings("ada@example.com").await });
        }
        let read = palantarr_sdk::testing::comes("reads, while writes queue", reads.join_all()).await;
        assert!(read.iter().all(|r| r.as_ref().unwrap()["theme"] == "dark"));
        held.close().await.unwrap();
        while let Some(done) = writes.join_next().await {
            done.unwrap().unwrap();
        }
        assert_eq!(s.owners().await.unwrap().len(), 9);
    }

    #[tokio::test]
    async fn settings_are_per_user_and_default_empty() {
        let s = Store::in_memory().await.unwrap();
        assert!(s.settings("ada@example.com").await.unwrap().is_empty());
        s.put_settings("ada@example.com", &obj(json!({"start_page": "plugins"}))).await.unwrap();
        assert_eq!(s.settings("ada@example.com").await.unwrap()["start_page"], "plugins");
        assert!(s.settings("bo@example.com").await.unwrap().is_empty());
        s.put_settings("ada@example.com", &obj(json!({"x": 1}))).await.unwrap();
        assert_eq!(s.settings("ada@example.com").await.unwrap(), obj(json!({"x": 1})));
        assert_eq!(s.owners().await.unwrap(), vec!["ada@example.com"]);
    }

    #[tokio::test]
    async fn a_patch_sets_and_removes_only_its_keys() {
        let s = Store::in_memory().await.unwrap();
        s.put_settings("ada@example.com", &obj(json!({"theme": "dark", "start_page": "plugins"}))).await.unwrap();
        let merged = s.patch_settings("ada@example.com", &obj(json!({"start_page": null, "home": {"a": 1}}))).await;
        assert_eq!(merged.unwrap(), obj(json!({"theme": "dark", "home": {"a": 1}})));
        assert_eq!(s.settings("ada@example.com").await.unwrap(), obj(json!({"theme": "dark", "home": {"a": 1}})));
        // Someone with none yet gets just the patch.
        assert_eq!(s.patch_settings("bo@example.com", &obj(json!({"x": 1}))).await.unwrap(), obj(json!({"x": 1})));
    }

    /// A file store after 24 calls of `send` (each with its own number),
    /// sent at once, each answered without error.
    async fn sent_at_once<T, F>(send: impl Fn(Store, u32) -> F) -> (palantarr_sdk::testing::TempDir, Store)
    where
        T: Send + 'static,
        F: Future<Output = Result<T>> + Send + 'static,
    {
        let tmp = palantarr_sdk::testing::TempDir::new("store");
        let s = Store::open(&tmp.path().join("data")).await.unwrap();
        let mut sent = tokio::task::JoinSet::new();
        for i in 0..24 {
            sent.spawn(send(s.clone(), i));
        }
        while let Some(done) = sent.join_next().await {
            done.unwrap().unwrap();
        }
        (tmp, s)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn patches_at_once_to_a_file_store_all_land() {
        let (_tmp, s) = sent_at_once(|s, i| async move {
            s.patch_settings("ada@example.com", &obj(json!({ format!("key{i}"): i }))).await
        })
        .await;
        assert_eq!(s.settings("ada@example.com").await.unwrap().len(), 24);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn instance_setting_updates_at_once_to_a_file_store_all_land() {
        let (_tmp, s) = sent_at_once(|s, i| async move {
            s.update_instance_setting_as("list", |list: &mut Vec<u32>| {
                list.push(i);
                Ok::<_, ()>(())
            })
            .await
        })
        .await;
        let mut list: Vec<u32> = s.instance_setting_as("list").await.unwrap().unwrap();
        list.sort_unstable();
        assert_eq!(list, (0..24).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn an_instance_setting_update_refused_keeps_nothing() {
        let s = Store::in_memory().await.unwrap();
        let refused = s.update_instance_setting_as("list", |list: &mut Vec<u32>| {
            list.push(1);
            Err::<(), _>("no")
        });
        assert_eq!(refused.await.unwrap(), Err("no"));
        assert_eq!(s.instance_setting_as::<Vec<u32>>("list").await.unwrap(), None, "unset stays unset");
        s.put_instance_setting("list", &json!([7])).await.unwrap();
        let answered = s.update_instance_setting_as("list", |list: &mut Vec<u32>| Ok::<_, ()>(list.len())).await;
        assert_eq!(answered.unwrap(), Ok(1));
        s.put_instance_setting("list", &json!({"not": "a list"})).await.unwrap();
        let misshapen = s.update_instance_setting_as("list", |_: &mut Vec<u32>| Ok::<_, ()>(())).await;
        assert!(matches!(misshapen, Err(StoreError::Misshapen { .. })), "{misshapen:?}");
    }

    #[tokio::test]
    async fn a_file_store_outlives_its_connection() {
        let tmp = palantarr_sdk::testing::TempDir::new("store");
        let dir = tmp.path().join("data");
        {
            let s = Store::open(&dir).await.unwrap();
            assert_eq!(s.path(), Some(dir.join(DB_FILE).as_path()));
            s.put_settings("ada@example.com", &obj(json!({"kept": true}))).await.unwrap();
        }
        let s = Store::open(&dir).await.unwrap();
        assert_eq!(s.settings("ada@example.com").await.unwrap()["kept"], true);
        drop(s);
    }

    #[tokio::test]
    async fn an_in_memory_store_outlives_its_pools_connection() {
        let s = Store::in_memory().await.unwrap();
        s.put_settings("ada@example.com", &obj(json!({"kept": true}))).await.unwrap();
        // As a query cancelled mid-flight, or an idle connection retired, leaves it.
        s.write.acquire().await.unwrap().close().await.unwrap();
        assert_eq!(s.settings("ada@example.com").await.unwrap()["kept"], true);
        // Each its own database.
        assert!(Store::in_memory().await.unwrap().settings("ada@example.com").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn export_then_import_round_trips() {
        let s = Store::in_memory().await.unwrap();
        let mine = obj(json!({"start_page": "calendar", "hidden": ["a"]}));
        let bundle = serde_json::to_string(&SettingsBundle::new("ada@example.com", "test", mine.clone())).unwrap();
        let summary = s.import_settings("bo@example.com", &bundle, true).await.unwrap();
        assert_eq!(summary, ImportSummary { settings: 2, replaced: true });
        // Into the importer, not the bundle's owner.
        assert_eq!(s.settings("bo@example.com").await.unwrap(), mine);
        assert!(s.settings("ada@example.com").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn merge_keeps_what_the_user_has() {
        let s = Store::in_memory().await.unwrap();
        s.put_settings("ada@example.com", &obj(json!({"start_page": "plugins"}))).await.unwrap();
        let bundle = json!({"palantarr": {"schema": 1}, "settings": {"start_page": "calendar", "new": 1}}).to_string();
        let summary = s.import_settings("ada@example.com", &bundle, false).await.unwrap();
        assert_eq!(summary.settings, 1);
        assert_eq!(s.settings("ada@example.com").await.unwrap(), obj(json!({"start_page": "plugins", "new": 1})));
    }

    #[tokio::test]
    async fn import_refuses_junk_and_newer_schemas() {
        let s = Store::in_memory().await.unwrap();
        assert!(matches!(s.import_settings("a", "{}", true).await, Err(ImportError::Invalid(_))));
        let newer = json!({"palantarr": {"schema": BUNDLE_SCHEMA + 1}, "settings": {}}).to_string();
        assert!(matches!(s.import_settings("a", &newer, true).await, Err(ImportError::TooNew(_))));
    }

    #[tokio::test]
    async fn instance_settings_round_trip_without_affecting_owners() {
        let s = Store::in_memory().await.unwrap();
        assert_eq!(s.instance_setting_as::<Value>("home_default").await.unwrap(), None);
        let layout = serde_json::json!({ "version": 1, "widgets": [{ "plugin": "calendar", "widget": "week", "x": 0, "y": 0, "w": 6, "h": 4 }] });
        s.put_instance_setting("home_default", &layout).await.unwrap();
        assert_eq!(s.instance_setting_as::<Value>("home_default").await.unwrap(), Some(layout));
        assert!(s.owners().await.unwrap().is_empty());
        s.delete_instance_setting("home_default").await.unwrap();
        assert_eq!(s.instance_setting_as::<Value>("home_default").await.unwrap(), None);
    }

    #[tokio::test]
    async fn an_instance_setting_of_another_shape_is_an_error_not_a_default() {
        #[derive(Debug, Default, Deserialize)]
        struct Kept {
            #[serde(default)]
            names: Vec<String>,
        }
        let s = Store::in_memory().await.unwrap();
        s.put_instance_setting("kept", &json!({ "names": "one" })).await.unwrap();
        let read = s.instance_setting_as::<Kept>("kept").await;
        assert!(matches!(&read, Err(StoreError::Misshapen { key, .. }) if key == "kept"), "{read:?}");
        s.put_instance_setting("kept", &json!({ "names": ["one"] })).await.unwrap();
        assert_eq!(s.instance_setting_as::<Kept>("kept").await.unwrap().unwrap().names, ["one"]);
    }
}
