//! What a file is tagged: its header first, then where it's kept, then its
//! folder's name, then its extension, each as sure as it may be.

use palantarr_sdk::{
    FileTag,
    file_tag::{FORMAT, parts},
};
use palantarr_titles::platform::{FOLDER_ONLY, PLATFORMS, Platform, SHARED_EXTENSIONS, named};

use crate::header::{For, HEADER, Header, extension, only_keeping};

/// The prefix of the platform it's for, a game's own field's id.
pub const PLATFORM: &str = "platform";

/// How sure each signal is.
const KNOWN: u8 = 70;
const FOLDER: u8 = 60;
pub const EXTENSION: u8 = 50;
/// One of several platforms' an extension may be: for a person to pick
/// from, never gone by.
const MAYBE: u8 = 20;
/// What a second signal agreeing adds.
const AGREES: u8 = 5;

/// Tags as signals add up to them.
#[derive(Default)]
struct Tags(Vec<FileTag>);

impl Tags {
    fn say(&mut self, prefix: &str, value: &str, confidence: u8, why: &str) {
        let tag = FileTag::new(prefix, value, confidence, why);
        match self.0.iter_mut().find(|t| t.tag == tag.tag) {
            Some(said) => {
                said.confidence = said.confidence.max(confidence).saturating_add(AGREES).min(99);
                said.why = format!("{}; {why}", said.why);
            }
            None => self.0.push(tag),
        }
    }
}

/// The tags of a file named `name`, in `folders` (nearest first), that its
/// caller goes by `known` for and whose bytes say `header`: the surest
/// first.
pub fn tags(name: &str, folders: &[String], known: &[String], header: Option<&Header>) -> Vec<FileTag> {
    let ext = extension(name);
    let mut tags = Tags::default();
    match header {
        Some(h) => {
            let format = h.formats.iter().find(|f| **f == ext).or(h.formats.first());
            if let Some(format) = format {
                tags.say(FORMAT, format, HEADER, &h.why);
            }
        }
        None if !ext.is_empty() => tags.say(FORMAT, &ext, EXTENSION, &format!("its name: .{ext}")),
        None => {}
    }
    let platform = header.map_or(For::Unsaid, |h| h.platform);
    if let (For::Platform(id), Some(h)) = (platform, header) {
        tags.say(PLATFORM, id, h.confidence, &h.why);
    }
    for (prefix, value) in known.iter().filter_map(|t| parts(t)) {
        if prefix != PLATFORM || platform != For::None {
            tags.say(prefix, value, KNOWN, "where it's kept with others of its kind");
        }
    }
    if platform != For::None {
        by_folder(&mut tags, &ext, folders);
        by_extension(&mut tags, &ext);
    }
    let mut tags = tags.0;
    tags.sort_by(|a, b| b.confidence.cmp(&a.confidence).then_with(|| a.tag.cmp(&b.tag)));
    tags
}

/// The nearest folder called what a platform is, where that platform's
/// files have extension `ext`: not one that's a text file's elsewhere, whose
/// header says it if it's a game.
fn by_folder(tags: &mut Tags, ext: &str, folders: &[String]) {
    let of = |folder: &String| named(folder).map(|p| (p, folder.clone()));
    if let Some((p, folder)) = folders.iter().find_map(of).filter(|(p, _)| p.keeps(ext) && !FOLDER_ONLY.contains(&ext))
    {
        tags.say(PLATFORM, p.id, FOLDER, &format!("its folder: {folder}"));
    }
}

/// The platforms whose files have extension `ext`: one alone, or each of
/// several as a maybe. An archive's says nothing: any may be in one.
fn by_extension(tags: &mut Tags, ext: &str) {
    if let Some(only) = only_keeping(ext) {
        tags.say(PLATFORM, only, EXTENSION, &format!("only its files are .{ext}"));
        return;
    }
    if FOLDER_ONLY.contains(&ext) || is_archive(ext) {
        return;
    }
    let shared = SHARED_EXTENSIONS.contains(&ext);
    let keeping: Vec<&Platform> = PLATFORMS.iter().filter(|p| p.keeps(ext)).collect();
    for p in keeping {
        // One it's gone by for a better reason gets no surer by a maybe.
        if !tags.0.iter().any(|t| parts(&t.tag) == Some((PLATFORM, p.id))) {
            let why = if shared { "as other media's may be" } else { "as others' are" };
            tags.say(PLATFORM, p.id, MAYBE, &format!("its files may be .{ext}, {why}"));
        }
    }
}

fn is_archive(ext: &str) -> bool {
    ["zip", "7z", "rar", "tar", "gz"].contains(&ext)
}
