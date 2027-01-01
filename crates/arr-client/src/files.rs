//! An *arr's files as an item's: each one's name, size, and the release it
//! was imported from where the *arr knows it.

use palantarr_sdk::{FileRelease, ItemFile};
use serde::Deserialize;

/// A file as an *arr lists it: a film's, an episode's, a track's, a book's
/// or an issue's. Each *arr gives some of these, under the same names.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArrFile {
    /// The *arr's own id for it.
    #[serde(default)]
    pub id: i64,
    /// Its path within its title's folder, where the *arr gives that.
    #[serde(default)]
    relative_path: Option<String>,
    /// Its whole path (Kapowarr's `filepath`).
    #[serde(default, alias = "filepath")]
    path: Option<String>,
    #[serde(default)]
    size: Option<i64>,
    #[serde(default)]
    quality: Option<FileQuality>,
    /// The release it was imported from, when the *arr knows it.
    #[serde(default)]
    scene_name: Option<String>,
    #[serde(default)]
    date_added: Option<String>,
}

impl ArrFile {
    /// It as an item's file: its path within its title's folder (the *arr's
    /// relative path, else its whole path within whichever of the title's
    /// `folders` holds it, the deepest), its size, and the release it came
    /// from where the *arr knows that. None without a path.
    pub fn item_file(&self, folders: &[&str]) -> Option<ItemFile> {
        Some(ItemFile { release: self.release(), ..ItemFile::new(self.name(folders)?, self.size()) })
    }

    /// Its size in bytes, where the *arr gives one.
    pub fn size(&self) -> Option<u64> {
        self.size.filter(|s| *s > 0).map(|s| s as u64)
    }

    /// The name of the quality the *arr gave it (`Bluray-1080p`).
    pub fn quality_name(&self) -> Option<String> {
        self.quality_named()?.name.clone().filter(|q| !q.is_empty())
    }

    /// Its quality's resolution (`1080p`), where the *arr gives one.
    pub fn resolution(&self) -> Option<String> {
        self.quality_named()?.resolution.filter(|r| *r > 0).map(|r| format!("{r}p"))
    }

    fn quality_named(&self) -> Option<&QualityName> {
        self.quality.as_ref()?.quality.as_ref()
    }

    fn name(&self, folders: &[&str]) -> Option<String> {
        let given = |p: &Option<String>| p.as_deref().map(|p| p.trim().replace('\\', "/")).filter(|p| !p.is_empty());
        if let Some(relative) = given(&self.relative_path) {
            return Some(relative);
        }
        let path = given(&self.path)?;
        let within = folders
            .iter()
            .map(|f| f.trim().replace('\\', "/"))
            .filter(|f| !f.is_empty())
            .filter_map(|f| path.strip_prefix(&format!("{}/", f.trim_end_matches('/'))).map(str::to_owned))
            .min_by_key(String::len);
        Some(within.unwrap_or(path))
    }

    fn release(&self) -> Option<FileRelease> {
        let name = self.scene_name.as_deref().map(str::trim).filter(|n| !n.is_empty())?;
        Some(FileRelease {
            quality: self.quality_name(),
            imported_at: self.date_added.clone().filter(|d| !d.is_empty()),
            ..FileRelease::named(name)
        })
    }
}

/// Each of `files` as an item's (see [`ArrFile::item_file`]), holding the
/// parts `parts_of` names for it.
pub fn item_files(files: &[ArrFile], folders: &[&str], parts_of: impl Fn(&ArrFile) -> Vec<String>) -> Vec<ItemFile> {
    files.iter().filter_map(|f| Some(ItemFile { parts: parts_of(f), ..f.item_file(folders)? })).collect()
}

#[derive(Clone, Debug, Deserialize)]
struct FileQuality {
    #[serde(default)]
    quality: Option<QualityName>,
}

#[derive(Clone, Debug, Deserialize)]
struct QualityName {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    resolution: Option<i32>,
}
