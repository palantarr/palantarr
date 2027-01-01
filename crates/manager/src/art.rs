//! A title's art, kept beside its files so media servers and palantarr
//! read one copy: found there ([`found`]), written there once and never
//! over what's there ([`put`]): brought with its download ([`carry`]) or
//! fetched from the artwork sources ([`fetch`]), both as its file is
//! imported ([`Arrival::settled`]), a title only scanned asked for after a
//! scan ([`coverless`](crate::coverless)), and streamed from there
//! through the manager's own `GET /v1/images` ([`reference`], [`served`]).
//! Which names a media type's art goes by, and where it comes from, is
//! its manager's.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use palantarr_sdk::runtime::{ImageResponse, PluginError};
use palantarr_sdk::{ArtworkLookup, ArtworkMatch, ArtworkResolveRequest, ArtworkRole, BrokerRequest, service};
use palantarr_sdk::{FromPlugin, ItemRef};

use crate::taken::{self, Taken};

/// What a manager's image references start with: a file's path after it.
const PREFIX: &str = "art/";
/// Extensions an image beside a title may have, in the order they're looked for.
pub const EXTENSIONS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];
/// The most of an image read.
const IMAGE_MAX: u64 = 32 * 1024 * 1024;

/// What [`put`] did: wrote the image there, or kept the one already there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Put {
    Written(PathBuf),
    Kept(PathBuf),
}

impl Put {
    /// Where the image is.
    pub fn path(&self) -> &Path {
        match self {
            Put::Written(p) | Put::Kept(p) => p,
        }
    }
}

/// An image's extension and content type, by its first bytes: JPEG, PNG,
/// WebP, GIF or BMP; none for anything else.
pub fn image_type(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some(("jpg", "image/jpeg")),
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => Some(("png", "image/png")),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(("webp", "image/webp")),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some(("gif", "image/gif")),
        // Its size, then four reserved bytes, all zero.
        [b'B', b'M', _, _, _, _, 0, 0, 0, 0, ..] => Some(("bmp", "image/bmp")),
        _ => None,
    }
}

/// The first of `names` that's an image in `dir`, as `<name>.<extension>`
/// ([`EXTENSIONS`]), case aside: a name before an extension.
pub fn found(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    found_but(dir, names, None)
}

/// [`found`], the picture `but` aside.
fn found_but(dir: &Path, names: &[&str], but: Option<&Path>) -> Option<PathBuf> {
    let there: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .inspect_err(|e| {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(dir = %dir.display(), error = %e, "the art beside a title can't be looked for");
            }
        })
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| (e.file_name().to_string_lossy().to_lowercase(), e.path()))
        .filter(|(_, path)| Some(path.as_path()) != but)
        .collect();
    names
        .iter()
        .find_map(|name| {
            let name = name.to_lowercase();
            EXTENSIONS.iter().find_map(|ext| there.iter().find(|(n, _)| *n == format!("{name}.{ext}")).map(|(_, p)| p))
        })
        .cloned()
}

/// Art in a role that [`fetch`] writes in a folder: by `name`, unless it's
/// there by any of `there` already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub role: ArtworkRole,
    pub name: String,
    pub there: Vec<String>,
}

/// What a media type's art beside a file is named, first to last: its
/// own (`<its stem>-<name>`, or its stem alone for a name of `""`), then,
/// for a file in a folder of its own, the folder's: none when its files
/// share folders. Art written is named by the first of each.
#[derive(Clone, Copy, Debug)]
pub struct Names {
    pub own: &'static [&'static str],
    pub folder: &'static [&'static str],
}

impl Names {
    /// Where art of these names for library file `placed` is written: its
    /// folder (relative to the library), and its name there, the first of
    /// its own when it's loose in the library or files share folders, else
    /// the first of its folder's. None when there's no such name.
    pub fn written(&self, placed: &str) -> Option<(String, String)> {
        let placed = seat(placed);
        let dir = placed.rsplit_once('/').map_or("", |(dir, _)| dir);
        let (own, folder) = self.of(placed);
        let name = if dir.is_empty() || folder.is_empty() {
            own.first().cloned()
        } else {
            folder.first().map(|n| (*n).to_owned())
        };
        Some((dir.to_owned(), name?))
    }

