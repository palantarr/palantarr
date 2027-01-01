//! A manager's files: its folders, files placed, scanned and recycled.

use std::path::{Path, PathBuf};

use palantarr_file_ops as ops;
use palantarr_sdk::runtime::{PluginError, blocking};
use palantarr_titles::{disc, extra::ExtraKind};

use crate::{History, Shelves, extras::without_extras, remote};

/// Where [`Placing::place`] put an imported file.
#[derive(Clone, Debug)]
pub struct Placed {
    /// The name it had where it was imported from.
    pub came_as: String,
    /// Relative to the library, `/`-separated.
    pub path: String,
    pub method: ops::ImportMethod,
    pub size_bytes: Option<u64>,
    /// Where the file that was there went.
    pub recycled: Option<String>,
}

/// A manager's folders: its library, where its downloads arrive, and
/// where removed files go, under `/media` by its folder name unless set;
/// and where its clients' folders are ([`remote::RemotePaths`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders {
    pub library_root: String,
    pub downloads_root: String,
    pub recycle_dir: String,
    pub remote_paths: remote::RemotePaths,
}

impl Folders {
    fn default_of(kind: &str, folder: &str) -> String {
        format!("/media/{kind}/{folder}")
    }

    /// The settings a manager declares for them, its titles called `what`
    /// (e.g. "film").
    pub fn settings(folder: &str, what: &str) -> [palantarr_sdk::Setting; 4] {
        use palantarr_sdk::{Setting, SettingKind};
        [
            Setting::new("libraryRoot", "Library root", SettingKind::Directory)
                .default_value(Self::default_of("library", folder))
                .describe(format!("Where the library's {what} folders are, on the shared media volume.")),
            Setting::new("downloadsRoot", "Downloads root", SettingKind::Directory)
                .default_value(Self::default_of("downloads", folder))
                .describe(format!("Where finished {what} downloads are looked for, to import into the library root.")),
            Setting::new("recycleDir", "Recycle directory", SettingKind::Directory)
                .default_value(Self::default_of("recycle", folder))
                .describe(format!(
                    "Where {what} files go when they're removed with their title or replaced by an import: while it can't be written to, none is replaced."
                )),
            remote::RemotePaths::setting(),
        ]
    }

    /// As `settings` has them, named as the plugin opens them
    /// ([`palantarr_sdk::local_path`]).
    pub fn read(settings: &palantarr_sdk::Resolved, folder: &str) -> Self {
        let read = |id: &str, kind: &str| {
            let set = settings.text(id).map_or_else(|| Self::default_of(kind, folder), str::to_owned);
            palantarr_sdk::local_path(&set).to_string_lossy().into_owned()
        };
        Self {
            library_root: read("libraryRoot", "library"),
            downloads_root: read("downloadsRoot", "downloads"),
            recycle_dir: read("recycleDir", "recycle"),
            remote_paths: remote::RemotePaths::read(settings),
        }
    }
}

/// Moves those of a title's `files` (relative to `library_root`) that are
/// there into `recycle_dir`, each with its subtitle sidecars
/// ([`crate::subtitles::beside`]), answering where each went, on a
/// blocking thread. A path out of the library is refused.
pub(crate) async fn recycle(
    library_root: &str,
    recycle_dir: &str,
    files: &[String],
) -> Result<Vec<String>, PluginError> {
    if files.is_empty() {
        return Ok(vec![]);
    }
    let (root, bin, files) = (library_root.to_owned(), recycle_dir.to_owned(), files.to_vec());
    off_runtime(move || {
        let sidecars = |f: &String| crate::subtitles::beside(&root, f);
        let all: Vec<String> = files.iter().flat_map(|f| [vec![f.clone()], sidecars(f)].concat()).collect();
        recycle_now(&root, &bin, &all)
    })
    .await?
}

/// [`recycle`], on the thread it's called on.
pub(crate) fn recycle_now(library_root: &str, recycle_dir: &str, files: &[String]) -> Result<Vec<String>, PluginError> {
    use std::path::Path;
    let (root, bin) = (Path::new(library_root), Path::new(recycle_dir));
    let mut moved = vec![];
    for rel in files {
        let target = palantarr_file_ops::safe_join(root, Path::new(rel))
            .map_err(|e| PluginError::BadRequest(format!("unsafe file path: {e}")))?;
        if target.exists() {
            // A disc's folder goes whole, not only the index it's kept by.
            let to = match target.parent().zip(disc::beside(rel)) {
                Some((folder, beside)) => palantarr_file_ops::recycle_folder(root, folder, beside, bin),
                None => palantarr_file_ops::recycle_file(root, &target, bin),
            }
            .map_err(|e| PluginError::Upstream(format!("recycle failed: {e}")))?;
            moved.push(to.to_string_lossy().into_owned());
        }
    }
    Ok(moved)
}

