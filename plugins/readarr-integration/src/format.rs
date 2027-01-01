//! What an instance holds: its flavour (Readarr or Chaptarr) and the
//! formats (ebook, audiobook) it serves.

use palantarr_sdk::{Resolved, runtime::PluginError};

use crate::{AUDIOBOOK, BOOK};

pub(crate) const READARR: &str = "readarr";
pub(crate) const CHAPTARR: &str = "chaptarr";
pub(crate) const BOTH: [Format; 2] = [Format::Ebook, Format::Audiobook];

/// Which Readarr the instance talks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flavour {
    Readarr,
    Chaptarr,
}

impl Flavour {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Flavour::Readarr => "Readarr",
            Flavour::Chaptarr => "Chaptarr",
        }
    }
}

/// The two formats, as the upstream and palantarr name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Ebook,
    Audiobook,
}

impl Format {
    pub(crate) fn from_upstream(s: Option<&str>) -> Option<Format> {
        match s? {
            "ebook" => Some(Format::Ebook),
            "audiobook" => Some(Format::Audiobook),
            _ => None,
        }
    }
    pub(crate) fn from_media_type(t: &str) -> Option<Format> {
        match t {
            BOOK => Some(Format::Ebook),
            AUDIOBOOK => Some(Format::Audiobook),
            _ => None,
        }
    }
    pub(crate) fn upstream(self) -> &'static str {
        match self {
            Format::Ebook => "ebook",
            Format::Audiobook => "audiobook",
        }
    }
    pub(crate) fn media_type(self) -> &'static str {
        match self {
            Format::Ebook => BOOK,
            Format::Audiobook => AUDIOBOOK,
        }
    }
    /// Its own setting, e.g. `ebookQualityProfile`.
    pub(crate) fn setting(self, what: &str) -> String {
        format!("{}{what}", self.upstream())
    }
}

/// The `flavour` setting: `readarr` (the default) or `chaptarr`.
pub(crate) fn configured_flavour(setting: Option<&str>) -> Result<Flavour, PluginError> {
    match setting.map(str::trim).filter(|s| !s.is_empty()) {
        None | Some(READARR) => Ok(Flavour::Readarr),
        Some(CHAPTARR) => Ok(Flavour::Chaptarr),
        Some(other) => Err(PluginError::Upstream(format!("flavour is {other:?}: readarr or chaptarr"))),
    }
}

/// The instance's flavour and the formats it holds: a Readarr's one, by
/// `mediaType`; a Chaptarr's both.
pub(crate) fn instance(s: &Resolved) -> Result<(Flavour, &'static [Format]), PluginError> {
    let flavour = configured_flavour(s.str("flavour"))?;
    let held: &'static [Format] = match flavour {
        Flavour::Chaptarr => &BOTH,
        Flavour::Readarr => match configured_format(s.str("mediaType"))? {
            Format::Ebook => &[Format::Ebook],
            Format::Audiobook => &[Format::Audiobook],
        },
    };
    Ok((flavour, held))
}

/// The `mediaType` setting: `book` (the default) or `audiobook`.
pub(crate) fn configured_format(setting: Option<&str>) -> Result<Format, PluginError> {
    match setting.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(Format::Ebook),
        Some(t) => Format::from_media_type(t)
            .ok_or_else(|| PluginError::Upstream(format!("mediaType is {t:?}: book or audiobook"))),
    }
}

/// A row's format here: as it names it (a Chaptarr's do), else the
/// instance's one (a Readarr's don't).
pub(crate) fn format_of(upstream: Option<&str>, held: &[Format]) -> Option<Format> {
    match Format::from_upstream(upstream) {
        Some(f) => held.contains(&f).then_some(f),
        None => (held.len() == 1).then(|| held[0]),
    }
}

/// The held formats a call asks for: all of them when it names none.
pub(crate) fn formats(asked: Option<&str>, held: &[Format]) -> Vec<Format> {
    match asked.map(str::trim).filter(|t| !t.is_empty()) {
        None => held.to_vec(),
        Some(t) => Format::from_media_type(t).filter(|f| held.contains(f)).into_iter().collect(),
    }
}
