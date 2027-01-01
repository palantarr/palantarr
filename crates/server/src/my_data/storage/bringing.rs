//! A copy read back out of storage of a user's own, into the archive
//! *Bring it back* reads: whichever server made it.

use std::path::Path;

use palantarr_api::{
    my_data::BringLine,
    own_storage::{CopyForm, KeptCopy},
};
use palantarr_sdk::StoredFile;
use palantarr_store::Store;
use tokio::{fs, io::AsyncWriteExt as _, sync::mpsc};

use super::remote::Remote;
use crate::{
    downloads::ZipStream,
    my_data::upload::{SIZE_MAX, disk_failed, room_for},
};

/// The most files one may be.
const FILES_MAX: usize = 100_000;

/// Reads `copy` to the file `path`, beside `store`'s data, saying how far it
/// is.
pub async fn fetch(
    remote: &Remote,
    copy: &KeptCopy,
    (store, path): (&Store, &Path),
    tx: &mpsc::Sender<BringLine>,
) -> Result<(), String> {
    let said = |e: crate::body::CallFailed| e.error;
    let files = match copy.form {
        CopyForm::Files => remote.files(Some(&copy.name), None).await.map_err(said)?,
        CopyForm::Zip => {
            let top = remote.files(None, Some(1)).await.map_err(said)?;
            top.into_iter().filter(|f| f.path == copy.name).collect()
        }
    };
    let of: u64 = files.iter().map(|f| f.size).fold(0, u64::saturating_add);
    if files.is_empty() {
        return Err("the copy isn't there any more".into());
    }
    if of > SIZE_MAX || files.len() > FILES_MAX {
        return Err("it's larger than what can be brought back".into());
    }
    room_for(store, of).map_err(|e| kept(&e))?;
    let to = fs::File::create(path).await.map_err(|e| kept(&e))?;
    let mut f = Fetching { remote, to, tx, done: 0, of };
    match copy.form {
        CopyForm::Files => f.folder(&copy.name, &files).await?,
        CopyForm::Zip => {
            f.file(&files[0], "your data").await?;
        }
    }
    f.to.flush().await.map_err(|e| kept(&e))
}

/// Why a copy read back isn't kept.
pub fn kept(e: &std::io::Error) -> String {
    disk_failed(e, "it couldn't be kept on this server while it's read: see its log")
}

struct Fetching<'a> {
    remote: &'a Remote,
    to: fs::File,
    tx: &'a mpsc::Sender<BringLine>,
    done: u64,
    of: u64,
}

impl Fetching<'_> {
    async fn folder(&mut self, copy: &str, files: &[StoredFile]) -> Result<(), String> {
        let mut zip = ZipStream::default();
        for f in files {
            let Some(name) = f.path.strip_prefix(copy).and_then(|p| p.strip_prefix('/')) else { continue };
            self.write(&zip.begin(name.as_bytes().to_vec())).await?;
            let (crc, size) = self.file(f, name).await?;
            zip.wrote(usize::try_from(size).map_err(|e| e.to_string())?);
            self.write(&zip.end(crc, size)).await?;
        }
        self.write(&zip.finish()).await
    }

    /// Writes one's bytes: what they come to.
    async fn file(&mut self, f: &StoredFile, called: &str) -> Result<(u32, u64), String> {
        let (mut crc, mut size) = (crc32fast::Hasher::new(), 0);
        let mut reading = self.remote.get(&f.path).await.map_err(|e| e.error)?;
        loop {
            let step = format!("Reading {called}");
            let _ = self.tx.send(BringLine::Step { step, done: self.done + size, of: self.of }).await;
            let Some(part) = reading.next().await.map_err(|e| format!("{called}: {}", e.error))? else { break };
            crc.update(&part);
            size += part.len() as u64;
            if size > f.size {
                return Err(format!("{called} is larger than your storage said"));
            }
            self.write(&part).await?;
        }
        if size < f.size {
            return Err(format!("{called} ended after {size} of its {} bytes: try again", f.size));
        }
        self.done += size;
        Ok((crc.finalize(), size))
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.to.write_all(bytes).await.map_err(|e| kept(&e))
    }
}