/// `work` (file work) run on a blocking thread ([`blocking`]), so a disk
/// that doesn't answer holds up only what waits for it; a thread that
/// couldn't finish it is an upstream error.
pub async fn off_runtime<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, PluginError> {
    blocking(work).await.map_err(|e| PluginError::Upstream(format!("file work failed: {e}")))
}

/// `work` (file work) run where it's called, for what can't await it: the
/// runtime's other work goes on meanwhile, on another of its threads,
/// where it has more than one.
pub(crate) fn waiting_here<T>(work: impl FnOnce() -> T) -> T {
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(rt) = tokio::runtime::Handle::try_current()
        && rt.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread
    {
        return tokio::task::block_in_place(work);
    }
    work()
}

/// Whether a manager's library folder is there and shares a filesystem
/// with its downloads, so imports are hardlinks and atomic moves; and
/// whether each remote path mapping's local folder is there.
pub fn check_storage(
    library_root: &str,
    downloads_root: &str,
    remote: &remote::RemotePaths,
) -> palantarr_sdk::CheckOutcome {
    use palantarr_sdk::CheckOutcome;
    let lib = std::path::Path::new(library_root);
    if let Err(why) = make_library(lib) {
        return CheckOutcome::failed(why);
    }
    if let Some(m) = remote.mappings().find(|m| !palantarr_sdk::local_path(&m.local).is_dir()) {
        return CheckOutcome::failed(format!(
            "{}'s `{}` maps to `{}`, which does not exist or is not a directory",
            m.client, m.remote, m.local
        ));
    }
    match palantarr_file_ops::check_same_filesystem(lib, std::path::Path::new(downloads_root)) {
        Ok(report) => match report.remediation() {
            Some(remediation) => CheckOutcome::failed(remediation),
            None => CheckOutcome::ok(format!(
                "`{library_root}` and `{downloads_root}` share a filesystem (hardlinks & atomic moves ready)"
            )),
        },
        Err(e) => CheckOutcome::failed(format!("storage check failed: {e}")),
    }
}

/// Makes a library folder that isn't there yet, as on a fresh install, on
/// a volume that is: something of it, short of the filesystem's root, must
/// be there already, or its volume isn't mounted.
pub(crate) fn make_library(lib: &std::path::Path) -> Result<(), String> {
    let shown = lib.display();
    if lib.is_dir() {
        return Ok(());
    }
    if lib.exists() {
        return Err(format!("libraryRoot `{shown}` isn't a folder"));
    }
    let mounted = lib.ancestors().skip(1).find(|a| a.is_dir()).is_some_and(|a| a.parent().is_some());
    if !mounted {
        return Err(format!("libraryRoot `{shown}`: nothing of it is there; is its volume mounted?"));
    }
    std::fs::create_dir_all(lib).map_err(|e| format!("libraryRoot `{shown}` couldn't be made: {e}"))
}

/// What of the disc at `path`, its image or its folder's index, can't be
/// played, and why: told by its video. None when all of it can.
fn unplayable(path: &Path) -> Option<String> {
    let index = disc::folder(&path.to_string_lossy()).is_some();
    let looked = palantarr_probe::disc::disc(if index { path.parent()? } else { path });
    let found = looked.unwrap_or_else(|e| {
        tracing::warn!("{}: not read for whether it can be played: {e}", path.display());
        None
    })?;
    let what = if found.playable() { "part of this disc" } else { "this disc" };
    Some(format!("{what} can't be played: {}", found.unreadable()?))
}

/// A file to import, and where to: the place `template` says, as `ctx`
/// fills it in.
#[derive(Clone, Copy)]
pub struct Placing<'a> {
    pub shelves: Shelves<'a>,
    pub template: &'a str,
    pub ctx: &'a palantarr_file_ops::TemplateContext,
    pub from: &'a Path,
}