    /// Art of these names in `role` for library file `placed`, and the
    /// folder it's in ([`Self::written`]): there by any of them
    /// ([`beside`]'s), written by the first.
    pub fn wanted(&self, role: ArtworkRole, placed: &str) -> Option<(String, Wanted)> {
        let placed = seat(placed);
        let (dir, name) = self.written(placed)?;
        let (own, folder) = self.of(placed);
        let folder = if dir.is_empty() { &[][..] } else { folder };
        let there = own.into_iter().chain(folder.iter().map(|n| (*n).to_owned())).collect();
        Some((dir, Wanted { role, name, there }))
    }

    /// The names, first to last, for library file `rel`'s art.
    fn of(&self, rel: &str) -> (Vec<String>, &'static [&'static str]) {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let own = |n: &&str| if n.is_empty() { stem.to_owned() } else { format!("{stem}-{n}") };
        (self.own.iter().map(own).collect(), self.folder)
    }
}

/// What art is beside for the file at `path`: itself, or for a disc's index
/// the disc's folder, which holds only what's on the disc.
fn seat(path: &str) -> &str {
    palantarr_titles::disc::folder(path).unwrap_or(path)
}

/// The art beside library file `rel` (relative to `library_root`), as
/// `names` names it; in the library's own folder, only the file's own.
/// Relative to the library.
pub fn beside(library_root: &str, rel: &str, names: &Names) -> Option<String> {
    let rel = seat(rel);
    let dir = rel.rsplit_once('/').map_or("", |(dir, _)| dir);
    let (own, folder) = names.of(rel);
    let own: Vec<&str> = own.iter().map(String::as_str).collect();
    in_folder(library_root, dir, &own).or_else(|| (!dir.is_empty()).then(|| in_folder(library_root, dir, folder))?)
}

/// Brings the art a download came with, beside its file `src` as `names`
/// names it (only its own when it's loose in `downloads_root`), beside
/// the library file it was placed as (`placed`, relative to
/// `library_root`): named by the first of `names`, and never over art
/// already there but `ours`, taken from a file. What was done; none when it
/// came with none.
pub fn carry(
    src: &Path,
    downloads_root: &str,
    library_root: &str,
    placed: &str,
    names: &Names,
    ours: Option<&Taken>,
) -> Result<Option<Put>, PluginError> {
    let src = src.to_string_lossy();
    let src = Path::new(seat(&src));
    let Some(from) = src.parent() else { return Ok(None) };
    let loose = palantarr_sdk::local_path(downloads_root) == from;
    let (own, folder) = names.of(&src.file_name().map(|n| n.to_string_lossy()).unwrap_or_default());
    let mut looked: Vec<&str> = own.iter().map(String::as_str).collect();
    if !loose {
        looked.extend(folder);
    }
    let Some(art) = found(from, &looked) else { return Ok(None) };
    let bytes = std::fs::read(&art).map_err(|e| PluginError::Upstream(format!("{}: {e}", art.display())))?;
    let Some((dir, name)) = names.written(placed) else { return Ok(None) };
    put_over(library_root, &library_folder(library_root, &dir)?, &name, &bytes, ours).map(Some)
}

/// What [`Arrival::settled`] left beside the file: its cover, and any
/// problem bringing the one its download came with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settled {
    pub art: Option<String>,
    pub problem: Option<String>,
}

/// A title's file just imported, for its art to be settled beside it.
#[derive(Clone, Copy)]
pub struct Arrival<'a> {
    pub media_type: &'a str,
    /// What the artwork sources are asked by: the title's, and its release's.
    pub external_ids: &'a BTreeMap<String, String>,
    /// The download's file, and the folder downloads finish in.
    pub src: &'a Path,
    pub downloads_root: &'a str,
    /// Where it was placed, relative to the library.
    pub library_root: &'a str,
    pub placed: &'a str,
}

