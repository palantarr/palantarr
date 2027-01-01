//! Error types for [`crate`].

use std::path::{Path, PathBuf};

/// Errors returned by file operations in `palantarr-file-ops`.
#[derive(Debug, thiserror::Error)]
pub enum FileOpsError {
    /// A path or template attempted to escape its allowed base directory.
    #[error("path escapes base directory: {path}")]
    PathTraversal { path: PathBuf },

    /// A template names a value there isn't; those there are, in `known`.
    #[error("{{{name}}} isn't one of its placeholders: {known}")]
    UnknownPlaceholder { name: String, known: String },

    /// The source path does not exist or is not a regular file.
    #[error("source is missing or not a regular file: {path}")]
    InvalidSource { path: PathBuf },

    /// The base or target directory does not exist or is not a directory.
    #[error("path is not an existing directory: {path}")]
    InvalidDirectory { path: PathBuf },

    /// The destination path already exists and `overwrite` was `false`,
    /// or the operation never overwrites.
    #[error("destination already exists: {path}")]
    AlreadyExists { path: PathBuf },

    /// What's at the destination couldn't be put in the recycle folder, so
    /// it's left as it was.
    #[error("{path} isn't replaced: it couldn't be put in the recycle folder first: {source}")]
    NotRecycled {
        path: PathBuf,
        #[source]
        source: Box<FileOpsError>,
    },

    /// The recycle folder isn't one to put a file in, and why.
    #[error("the recycle folder {path:?} {why}")]
    BadRecycleFolder { path: PathBuf, why: &'static str },

    /// What's at the destination couldn't be replaced; where a copy of it
    /// is, `recycled`, if one was left.
    #[error("{path} couldn't be replaced: {source}{}", kept(recycled.as_deref()))]
    NotReplaced {
        path: PathBuf,
        recycled: Option<PathBuf>,
        #[source]
        source: std::io::Error,
    },

    /// A path template had invalid syntax (e.g. unclosed braces).
    #[error("invalid template: {0}")]
    InvalidTemplate(String),

    /// Rendering a template produced no usable path segments.
    #[error("rendered path is empty")]
    EmptyPath,

    /// An underlying filesystem I/O error with the path that failed.
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Where `NotReplaced` says the old file is.
fn kept(recycled: Option<&Path>) -> String {
    match recycled {
        Some(at) => format!("; the file that was there is in the recycle folder, at {}", at.display()),
        None => "; the file that was there still is".into(),
    }
}

/// Convenience result alias for this crate.
pub type Result<T> = std::result::Result<T, FileOpsError>;

pub(crate) fn io_err(path: impl AsRef<Path>, source: std::io::Error) -> FileOpsError {
    FileOpsError::Io { path: path.as_ref().to_path_buf(), source }
}