impl Placing<'_> {
    /// Puts the file in the library (made if missing) for `title`:
    /// hardlinked or else copied (moved, when it's in the library already);
    /// a disc's index with all of its folder ([`disc_at`]), and what else is
    /// the disc's beside it. What of a disc can't be played is said in
    /// `history`.
    /// What's at its place is recycled first; when it can't be, or it's
    /// another title's (`holder`, asked of the place, says whose), nothing
    /// is replaced. Why it wasn't placed is said in `history`. A
    /// destination out of the library is refused.
    pub async fn place<F, Fut>(&self, history: &History, title: &str, holder: F) -> Result<Placed, PluginError>
    where
        F: Fn(String) -> Fut,
        Fut: Future<Output = Result<Option<String>, PluginError>>,
    {
        Ok(self.place_with(history, title, &[], holder).await?.0)
    }

    /// [`Self::place`], and the files that go `with` it (what a disc's sheet
    /// names, more discs), in their order. Each keeps its own name, and
    /// where it is from the others, so what names another still finds it:
    /// all are in one folder, named as the file would be. The file itself is
    /// put there last.
    pub async fn place_with<F, Fut>(
        &self,
        history: &History,
        title: &str,
        with: &[PathBuf],
        holder: F,
    ) -> Result<(Placed, Vec<Placed>), PluginError>
    where
        F: Fn(String) -> Fut,
        Fut: Future<Output = Result<Option<String>, PluginError>>,
    {
        let placed = self.placed(with, holder).await;
        match &placed {
            Ok((own, _)) if disc::is_disc(&own.path) => {
                let at = Path::new(self.shelves.library_root).join(&own.path);
                if let Some(why) = off_runtime(move || unplayable(&at)).await? {
                    history.record_failure(title, format!("{}: {why}", own.path)).await;
                }
            }
            Ok(_) => {}
            Err(e) => {
                history.record_failure(title, format!("Couldn't import {}: {e}", self.from.display())).await;
            }
        }
        placed
    }

    async fn placed<F, Fut>(&self, with: &[PathBuf], holder: F) -> Result<(Placed, Vec<Placed>), PluginError>
    where
        F: Fn(String) -> Fut,
        Fut: Future<Output = Result<Option<String>, PluginError>>,
    {
        let rel = ops::render_template(self.template, self.ctx)
            .map_err(|e| PluginError::BadRequest(format!("invalid renameTemplate: {e}")))?;
        let places = match with {
            [] => vec![(self.from.to_path_buf(), disc_at(&rel, self.ctx.get("ext"), self.from).unwrap_or(rel))],
            with => together_at(&rel, self.ctx.get("ext"), self.from, with),
        };
        let root = PathBuf::from(self.shelves.library_root);
        for (_, rel) in &places {
            let (at, path) = (root.join(rel), slashed(rel));
            if off_runtime(move || at.exists()).await?
                && let Some(whose) = holder(path.clone()).await?
            {
                return Err(PluginError::BadRequest(format!(
                    "{path} is the file of {whose}, and is left as it is: have renameTemplate name them apart, or \
                     remove that one, then import this again"
                )));
            }
        }
        let bin = PathBuf::from(self.shelves.recycle_dir);
        // A copy can take minutes.
        off_runtime(move || {
            let (own, with) = places.split_first().expect("its own place, at least");
            let put = |(src, rel): &(PathBuf, PathBuf)| put(&root, &bin, src, rel);
            let with = with.iter().map(put).collect::<Result<_, _>>()?;
            Ok((put(own)?, with))
        })
        .await?
    }
}

impl Shelves<'_> {
    /// `src` put in the library beside its file `rel`, by its own name:
    /// what adds to a title there (an update). One by that file's name is
    /// refused.
    pub async fn place_beside(&self, rel: &str, src: &Path) -> Result<Placed, PluginError> {
        let name = src.file_name().ok_or_else(|| PluginError::BadRequest(format!("{} is no file", src.display())))?;
        let at = Path::new(rel).with_file_name(name);
        let path = slashed(&at);
        if path.eq_ignore_ascii_case(rel) {
            return Err(PluginError::BadRequest(format!(
                "{path} is there already: rename one, then import this again"
            )));
        }
        let (root, bin) = (PathBuf::from(self.library_root), PathBuf::from(self.recycle_dir));
        let src = src.to_path_buf();
        off_runtime(move || put(&root, &bin, &src, &at)).await?
    }
}

fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The folder for files kept together, when one would go to `rel` (its
/// extension `ext`): named as that file is, or the one the file would be in
/// if that's its name, whatever that tags it with (`Alpha (2026)`).
fn folder_at(rel: &Path, ext: Option<&str>) -> Option<PathBuf> {
    let file = rel.file_name()?.to_string_lossy();
    let name = ext.and_then(|e| file.strip_suffix(e)?.strip_suffix('.')).unwrap_or(&file);
    let within = rel.parent().unwrap_or(Path::new(""));
    let named = |folder: &str| folder.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with(" ("));
    let named = within.file_name().is_some_and(|n| named(&n.to_string_lossy()));
    Some(if named { within.to_path_buf() } else { within.join(name) })
}

/// Where `from` and the files `with` it go, each by its own name from the
/// nearest folder they're all in, when `from` alone would go to `rel`.
fn together_at(rel: &Path, ext: Option<&str>, from: &Path, with: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    let folder = folder_at(rel, ext).unwrap_or_default();
    let holds_all = |dir: &&Path| with.iter().all(|w| w.starts_with(dir));
    let shared = from.ancestors().skip(1).find(holds_all).unwrap_or(Path::new(""));
    let place = |src: &Path| (src.to_path_buf(), folder.join(src.strip_prefix(shared).unwrap_or(src)));
    std::iter::once(from).chain(with.iter().map(PathBuf::as_path)).map(place).collect()
}

/// Where the disc whose index is `from` goes, when a file would go to `rel`
/// (its extension `ext`): a folder named as that file is, or the one the
/// file would be in if that's its name, holding the disc's own. None when
/// `from` isn't a disc's index.
fn disc_at(rel: &Path, ext: Option<&str>, from: &Path) -> Option<PathBuf> {
    disc::folder(&from.to_string_lossy())?;
    let own = Path::new(from.parent()?.file_name()?).join(from.file_name()?);
    Some(folder_at(rel, ext)?.join(own))
}

/// [`Placing::place`]'s file work: `src` put at `rel` in the library at
/// `root`, its path told as the disk calls it: over one there in another
/// case, by that one's name.
fn put(root: &Path, bin: &Path, src: &Path, rel: &Path) -> Result<Placed, PluginError> {
    std::fs::create_dir_all(root).map_err(|e| PluginError::Upstream(format!("failed to create libraryRoot: {e}")))?;
    let dest =
        ops::safe_join(root, rel).map_err(|e| PluginError::BadRequest(format!("unsafe destination path: {e}")))?;
    let done = match disc::beside(&src.to_string_lossy()) {
        Some(beside) => ops::import_folder(root, src, &dest, beside, bin),
        None => ops::import_into(root, src, &dest, bin),
    };
    let done = done.map_err(|e| {
        let way_on = if matches!(e, ops::FileOpsError::NotRecycled { .. }) {
            "; see that recycleDir is a folder it can write to with room for it, then import this again"
        } else {
            ""
        };
        PluginError::Upstream(format!("{e}{way_on}"))
    })?;
    Ok(Placed {
        came_as: disc::file_name(src),
        path: slashed(&ops::as_listed(root, rel)),
        method: done.method,
        size_bytes: size_of(&dest),
        recycled: done.recycled.map(|p| palantarr_sdk::host_path(&p)),
    })
}

/// The one of `files` (each relative to the library at `library_root`,
/// with whose it is) that's the file at `path` there: whose.
pub async fn holder_of(
    library_root: &str,
    path: &str,
    files: Vec<(&str, String)>,
) -> Result<Option<String>, PluginError> {
    let wanted = path.to_lowercase();
    let named = files.into_iter().filter(|(file, _)| file.to_lowercase() == wanted);
    let named: Vec<(String, String)> = named.map(|(file, whose)| (file.to_owned(), whose)).collect();
    let (root, path) = (PathBuf::from(library_root), path.to_owned());
    off_runtime(move || {
        let mut named = named.into_iter();
        named.find(|(file, _)| ops::same_entry(&root.join(file), &root.join(&path))).map(|(_, whose)| whose)
    })
    .await
}

