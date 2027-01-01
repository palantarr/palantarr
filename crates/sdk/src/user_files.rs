//! Files a plugin keeps for a user, past what a document holds: the bytes
//! by their SHA-256, named by an ordinary document of a collection
//! declared [`UserCollection::with_files`](crate::UserCollection::with_files),
//! by its top-level `file` ([`UserFile`]).
//!
//! On the plugin port, `/api/v1/files/{scope}/{sha256}`, the scope as the
//! store's: `user` or `users/{user}`. `GET .../state?size=` says how much of
//! one is there ([`UserFileState`]); `PUT ?size=&at=` adds the next part, at
//! most [`USER_FILE_PART_BYTES`], and answers the same; `GET ?from=&len=`
//! reads a part of one that's held. A file is held once all of it is there and is what
//! its digest says. Its bytes come first: a document naming one that isn't
//! held is refused (422). One no document names any more goes after a while,
//! or sooner for room.

use serde::{Deserialize, Serialize};

/// The largest file kept for a user.
pub const USER_FILE_MAX_BYTES: u64 = 64 << 20;
/// What one user's files hold together, at most, every plugin's.
pub const USER_FILES_MAX_BYTES: u64 = 5 << 30;
/// The largest part of one a plugin sends, or asks for, at a time.
pub const USER_FILE_PART_BYTES: usize = 8 << 20;

/// A user's file, as a document names it: its bytes' SHA-256, in lowercase
/// hex, and how many there are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UserFile {
    pub sha256: String,
    pub size: u64,
}

impl UserFile {
    /// The file a document's stored text names, if it does.
    pub fn named_in(text: &str) -> Option<UserFile> {
        #[derive(Deserialize)]
        struct Naming {
            file: UserFile,
        }
        if !text.contains("\"sha256\"") {
            return None;
        }
        serde_json::from_str::<Naming>(text).ok().map(|n| n.file).filter(UserFile::is_sound)
    }

    /// Whether its digest is one.
    pub fn is_sound(&self) -> bool {
        self.sha256.len() == 64 && self.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
}

/// How much of a user's file is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UserFileState {
    /// Whether all of it is, and is what its digest says.
    pub held: bool,
    /// How many bytes are: where the next part begins.
    pub got: u64,
}

/// Why the server doesn't take a file: another try won't do, as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UserFileRefused {
    /// The bytes sent aren't those of its digest (422): nothing of it is
    /// kept.
    #[error("the bytes sent aren't the file's")]
    Differs,
    /// Past [`USER_FILE_MAX_BYTES`] (413).
    #[error("it's larger than a file kept for a user may be")]
    TooLarge,
    /// Past [`USER_FILES_MAX_BYTES`] (507).
    #[error("the files kept for the user have no room for it")]
    NoRoom,
}

impl UserFileRefused {
    /// What an answer of `status` refuses for, if it does.
    pub fn of(status: u16) -> Option<Self> {
        match status {
            413 => Some(Self::TooLarge),
            422 => Some(Self::Differs),
            507 => Some(Self::NoRoom),
            _ => None,
        }
    }
}

#[cfg(any(feature = "plugin", feature = "wasm"))]
mod host {
    use super::{UserFile, UserFileRefused, UserFileState};
    use crate::{
        host::{HostError, PluginStore, answer, refusal},
        http::Method,
    };

    impl PluginStore {
        /// How much of `file` is kept for the user. One that's held is kept
        /// long enough for a document naming it to be written after.
        pub async fn file_state(&self, file: &UserFile) -> Result<UserFileState, HostError> {
            answer(&self.send_file(Method::Get, &file.sha256, true, &[("size", file.size)], None).await?)
        }

        /// Sends the part of `file` beginning at `at`, where
        /// [`Self::file_state`] says it got to: how much there is then. Any
        /// other part changes nothing.
        pub async fn put_file_part(
            &self,
            file: &UserFile,
            at: u64,
            part: &[u8],
        ) -> Result<Result<UserFileState, UserFileRefused>, HostError> {
            let query = [("size", file.size), ("at", at)];
            let r = self.send_file(Method::Put, &file.sha256, false, &query, Some(part)).await?;
            match UserFileRefused::of(r.status()) {
                Some(refused) => Ok(Err(refused)),
                None => answer(&r).map(Ok),
            }
        }

        /// Up to `len` bytes, and a part's worth, of the file `sha256` from
        /// `from` on: fewer at its end; `None`, it isn't held.
        pub async fn file_part(&self, sha256: &str, from: u64, len: u64) -> Result<Option<Vec<u8>>, HostError> {
            let r = self.send_file(Method::Get, sha256, false, &[("from", from), ("len", len)], None).await?;
            match r.status() {
                404 => Ok(None),
                200 if r.bytes().len() as u64 <= len => Ok(Some(r.into_bytes())),
                200 => Err(HostError::Server(format!("asked for {len} bytes, given {}", r.bytes().len()))),
                status => Err(refusal(status, &r.text())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_names_a_file_by_its_file_field_alone() {
        let named = UserFile { sha256: "0f".repeat(32), size: 3 };
        let text = |v: serde_json::Value| UserFile::named_in(&v.to_string());
        assert_eq!(text(serde_json::json!({ "path": "a", "file": named })), Some(named.clone()));
        assert_eq!(text(serde_json::json!({ "other": named })), None);
        assert_eq!(text(serde_json::json!({ "file": null, "note": "\"sha256\"" })), None);
        for bad in ["", "0F", &"0F".repeat(32), &"../a".repeat(16)] {
            assert_eq!(text(serde_json::json!({ "file": { "sha256": bad, "size": 3 } })), None, "{bad}");
        }
        assert_eq!(UserFile::named_in("not json \"sha256\""), None);
    }
}
