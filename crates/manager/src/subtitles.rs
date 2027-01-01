//! A video's subtitles: the tracks its headers list ([`tracks`]), and the
//! sidecar files named after it (`Film (2001).en.forced.srt`), found
//! beside it ([`beside`]), brought with it on import ([`placed`]), their
//! language as their names say ([`language`]).

use std::path::{Path, PathBuf};

use palantarr_file_ops::{ImportMethod, import_into, safe_join, same_entry};
use palantarr_sdk::{Item, ItemFile};

use crate::files::recycle_now;
use crate::{History, Placed, Shelves};

/// The extensions of a subtitle sidecar: SubRip, WebVTT, (Advanced)
/// SubStation, VobSub's two and a Blu-ray's PGS.
pub const EXTENSIONS: [&str; 7] = ["srt", "vtt", "ass", "ssa", "sub", "idx", "sup"];
/// What a sidecar's name may say of it besides its language.
const FLAGS: [&str; 6] = ["forced", "sdh", "hi", "cc", "default", "full"];

/// The languages of the subtitle tracks `probe` read, each once, in their
/// order; a track of none left out.
pub fn tracks(probe: &palantarr_probe::Probe) -> Vec<String> {
    let mut languages: Vec<String> = vec![];
    let subtitles = probe.streams.iter().filter(|s| s.kind == palantarr_probe::Kind::Subtitle);
    for language in subtitles.filter_map(|s| s.language.as_deref()) {
        if !languages.iter().any(|l| l == language) {
            languages.push(language.to_owned());
        }
    }
    languages
}

/// What a sidecar's file `name` adds to `video`'s stem (either a file
/// name or a path): its tags and extension (`.en.forced.srt`); none when
/// it isn't a subtitle named after it, case aside.
fn tail<'a>(video: &str, name: &'a str) -> Option<&'a str> {
    let (video, name) = (file_name(video), file_name(name));
    let stem = video.rsplit_once('.').map_or(video, |(stem, _)| stem);
    let head = name.get(..stem.len()).filter(|head| head.eq_ignore_ascii_case(stem))?;
    let tail = &name[head.len()..];
    let ext = tail.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase());
    (tail.starts_with('.') && ext.is_some_and(|ext| EXTENSIONS.contains(&ext.as_str()))).then_some(tail)
}

/// Whether file `name` is a subtitle sidecar of `video`'s: named after it
/// ([`tail`]).
pub fn is_sidecar(video: &str, name: &str) -> bool {
    tail(video, name).is_some()
}

/// The language `video`'s sidecar `name` is in, as its name says it
/// (`en` of `.en.forced.srt`, `pt-br`), lowercase; none when it says none.
pub fn language(video: &str, name: &str) -> Option<String> {
    let (tags, _) = tail(video, name)?.rsplit_once('.')?;
    let language = |t: &&str| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphabetic() || c == '-');
    tags.split('.')
        .map(str::to_ascii_lowercase)
        .filter(|t| !FLAGS.contains(&t.as_str()))
        .find(|t| language(&t.as_str()))
}

/// The sidecars beside library file `rel` (relative to `library_root`,
/// `/`-separated), relative to the library, by name. A folder that can't
/// be read has none, logged.
pub fn beside(library_root: &str, rel: &str) -> Vec<String> {
    let dir = rel.rsplit_once('/').map_or("", |(dir, _)| dir);
    let at = Path::new(library_root).join(dir);
    let mut found: Vec<String> = sidecars_of(&at, rel)
        .into_iter()
        .map(|(name, _)| if dir.is_empty() { name } else { format!("{dir}/{name}") })
        .collect();
    found.sort();
    found
}