/// Why a scan leaves the file at `rel` (under `root`) alone, when it's
/// another copy of `title`, kept as `kept`: a different file, still there.
/// The title stays with the one it has.
pub async fn another_copy(
    root: &std::path::Path,
    rel: &str,
    title: &str,
    kept: Option<&str>,
) -> Result<Option<String>, PluginError> {
    let Some(kept) = kept.filter(|k| *k != rel) else { return Ok(None) };
    let at = root.join(kept);
    let there = off_runtime(move || at.is_file()).await?;
    Ok(there.then(|| format!("{rel}: another copy of {title}, kept as {kept}")))
}

/// `old` (in `library_root`) was replaced by `new`, an upgrade: recycled
/// into `recycle_dir`; one that can't be is said in `title`'s history.
pub(crate) async fn recycle_replaced(
    history: &History,
    title: &str,
    library_root: &str,
    recycle_dir: &str,
    old: &str,
    new: &str,
) {
    let (root, recycle) = (std::path::PathBuf::from(library_root), std::path::PathBuf::from(recycle_dir));
    let (replaced, new) = (old.to_owned(), new.to_owned());
    let recycled = move || match disc::folder(&replaced).zip(disc::beside(&replaced)) {
        Some((folder, beside)) if replaced != new && root.join(&replaced).is_file() => {
            palantarr_file_ops::recycle_folder(&root, &root.join(folder), beside, &recycle).map(Some)
        }
        _ => palantarr_file_ops::recycle_replaced(&root, &replaced, &new, &recycle),
    };
    let failed = match off_runtime(recycled).await {
        Ok(Ok(_)) => None,
        Ok(Err(e)) => Some(e.to_string()),
        Err(e) => Some(e.to_string()),
    };
    if let Some(e) = failed {
        history.record_failure(title, format!("Couldn't recycle the replaced {old}: {e}")).await;
    }
}

/// The files under `root` (`depth` folders down) that `wanted` takes, for a
/// scan, read on a blocking thread: each folder that couldn't be read, or
/// that's a disc's without the index `wanted` takes it by, is one of its
/// `failures`, with why.
pub async fn files_in(
    root: &std::path::Path,
    depth: usize,
    wanted: impl Fn(&std::path::Path) -> bool + Send + 'static,
    failures: &mut Vec<String>,
) -> Vec<std::path::PathBuf> {
    let at = root.to_path_buf();
    let listed = off_runtime(move || {
        let listed = palantarr_file_ops::listed_under(&at, depth);
        let mut unread: Vec<_> = listed.unreadable.iter().map(|(dir, e)| format!("{}: {e}", dir.display())).collect();
        unread.extend(without_index(&listed.files, &wanted));
        (listed.files.into_iter().filter(|p| wanted(p)).collect(), unread)
    })
    .await;
    match listed {
        Ok((files, unread)) => {
            failures.extend(unread);
            files
        }
        Err(e) => {
            failures.push(format!("{}: {e}", root.display()));
            vec![]
        }
    }
}

/// Each disc's folder among `files` that isn't kept, for want of the index
/// `wanted` would take it by.
fn without_index(files: &[PathBuf], wanted: impl Fn(&Path) -> bool) -> Vec<String> {
    let said = |index: &PathBuf| {
        let (folder, name) = (index.parent()?.display(), index.file_name()?.to_string_lossy());
        Some(format!("{folder}: a disc without its {name}, which it's opened by: it isn't whole, and is left out"))
    };
    disc::missing_indexes(files).iter().filter(|index| wanted(index)).filter_map(said).collect()
}

/// How many bytes the library's file at `path` is, all of a disc's folder
/// for its index; none when it isn't there, or can't be read ([`found`]).
pub fn size_of(path: &Path) -> Option<u64> {
    found(path, bytes_of(path))
}

/// [`size_of`], or why it can't be read.
fn bytes_of(path: &Path) -> std::io::Result<u64> {
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len());
    let Some(folder) = path.parent().filter(|_| disc::folder(&path.to_string_lossy()).is_some()) else {
        return size(path);
    };
    let listed = palantarr_file_ops::listed_under(folder, usize::MAX);
    match listed.unreadable.into_iter().next() {
        Some((_, why)) => Err(why),
        None => listed.files.iter().map(|f| size(f)).sum(),
    }
}

/// What was `read` of the file at `path`; none for one that isn't there, or
/// that can't be read, which is logged.
pub(crate) fn found<T>(path: &Path, read: std::io::Result<T>) -> Option<T> {
    match read {
        Ok(read) => Some(read),
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                palantarr_sdk::log::warn!(path = path.display(), error = e; "a file can't be looked at");
            }
            None
        }
    }
}

