//! Finding the disc a title is: its file, as the plugin it's from names it,
//! in one of the libraries, or read through the server where it's in none
//! here.

use std::{
    ffi::OsString,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
};

use palantarr_sdk::{
    FromPlugin, Item, ItemFile, ItemRef, content_types,
    runtime::{Acting, FileReader, Host, PluginError},
};
use palantarr_session_program::library;
use palantarr_titles::disc;
use tokio::runtime::Handle;

fn refused(why: impl Into<String>) -> PluginError {
    PluginError::BadRequest(why.into())
}

/// A disc as it's played.
pub enum Disc {
    /// On a volume here: an image, or its folder's own folder, as a player
    /// takes it.
    Here(PathBuf),
    /// An image on none, read through the server.
    Served(Arc<FileReader>),
}

impl Disc {
    /// What the player program is told it is.
    pub fn argument(&self) -> OsString {
        match self {
            Disc::Here(path) => path.clone().into(),
            Disc::Served(file) => format!("fed:{}", file.size()).into(),
        }
    }

    pub fn served(&self) -> Option<&FileReader> {
        match self {
            Disc::Here(_) => None,
            Disc::Served(file) => Some(file),
        }
    }

    /// What of it can't be played and why, told by its video, for the user:
    /// an error when that's all of it, or its film. One that can't be
    /// looked at is the player's to say.
    pub async fn unplayable(&self) -> Result<Option<String>, String> {
        let on = Handle::current();
        let look: Box<dyn FnOnce() -> io::Result<Option<palantarr_probe::disc::Disc>> + Send> = match self {
            Disc::Here(path) => {
                let path = path.clone();
                Box::new(move || palantarr_probe::disc::disc(&path))
            }
            Disc::Served(file) => {
                let (file, size) = (file.clone(), file.size());
                Box::new(move || palantarr_probe::disc::reader(&mut Reading { file, on, at: 0 }, size))
            }
        };
        let looked = tokio::task::spawn_blocking(look).await.unwrap_or_else(|e| Err(io::Error::other(e)));
        let found = looked.unwrap_or_else(|e| {
            tracing::warn!(disc = %self.argument().display(), error = %e, "a disc wasn't read for whether it can be played");
            None
        });
        let Some((found, why)) = found.and_then(|f| f.unreadable().map(|why| (f, why))) else { return Ok(None) };
        if found.playable() {
            Ok(Some(format!("Part of this disc can't be played: {why}")))
        } else {
            Err(format!("This disc can't be played: {why}"))
        }
    }
}

/// An image read through the server, as a file on a volume is.
struct Reading {
    file: Arc<FileReader>,
    on: Handle,
    at: u64,
}

impl Read for Reading {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let count = (to.len() as u64).min(self.file.size().saturating_sub(self.at));
        if count == 0 {
            return Ok(0);
        }
        let read = self.on.block_on(self.file.read(self.at, count)).map_err(io::Error::other)?;
        to[..read.len()].copy_from_slice(&read);
        self.at += read.len() as u64;
        Ok(read.len())
    }
}

impl Seek for Reading {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let (from, by) = match to {
            SeekFrom::Start(at) => (at, 0),
            SeekFrom::End(by) => (self.file.size(), by),
            SeekFrom::Current(by) => (self.at, by),
        };
        self.at = from.checked_add_signed(by).ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

/// The disc `item` is, under `media_root`, or else as `acting` may read it
/// through the server.
pub async fn of(item: &FromPlugin<ItemRef>, media_root: &Path, acting: &Acting) -> Result<Disc, PluginError> {
    let host = library::host()?;
    let found = library::title(&host, item).await?;
    let file = file_of(&found, &item.item.parts).ok_or_else(|| refused(format!("{} has no disc", found.title)))?;
    let why = match find(media_root, file).await {
        Ok(path) => return Ok(Disc::Here(path)),
        Err(why) => why,
    };
    match through_the_server(host, acting, item, file).await {
        Ok(read) => Ok(Disc::Served(Arc::new(read))),
        Err(e) => Err(refused(format!("{why}, and it can't be read through the server: {e}"))),
    }
}

async fn through_the_server(
    host: Host,
    acting: &Acting,
    item: &FromPlugin<ItemRef>,
    file: &ItemFile,
) -> Result<FileReader, PluginError> {
    if disc::folder(&file.name).is_some() {
        return Err(refused("a disc's folder is many files, and only an image can be"));
    }
    library::served(host, acting, item, &file.name, |a| a.content_type == content_types::VIDEO_DISC).await
}

/// The disc among `item`'s files that holds one of `parts`, or the first
/// for none.
pub fn file_of<'a>(item: &'a Item, parts: &'a [String]) -> Option<&'a ItemFile> {
    library::files_of(item, parts).find(|f| disc::is_disc(&f.name))
}

/// The disc `file` under `media_root` ([`library::find`]).
pub async fn find(media_root: &Path, file: &ItemFile) -> Result<PathBuf, PluginError> {
    let found = library::find(media_root, file).await?;
    // A player is given what holds the disc's folder.
    let whole = disc::folder(&found.to_string_lossy()).and_then(|_| found.ancestors().nth(2).map(Path::to_owned));
    Ok(whole.unwrap_or(found))
}
