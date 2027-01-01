//! What's recorded of each file placed, or being placed, in the plugin's
//! own storage on this device: it never goes to the server followed.

use palantarr_file_ops::look::Stamp;
use palantarr_sdk::runtime::{Expect, Host, PluginError};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest as _, Sha256};

use crate::digest;

/// What's recorded of a file, a document each.
pub trait Recorded: Serialize + DeserializeOwned {
    const COLLECTION: &str;

    /// What makes it this file's and no other's.
    fn place(&self) -> String;
}

/// One file of a kept title in one folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The folder, as the user wrote it.
    pub folder: String,
    /// Where in it, `/` between its parts.
    pub path: String,
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    pub asset_id: String,
    pub title: String,
    /// What was last put there; none, not placed yet.
    #[serde(default)]
    pub placed: Option<Placed>,
    #[serde(default)]
    pub work: Option<Work>,
    #[serde(default)]
    pub waits: Option<Waits>,
    /// The file as it was when it was found not to be the one placed.
    #[serde(default)]
    pub changed: Option<Stamp>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    pub version: String,
    pub digest: String,
    pub size: u64,
}

/// How far a file has got.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    /// The version being placed; none, the file is being taken away.
    pub version: Option<String>,
    pub size: u64,
    pub step: Step,
    /// How much of this step is done, and the digest of that much.
    pub done: u64,
    pub digest: String,
    /// The whole new file's digest, once it's all here.
    #[serde(default)]
    pub fetched: Option<String>,
    /// Where it's written until it's whole, in the folder.
    #[serde(default)]
    pub staged: Option<String>,
    /// The file in place, as it was while it was found unchanged.
    #[serde(default)]
    pub seen: Option<Stamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Reading the file in place: whether it's still the one placed.
    Comparing,
    Fetching,
    /// Reading back what was written.
    Checking,
    /// Whole: being put in place.
    Placing,
}

impl Work {
    pub fn new(version: Option<String>, size: u64, step: Step) -> Work {
        let digest = digest::start();
        Work { version, size, step, done: 0, digest, fetched: None, staged: None, seen: None }
    }

    /// On to `step`, from its beginning.
    pub fn onto(&mut self, step: Step) {
        (self.step, self.done, self.digest) = (step, 0, digest::start());
    }

    pub fn read(&mut self, part: &[u8]) {
        if part.is_empty() {
            return;
        }
        self.digest = digest::then(&self.digest, part);
        self.done += part.len() as u64;
    }
}

/// Why nothing more is done for a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waits {
    pub why: String,
    /// Until the user retries it; else it's tried again by itself.
    pub held: bool,
}

impl Recorded for Record {
    const COLLECTION: &str = "placed";

    fn place(&self) -> String {
        format!("{}\n{}", self.folder, self.path)
    }
}

/// Every record, in the plugin's storage.
#[derive(Clone)]
pub struct Records {
    host: Host,
}

/// A record as it was read, and written back only over the same one.
pub struct Held<R = Record> {
    pub record: R,
    version: Option<i64>,
}

impl<R> Held<R> {
    pub fn new(record: R) -> Held<R> {
        Held { record, version: None }
    }
}

impl Records {
    pub fn new(host: Host) -> Records {
        Records { host }
    }

    pub async fn all<R: Recorded>(&self) -> Result<Vec<Held<R>>, PluginError> {
        let docs = self.host.store().list_all::<R>(R::COLLECTION, "", None).await?;
        Ok(docs.into_iter().map(|d| Held { record: d.value, version: Some(d.version) }).collect())
    }

    /// Writes `held`, unless another call wrote it since.
    pub async fn write<R: Recorded>(&self, held: &mut Held<R>) -> Result<(), PluginError> {
        let expect = held.version.map_or(Expect::Absent, Expect::Version);
        let written = self.host.store().put(R::COLLECTION, &key(&held.record.place()), &held.record, expect).await?;
        held.version = Some(written.map_err(|_| elsewhere())?);
        Ok(())
    }

    /// Forgets `held`, unless another call wrote it since.
    pub async fn forget<R: Recorded>(&self, held: &Held<R>) -> Result<(), PluginError> {
        let Some(version) = held.version else { return Ok(()) };
        let gone =
            self.host.store().delete(R::COLLECTION, &key(&held.record.place()), Expect::Version(version)).await?;
        gone.map(|_| ()).map_err(|_| elsewhere())
    }
}

fn elsewhere() -> PluginError {
    PluginError::Upstream("the folders are being kept in step by another call".into())
}

/// The key of what's kept of `place`: its own, and no other's.
pub fn key(place: &str) -> String {
    hex::encode(Sha256::digest(place))
}