impl Arrival<'_> {
    /// The cover beside the file: the one there already, unless a source
    /// took it from the title's file, else the one its download came with
    /// ([`carry`]), else, with its backdrop, the artwork sources' made for
    /// it ([`fetch`]). Relative to the library; none when there's none. A cover that couldn't be brought is returned in
    /// [`Settled::problem`].
    pub async fn settled(&self, cover: &'static Names, backdrop: &'static Names) -> Settled {
        let (src, downloads) = (self.src.to_owned(), self.downloads_root.to_owned());
        let (library, placed) = (self.library_root.to_owned(), self.placed.to_owned());
        let taken = taken::all().await;
        let carried = crate::off_runtime(move || {
            let there = beside(&library, &placed, cover);
            let ours = there.as_deref().and_then(|there| taken::of(&taken, &library, there));
            if there.is_none() || ours.is_some() {
                carry(&src, &downloads, &library, &placed, cover, ours)?;
            }
            Ok::<_, PluginError>(())
        });
        let problem =
            carried.await.and_then(|done| done).err().map(|e| format!("Couldn't bring the cover it came with: {e}"));
        let wanted = [(ArtworkRole::Cover, cover), (ArtworkRole::Backdrop, backdrop)]
            .into_iter()
            .filter_map(|(role, names)| names.wanted(role, self.placed));
        let (dirs, wanted): (Vec<String>, Vec<Wanted>) = wanted.unzip();
        if let Some(dir) = dirs.first() {
            fetch(&Titled::by_ids(self.media_type, self.external_ids), self.library_root, dir, &wanted).await;
        }
        let (library, placed) = (self.library_root.to_owned(), self.placed.to_owned());
        let art = crate::off_runtime(move || beside(&library, &placed, cover)).await.unwrap_or_else(|e| {
            tracing::warn!(file = %self.placed, error = %e, "what cover is beside it wasn't read");
            None
        });
        Settled { art, problem }
    }
}

/// A title its art is asked for: by its ids and, where it's named, from
/// its files.
#[derive(Clone, Debug)]
pub struct Titled<'a> {
    pub media_type: &'a str,
    pub external_ids: &'a BTreeMap<String, String>,
    /// Itself, as its manager lists it with its file: a source may take
    /// art from that. None while it isn't listed so yet.
    pub item: Option<FromPlugin<ItemRef>>,
    /// What its files open as.
    pub asset_types: Vec<String>,
}

impl<'a> Titled<'a> {
    /// One its manager doesn't list with its file yet, as it's imported:
    /// by its ids alone.
    pub fn by_ids(media_type: &'a str, external_ids: &'a BTreeMap<String, String>) -> Self {
        Titled { media_type, external_ids, item: None, asset_types: vec![] }
    }
}

/// Whether art a source takes from the title's own file will do, where none
/// made for it is had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FromFile {
    /// Only art made for the title.
    Never,
    /// Where no source that may have had some made for it failed.
    UnlessFailed,
    /// Better than none.
    Always,
}

/// What came of asking the artwork sources for a title's art.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sought {
    /// What was written.
    pub written: Vec<Put>,
    /// Those there now that were taken from the title's file.
    pub taken: Vec<Taken>,
    /// What a source had and couldn't be read or written, and why.
    pub problems: Vec<String>,
    /// Whether a source didn't answer, or what it had couldn't be read: it
    /// may, asked again.
    pub failed: bool,
}

/// [`seek`] of art made for `title`, what fails logged and the rest going
/// on: what was written.
pub async fn fetch(title: &Titled<'_>, library_root: &str, dir: &str, wanted: &[Wanted]) -> Vec<Put> {
    let place = Place { library_root, dir, taken: &taken::all().await };
    let sought = seek(title, &place, wanted, FromFile::Never).await.unwrap_or_else(|e| {
        tracing::warn!(%dir, error = %e, "art not fetched");
        Sought::default()
    });
    for problem in &sought.problems {
        tracing::warn!(%dir, "art not fetched: {problem}");
    }
    sought.written
}

/// Where a title's art goes.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub library_root: &'a str,
    /// Relative to it.
    pub dir: &'a str,
    /// The library's covers taken from files.
    pub taken: &'a [Taken],
}

/// Art a title lacks: its role, the name it's written by, and the one taken
/// from its file that's there meanwhile.
struct Lack {
    role: ArtworkRole,
    name: String,
    ours: Option<Taken>,
}