/// A title's file, `placed` in the library from `src`, in place of
/// `replaced`: the sidecars beside `src` brought beside it, named after
/// it, what's there by that name recycled first; then those of `replaced`
/// none took the place of recycled, as it is, unless `replaced` is the
/// file placed, there already. Each that couldn't be is said in `title`'s
/// history. The sidecars beside it now ([`beside`]).
pub async fn placed(
    history: &History,
    title: &str,
    shelves: Shelves<'_>,
    src: &Path,
    placed: &Placed,
    replaced: Option<&str>,
) -> Vec<String> {
    let replaced = replaced.filter(|r| placed.method != ImportMethod::InPlace || *r != placed.path);
    let (root, bin) = (shelves.library_root.to_owned(), shelves.recycle_dir.to_owned());
    let (src, at, replaced) = (src.to_path_buf(), placed.path.clone(), replaced.map(str::to_owned));
    let done = palantarr_sdk::runtime::blocking(move || {
        let old = replaced.as_deref().map(|r| beside(&root, r)).unwrap_or_default();
        let (brought, mut failed) = carry(&root, &bin, &src, &at);
        // Of one file by two spellings, on a filesystem that ignores case.
        let same = |a: &str, b: &str| same_entry(&Path::new(&root).join(a), &Path::new(&root).join(b));
        let left: Vec<String> = old.into_iter().filter(|o| !brought.iter().any(|b| same(o, b))).collect();
        if let Err(e) = recycle_now(&root, &bin, &left) {
            failed.push(e.to_string());
        }
        (beside(&root, &at), failed)
    })
    .await;
    let (now, failed) = done.unwrap_or_else(|e| (vec![], vec![format!("file work failed: {e}")]));
    for why in failed {
        history.record_failure(title, format!("Couldn't keep its subtitles: {why}")).await;
    }
    now
}

/// `item` with its subtitles: the languages of its file's `tracks`, as
/// its `subtitle` field, and its `sidecars` (relative to the library)
/// among its files, after its own.
pub fn with_subtitles(item: &mut Item, tracks: &[String], sidecars: &[String]) {
    if !tracks.is_empty() {
        item.fields.insert("subtitle".into(), serde_json::json!(tracks));
    }
    item.files.extend(sidecars.iter().map(|s| ItemFile::new(s, None)));
}

/// The file name a path ends in, either kind of slash.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `video`'s sidecars in folder `dir`, by name and path. A folder that
/// can't be read has none, logged.
fn sidecars_of(dir: &Path, video: &str) -> Vec<(String, PathBuf)> {
    let read = match std::fs::read_dir(dir) {
        Ok(read) => read,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return vec![],
        Err(e) => {
            tracing::warn!(dir = %dir.display(), error = %e, "its subtitles weren't looked for");
            return vec![];
        }
    };
    read.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some((e.file_name().to_str()?.to_owned(), e.path())))
        .filter(|(name, _)| is_sidecar(video, name))
        .collect()
}

/// [`placed`]'s bringing: each sidecar beside `src`, beside library file
/// `placed` as `<its stem><the sidecar's tail>`, what's there recycled
/// into `bin`. Those brought, relative
/// to the library, and why each other wasn't.
fn carry(root: &str, bin: &str, src: &Path, placed: &str) -> (Vec<String>, Vec<String>) {
    let (Some(from), Some(video)) = (src.parent(), src.file_name().and_then(|n| n.to_str())) else {
        return (vec![], vec![]);
    };
    let stem = placed.rsplit_once('.').map_or(placed, |(stem, _)| stem);
    let (mut brought, mut failed) = (vec![], vec![]);
    for (name, path) in sidecars_of(from, video) {
        let Some(tail) = tail(video, &name) else { continue };
        let rel = format!("{stem}{tail}");
        let done = safe_join(Path::new(root), Path::new(&rel))
            .and_then(|dest| import_into(Path::new(root), &path, &dest, Path::new(bin)));
        match done {
            Ok(_) => brought.push(rel),
            Err(e) => failed.push(format!("{name} as {rel}: {e}")),
        }
    }
    (brought, failed)
}
