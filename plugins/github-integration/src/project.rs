//! A project an admin lists, and what a file of its releases is called.

use palantarr_sdk::{SettingKind, runtime::PluginError};
use serde_json::Value;

use crate::answers::{Asset, Published};

/// A repository whose releases' files are offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    /// `owner/name`.
    pub repository: String,
    pub media_type: String,
    /// The one title all its files are; none, each file's name is its own.
    pub title: Option<String>,
    /// Only files whose name one of these matches; none, every file.
    pub include: Vec<String>,
    pub prereleases: bool,
    /// The path in the repository of its files' cover, if it gives one.
    pub cover: Option<String>,
}

impl Project {
    pub fn from_value(v: &Value) -> Result<Self, PluginError> {
        let text = |id: &str| v.get(id).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
        let given = text("repository").ok_or_else(|| PluginError::BadRequest("a repository is required".into()))?;
        let repository = repository(given)
            .ok_or_else(|| PluginError::BadRequest(format!("{given:?} isn't a repository: owner/name, or its URL")))?;
        let media_type =
            text("media_type").ok_or_else(|| PluginError::BadRequest("a media type is required".into()))?.to_owned();
        let include = text("include").unwrap_or_default().split(',').map(str::trim).filter(|p| !p.is_empty());
        Ok(Self {
            repository,
            media_type,
            title: text("title").map(str::to_owned),
            include: include.map(str::to_owned).collect(),
            cover: text("cover").map(|c| c.trim_start_matches('/').to_owned()).filter(|c| !c.is_empty()),
            prereleases: v
                .get("prereleases")
                .and_then(|b| SettingKind::Bool.accept(b))
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
        })
    }

    /// What its cover goes by, when it has one: its media type and
    /// repository. The id its releases name too, in this plugin's own scheme.
    pub fn cover_id(&self) -> Option<String> {
        self.cover.as_ref().map(|_| format!("{}/{}", self.media_type, self.repository))
    }

    /// Whether `published`'s files are offered.
    pub fn offers(&self, published: &Published) -> bool {
        !published.draft && (self.prereleases || !published.prerelease)
    }

    /// Whether a file named `name` is offered.
    pub fn includes(&self, name: &str) -> bool {
        self.include.is_empty() || self.include.iter().any(|p| palantarr_titles::wildcard_match(p, name))
    }

    /// What `asset` of `published` is called as a release: its file name,
    /// or the project's title with the version and file name bracketed after
    /// it (`Waternet (v1.1) [N64_Waternet].z64`), so each file of it is named
    /// apart and still read as that title.
    pub fn release_name(&self, published: &Published, asset: &Asset) -> String {
        let Some(title) = &self.title else { return asset.name.clone() };
        let plain = |s: &str| s.replace(['(', ')', '[', ']', '{', '}'], " ");
        let (stem, ext) = match asset.name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
            _ => (asset.name.as_str(), String::new()),
        };
        format!("{title} ({}) [{}]{ext}", plain(&published.tag_name), plain(stem))
    }
}

/// `given` as `owner/name`: written so, or a page of it.
fn repository(given: &str) -> Option<String> {
    let path = match given.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?.1,
        None => given,
    };
    let mut parts = path.split(['/', '?', '#']);
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    let named = |s: &str| {
        !matches!(s, "" | "." | "..") && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (named(owner) && named(name)).then(|| format!("{owner}/{name}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_repository_is_owner_and_name_or_a_page_of_it() {
        for (given, repo) in [
            ("ada/engine", Some("ada/engine")),
            ("https://github.com/ada/engine", Some("ada/engine")),
            ("https://github.com/ada/engine.git", Some("ada/engine")),
            ("https://github.com/ada/engine/releases/tag/v1", Some("ada/engine")),
            ("https://github.com/ada/engine?tab=readme", Some("ada/engine")),
            ("ada", None),
            ("ada/", None),
            ("../..", None),
            ("ada/en gine", None),
            ("https://github.com", None),
        ] {
            assert_eq!(repository(given).as_deref(), repo, "{given}");
        }
    }

    #[test]
    fn one_without_a_repository_or_media_type_says_so() {
        for entry in [
            json!({ "media_type": "book" }),
            json!({ "repository": "ada/engine" }),
            json!({ "repository": "ada", "media_type": "book" }),
        ] {
            assert!(matches!(Project::from_value(&entry), Err(PluginError::BadRequest(_))), "{entry}");
        }
    }

    #[test]
    fn it_offers_the_files_any_of_its_patterns_match() {
        let of = |include: &str| {
            Project::from_value(&json!({ "repository": "a/b", "media_type": "book", "include": include })).unwrap()
        };
        let some = of("*.epub, *.pdf");
        assert!(some.includes("One.EPUB") && some.includes("two.pdf") && !some.includes("two.txt"));
        assert!(of("").includes("anything"));
    }
}