impl Place<'_> {
    /// Those of `wanted` not there ([`found`]), or taken from the title's
    /// file; one that is and has someone's own beside it gives way to that.
    async fn lacks(&self, to: &Path, wanted: &[Wanted]) -> Result<Vec<Lack>, PluginError> {
        let (to, wanted) = (to.to_owned(), wanted.to_vec());
        let (root, dir, taken) = (self.library_root.to_owned(), self.dir.to_owned(), self.taken.to_vec());
        let lack = move |w: Wanted| {
            let names: Vec<&str> = w.there.iter().map(String::as_str).collect();
            let Some(there) = found(&to, &names) else { return Some(Lack { role: w.role, name: w.name, ours: None }) };
            let ours = taken::of(&taken, &root, &in_dir(&dir, &there)?)?;
            if found_but(&to, &names, Some(&there)).is_some() {
                ours.give_way(&root);
                return None;
            }
            Some(Lack { role: w.role, name: w.name, ours: Some(ours.clone()) })
        };
        crate::off_runtime(move || wanted.into_iter().filter_map(lack).collect()).await
    }
}

/// Fetches `title`'s art from the artwork sources, in their order, into
/// `place`: each of `wanted` it lacks, from the first source with art in its
/// role (`artwork`, through the server) made for it, else, where `from_file`
/// lets it and there's none yet, one that takes it from the title's own
/// file; read from that source's images
/// ([`Host::plugin_image`](palantarr_sdk::runtime::Host::plugin_image)).
/// Written by [`put`], never over what's there but one taken from the file.
/// A title with no ids that names no item isn't asked for. An error when
/// none could be asked.
pub async fn seek(
    title: &Titled<'_>,
    place: &Place<'_>,
    wanted: &[Wanted],
    from_file: FromFile,
) -> Result<Sought, PluginError> {
    let Some(host) = palantarr_sdk::runtime::host() else { return Ok(Sought::default()) };
    let to = library_folder(place.library_root, place.dir)?;
    let lacks = place.lacks(&to, wanted).await?;
    let mut sought = Sought::default();
    if lacks.is_empty() || (title.external_ids.is_empty() && title.item.is_none()) {
        sought.taken = lacks.into_iter().filter_map(|l| l.ours).collect();
        return Ok(sought);
    }
    let sources = Sources::asked(&host, title, lacks.iter().map(|l| l.role).collect()).await?;
    sought.failed = sources.failed;
    for lack in lacks {
        let (name, ours) = (lack.name, lack.ours);
        // Made for it may be had yet, by its ids.
        let mut may_be = sources.may_have_had && !title.external_ids.is_empty();
        let mut left = ours.clone();
        for (plugin, reference, is_from_file) in sources.of(lack.role) {
            let will_do = match from_file {
                FromFile::Never => false,
                FromFile::UnlessFailed => !may_be,
                FromFile::Always => true,
            };
            // Those from files are last.
            if is_from_file && (ours.is_some() || !will_do) {
                break;
            }
            let read = host.plugin_image(plugin, reference, Some(title.media_type)).await.map_err(|e| e.to_string());
            let read = read.and_then(|i| image_type(&i.bytes).map(|_| i.bytes).ok_or_else(|| "not an image".into()));
            let bytes = match read {
                Ok(bytes) => bytes,
                Err(why) => {
                    sought.failed = true;
                    may_be |= !title.external_ids.is_empty();
                    sought.problems.push(format!("{plugin}'s {:?} couldn't be read: {why}", lack.role));
                    continue;
                }
            };
            let (root, dir) = (place.library_root.to_owned(), place.dir.to_owned());
            let (to, name, over) = (to.clone(), name.clone(), ours.clone());
            let put = move || {
                let put = put_over(&root, &to, &name, &bytes, over.as_ref())?;
                let taken = is_from_file.then(|| Taken::written(&dir, put.path(), &bytes)).flatten();
                Ok::<_, PluginError>((put, taken))
            };
            match crate::off_runtime(put).await.and_then(|put| put) {
                Ok((put @ Put::Written(_), taken)) => {
                    left = taken;
                    sought.written.push(put);
                }
                Ok((Put::Kept(_), _)) => left = None,
                Err(e) => sought.problems.push(format!("{plugin}'s {:?} couldn't be written: {e}", lack.role)),
            }
            break;
        }
        sought.taken.extend(left);
    }
    Ok(sought)
}