/// [`size_of`], read on a blocking thread.
pub async fn sized(path: &Path) -> Option<u64> {
    let path = path.to_path_buf();
    off_runtime(move || size_of(&path)).await.ok().flatten()
}

/// The files a finished download at `path` brought that `wanted` takes,
/// read on a blocking thread: the file itself, or those in its folder,
/// samples left out unless they're all there is. A folder of it that
/// couldn't be read is an error: what could be may not be all it brought.
/// So is one with nothing but a disc without its index.
pub async fn downloaded(
    path: &std::path::Path,
    wanted: impl Fn(&std::path::Path) -> bool + Send + 'static,
) -> Result<Vec<std::path::PathBuf>, PluginError> {
    let path = path.to_path_buf();
    off_runtime(move || downloaded_now(&path, wanted)).await?
}

/// [`downloaded`], on the thread it's called on.
fn downloaded_now(
    path: &std::path::Path,
    wanted: impl Fn(&std::path::Path) -> bool,
) -> Result<Vec<std::path::PathBuf>, PluginError> {
    if path.is_file() {
        return Ok(if wanted(path) { vec![path.to_path_buf()] } else { vec![] });
    }
    let listed = palantarr_file_ops::listed_under(path, 4);
    if !listed.unreadable.is_empty() {
        let unread: Vec<_> = listed.unreadable.iter().map(|(dir, e)| format!("{}: {e}", dir.display())).collect();
        return Err(PluginError::Upstream(format!("couldn't read the download: {}", unread.join("; "))));
    }
    let cut = without_index(&listed.files, &wanted);
    let all = listed.files.into_iter().filter(|p| wanted(p)).collect();
    let all = without_extras(path.parent().unwrap_or(path), all, |kind| kind == ExtraKind::Sample);
    if all.is_empty() && !cut.is_empty() {
        return Err(PluginError::Upstream(cut.join("; ")));
    }
    let sample = |p: &std::path::Path| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().contains("sample"))
    };
    let real: Vec<_> = all.iter().filter(|p| !sample(p)).cloned().collect();
    Ok(if real.is_empty() { all } else { real })
}

/// Where finished download `d` landed, as this plugin sees it; none, if
/// its client didn't say.
pub fn download_path(d: &palantarr_sdk::Download) -> Option<std::path::PathBuf> {
    d.path.as_deref().map(str::trim).filter(|p| !p.is_empty()).map(palantarr_sdk::local_path)
}

/// The one file a finished download at `path` brought for a title: the
/// largest `wanted` takes ([`downloaded`]), its extras aside, a disc's index as large as its
/// folder, read on a blocking thread.
pub async fn downloaded_one(
    path: &std::path::Path,
    wanted: impl Fn(&std::path::Path) -> bool + Send + 'static,
) -> Result<Option<std::path::PathBuf>, PluginError> {
    let path = path.to_path_buf();
    off_runtime(move || {
        let files = downloaded_now(&path, wanted)?;
        largest(without_extras(path.parent().unwrap_or(&path), files, |_| true))
    })
    .await?
}

/// The largest of `files`: an error when one's size can't be read, as it may
/// be that one.
fn largest(files: Vec<PathBuf>) -> Result<Option<PathBuf>, PluginError> {
    let mut largest: Option<(u64, PathBuf)> = None;
    for file in files {
        let size = bytes_of(&file).map_err(|e| PluginError::Upstream(format!("{}: {e}", file.display())))?;
        if largest.as_ref().is_none_or(|(most, _)| size >= *most) {
            largest = Some((size, file));
        }
    }
    Ok(largest.map(|(_, file)| file))
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::TempDir;

    use super::*;

    #[test]
    fn the_largest_is_never_told_without_every_files_size() {
        let tmp = TempDir::new("largest");
        let (small, large) = (tmp.path().join("small"), tmp.path().join("large"));
        std::fs::write(&small, b"a").unwrap();
        std::fs::write(&large, b"a film").unwrap();
        assert_eq!(largest(vec![large.clone(), small.clone()]).unwrap(), Some(large));
        let said = largest(vec![small, tmp.path().join("moved away")]).unwrap_err().to_string();
        assert!(said.contains("moved away"), "{said}");
    }
}