/// The artwork sources, as they answered for a title.
struct Sources {
    /// Each, with its art, those whose art is made for the title first.
    matched: Vec<(String, ArtworkMatch)>,
    /// Whether one failed, for the title or altogether.
    failed: bool,
    /// Whether one that did may have had art made for it.
    may_have_had: bool,
}

impl Sources {
    /// Asks them for art of `title` in `roles`. An error when none could be.
    async fn asked(
        host: &palantarr_sdk::runtime::Host,
        title: &Titled<'_>,
        roles: Vec<ArtworkRole>,
    ) -> Result<Self, PluginError> {
        let lookup = ArtworkLookup {
            media_type: title.media_type.to_owned(),
            external_ids: title.external_ids.clone(),
            roles,
            item: title.item.clone(),
            asset_types: title.asset_types.clone(),
        };
        let req = BrokerRequest::new(service::ARTWORK)
            .media_type(title.media_type)
            .payload(serde_json::to_value(ArtworkResolveRequest { items: vec![lookup] }).unwrap_or_default());
        let answered = host
            .call_capability(&req)
            .await
            .map_err(|e| PluginError::Upstream(format!("no artwork sources asked: {e}")))?;
        let mut sources = Sources { matched: vec![], failed: false, may_have_had: false };
        let mut failed = |plugin: &str, why: &str, from_file: bool| {
            tracing::warn!(%plugin, error = %why, "an artwork source failed");
            sources.failed = true;
            sources.may_have_had |= !from_file;
        };
        for f in &answered.failures {
            failed(&f.plugin, &f.error, false);
        }
        let mut matched = vec![];
        for a in answered.answers {
            match serde_json::from_value::<Vec<ArtworkMatch>>(a.payload) {
                Ok(matches) => {
                    let Some(m) = matches.into_iter().next() else { continue };
                    if let Some(why) = &m.error {
                        failed(&a.plugin, why, m.from_file);
                    }
                    matched.push((a.plugin, m));
                }
                Err(e) => failed(&a.plugin, &format!("its answer is not artwork: {e}"), false),
            }
        }
        // Stable: the sources' order stands within each.
        matched.sort_by_key(|(_, m)| m.from_file);
        sources.matched = matched;
        Ok(sources)
    }

    /// Each with art in `role` of its own, not a link elsewhere, in order:
    /// its plugin, its image reference, and whether it's from a file.
    fn of(&self, role: ArtworkRole) -> impl Iterator<Item = (&str, &str, bool)> {
        self.matched.iter().filter_map(move |(plugin, m)| {
            Some((plugin.as_str(), palantarr_sdk::parse_image_ref(m.roles.get(&role)?)?, m.from_file))
        })
    }
}

/// Library folder `dir` (relative to `library_root`), refused out of it.
pub(crate) fn library_folder(library_root: &str, dir: &str) -> Result<PathBuf, PluginError> {
    let root = palantarr_sdk::local_path(library_root);
    palantarr_file_ops::safe_join(&root, Path::new(dir)).map_err(|e| PluginError::BadRequest(e.to_string()))
}

/// The first of `names` that's an image in library folder `dir` ([`found`]),
/// relative to `library_root`.
pub fn in_folder(library_root: &str, dir: &str, names: &[&str]) -> Option<String> {
    let root = palantarr_sdk::local_path(library_root);
    let at = palantarr_file_ops::safe_join(&root, Path::new(dir)).ok()?;
    in_dir(dir, &found(&at, names)?)
}

/// The file at `path`, in library folder `dir`, relative to the library.
pub(crate) fn in_dir(dir: &str, path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    let dir = dir.trim_matches('/');
    Some(if dir.is_empty() { name.into_owned() } else { format!("{dir}/{name}") })
}

/// Whether library folder `dir` has more than one picture `wanted` is there
/// by.
pub(crate) fn several(library_root: &str, dir: &str, wanted: &Wanted) -> bool {
    let names: Vec<&str> = wanted.there.iter().map(String::as_str).collect();
    let Ok(to) = library_folder(library_root, dir) else { return false };
    found(&to, &names).is_some_and(|there| found_but(&to, &names, Some(&there)).is_some())
}

/// Writes image `bytes` in `dir` as `name` with its type's extension
/// ([`image_type`]), staged and renamed into place, unless an image of that
/// name is there ([`found`]): someone's own, kept. Refused when `bytes`
/// aren't an image.
pub fn put(dir: &Path, name: &str, bytes: &[u8]) -> Result<Put, PluginError> {
    put_but(dir, name, bytes, None)
}

/// [`put`], in place of `ours` where there's one ([`Taken::replaced`]).
fn put_over(
    library_root: &str,
    dir: &Path,
    name: &str,
    bytes: &[u8],
    ours: Option<&Taken>,
) -> Result<Put, PluginError> {
    match ours {
        Some(ours) => ours.replaced(library_root, dir, name, bytes),
        None => put(dir, name, bytes),
    }
}

/// [`put`], written over the picture `over` if it's the one of that name.
pub(crate) fn put_but(dir: &Path, name: &str, bytes: &[u8], over: Option<&Path>) -> Result<Put, PluginError> {
    if let Some(kept) = found_but(dir, &[name], over) {
        return Ok(Put::Kept(kept));
    }
    let (ext, _) = image_type(bytes).ok_or_else(|| PluginError::BadRequest(format!("{name}: not an image")))?;
    let to = dir.join(format!("{name}.{ext}"));
    match palantarr_file_ops::atomic_write(&to, bytes, over == Some(to.as_path())) {
        Ok(()) => Ok(Put::Written(to)),
        Err(palantarr_file_ops::FileOpsError::AlreadyExists { path }) => Ok(Put::Kept(path)),
        Err(e) => Err(PluginError::Upstream(e.to_string())),
    }
}

/// The image reference for the art at `rel` (relative to the library,
/// `/`-separated): an image, or a file holding its own cover (a comic's
/// archive), streamed by [`served`].
pub fn reference(rel: &str) -> String {
    palantarr_sdk::image_ref(format!("{PREFIX}{}", rel.trim_start_matches('/')))
}

/// The art at `path`, relative to `library_root`, when it's under it.
pub fn relative(library_root: &str, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(palantarr_sdk::local_path(library_root)).ok()?;
    Some(rel.to_string_lossy().replace('\\', "/"))
}

/// `GET /v1/images/{reference}` for a manager keeping its titles under
/// `library_root`: the file a [`reference`] names, an image as it is, or
/// a comic archive's cover ([`palantarr_probe::cover`]). None for another
/// reference, a file not there, or one that's neither; refused for a path
/// out of the library.
pub async fn served(library_root: &str, reference: &str) -> Result<Option<ImageResponse>, PluginError> {
    let Some(rel) = reference.strip_prefix(PREFIX) else { return Ok(None) };
    let root = palantarr_sdk::local_path(library_root);
    let path = palantarr_file_ops::safe_join(&root, Path::new(rel))
        .map_err(|e| PluginError::BadRequest(format!("image {reference}: {e}")))?;
    palantarr_sdk::runtime::blocking(move || image_at(&path)).await.map_err(PluginError::upstream)?
}

/// The image at `path`, or the cover of the archive there; tagged by its
/// size and when it changed.
fn image_at(path: &Path) -> Result<Option<ImageResponse>, PluginError> {
    let Ok(meta) = std::fs::metadata(path) else { return Ok(None) };
    if !meta.is_file() {
        return Ok(None);
    }
    let read = |e: std::io::Error| PluginError::Upstream(format!("{}: {e}", path.display()));
    let mut f = std::fs::File::open(path).map_err(read)?;
    let mut bytes = Vec::new();
    f.by_ref().take(16).read_to_end(&mut bytes).map_err(read)?;
    if image_type(&bytes).is_some() {
        f.take(IMAGE_MAX).read_to_end(&mut bytes).map_err(read)?;
    } else {
        bytes = match palantarr_probe::cover(path).map_err(read)? {
            Some(cover) => cover,
            None => return Ok(None),
        };
    }
    let Some((_, content_type)) = image_type(&bytes) else { return Ok(None) };
    let changed = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    let etag = format!("\"{:x}-{:x}\"", meta.len(), changed.map_or(0, |d| d.as_secs()));
    Ok(Some(ImageResponse {
        cache_control: Some("private, max-age=3600".into()),
        etag: Some(etag),
        ..ImageResponse::new(content_type, bytes)
    }))
}
