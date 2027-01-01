//! Files a plugin needs and doesn't ship ([`FileSet`]): its emulator's
//! cores, a player's modules, what its own container runs. Each is pinned
//! by its address, SHA-256 and size. An admin approves a set once
//! (`fetches.<set>`), on any server: nothing of it is run there.
//!
//! The server fetches a file when the plugin first asks for it, checks it
//! before anything reads it, and keeps it for that plugin alone. On the
//! plugin port, `/api/v1/file-sets/{set}`: `GET /state/{path}` says how
//! much of one is there ([`SetFileState`]), `POST /state/{path}` starts
//! fetching it too (again, after a failure), and `GET /files/{path}` reads
//! it, or the part its `Range` asks for.

use serde::{Deserialize, Serialize};

use crate::{
    Manifest, is_id,
    programs::{is_member_path, pin_problems},
};

/// The largest file of a set.
pub const SET_FILE_MAX_BYTES: u64 = 512 << 20;

/// Files the server fetches, checks and keeps for the plugin, once an
/// admin approves them together.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FileSet {
    /// The plugin's own name for it, e.g. `cores`: lower-case letters,
    /// digits and hyphens. Approved as `fetches.<name>`.
    pub name: String,
    /// What it's for, as the admin approving it reads it.
    pub purpose: String,
    pub files: Vec<SetFile>,
}

/// One of a set's files, pinned.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SetFile {
    /// What the plugin asks for it by: a plain `/`-separated path of its
    /// own choosing, whatever its address.
    pub path: String,
    /// An `https` URL of it.
    pub url: String,
    /// Its SHA-256, lower-case hex.
    pub sha256: String,
    /// Its size in bytes, as the admin approving it is shown: a fetch of
    /// any other size is refused.
    pub size: u64,
}

/// How much of a set's file is there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SetFileState {
    /// Whether all of it is, checked: it can be read.
    pub held: bool,
    /// How many bytes have been fetched.
    pub got: u64,
    /// How many there are.
    pub size: u64,
    /// Whether it's being fetched now.
    #[serde(default)]
    pub fetching: bool,
    /// Why the last try failed, until it's asked for again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

impl FileSet {
    pub fn new(name: impl Into<String>, purpose: impl Into<String>, files: impl IntoIterator<Item = SetFile>) -> Self {
        FileSet { name: name.into(), purpose: purpose.into(), files: files.into_iter().collect() }
    }

    /// Its file at `path`.
    pub fn file(&self, path: &str) -> Option<&SetFile> {
        self.files.iter().find(|f| f.path == path)
    }

    /// What its files come to, in bytes.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

impl Manifest {
    /// The approval of its set `<name>`: `fetches.<name>`.
    pub const FETCHES_APPROVAL: &str = "fetches.";

    /// Its file set `name`.
    pub fn file_set(&self, name: &str) -> Option<&FileSet> {
        self.file_sets.iter().find(|s| s.name == name)
    }

    /// What's wrong with its file sets.
    pub(crate) fn file_set_problems(&self, p: &mut Vec<String>) {
        let mut seen = std::collections::HashSet::new();
        for set in &self.file_sets {
            let what = format!("file set {:?}", set.name);
            if !is_id(&set.name) {
                p.push(format!("{what}: name must be lower-case letters, digits and hyphens"));
            }
            if !seen.insert(set.name.as_str()) {
                p.push(format!("{what} is declared twice"));
            }
            if set.purpose.trim().is_empty() {
                p.push(format!("{what}: say what it's for"));
            }
            if set.files.is_empty() {
                p.push(format!("{what} has no files"));
            }
            file_problems(p, &what, set);
        }
    }
}

/// What's wrong with `set`'s files.
fn file_problems(p: &mut Vec<String>, what: &str, set: &FileSet) {
    let mut paths = std::collections::HashSet::new();
    for f in &set.files {
        let what = format!("{what} file {:?}", f.path);
        if !is_member_path(&f.path) || f.path.contains(char::is_control) {
            p.push(format!("{what}: its path isn't a plain one"));
        }
        if !paths.insert(f.path.as_str()) {
            p.push(format!("{what} is declared twice"));
        }
        if f.size == 0 || f.size > SET_FILE_MAX_BYTES {
            p.push(format!("{what}: its size is from 1 to {SET_FILE_MAX_BYTES} bytes, not {}", f.size));
        }
        pin_problems(p, &what, &f.url, &f.sha256);
    }
}

#[cfg(any(feature = "plugin", feature = "wasm"))]
mod host {
    use super::SetFileState;
    use crate::{
        host::{HostError, answer, refusal},
        http::{Method, Response},
        runtime::Host,
    };

    /// The most of a file asked for at a time.
    const PART: u64 = 8 << 20;

    impl Host {
        async fn set_call(
            &self,
            method: Method,
            set: &str,
            what: &str,
            path: &str,
            headers: &[(&str, String)],
        ) -> Result<Response, HostError> {
            let segments: Vec<&str> = ["file-sets", set, what].into_iter().chain(path.split('/')).collect();
            self.send(method, &segments, &[], None, headers, false).await
        }

        /// How much there is of the file at `path` of the plugin's
        /// `set`; nothing is fetched by asking. Refused until an admin
        /// approves the set.
        pub async fn set_file_state(&self, set: &str, path: &str) -> Result<SetFileState, HostError> {
            answer(&self.set_call(Method::Get, set, "state", path, &[]).await?)
        }

        /// Has the server fetch the file at `path` of `set` if it isn't
        /// held, or being fetched: how much there is then. Ask
        /// [`Self::set_file_state`] how it's going.
        pub async fn fetch_set_file(&self, set: &str, path: &str) -> Result<SetFileState, HostError> {
            answer(&self.set_call(Method::Post, set, "state", path, &[]).await?)
        }

        /// The file at `path` of `set`, whole; `None`, it isn't held:
        /// [`Self::fetch_set_file`] first.
        pub async fn set_file(&self, set: &str, path: &str) -> Result<Option<Vec<u8>>, HostError> {
            let mut whole = vec![];
            loop {
                let from = whole.len() as u64;
                let range = [("range", format!("bytes={from}-{}", from + PART - 1))];
                let r = self.set_call(Method::Get, set, "files", path, &range).await?;
                match r.status() {
                    404 => return Ok(None),
                    206 if r.bytes().len() as u64 <= PART => {
                        let part = r.into_bytes();
                        whole.extend_from_slice(&part);
                        if (part.len() as u64) < PART {
                            return Ok(Some(whole));
                        }
                    }
                    // Its size a whole number of parts: nothing's left.
                    416 if from > 0 => return Ok(Some(whole)),
                    206 | 200 => return Err(HostError::Server("its file came in other parts than asked".into())),
                    status => return Err(refusal(status, &r.text())),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn file(path: &str) -> SetFile {
        SetFile { path: path.into(), url: "https://files.example/v1/a.data".into(), sha256: "a".repeat(64), size: 41 }
    }

    fn problems(sets: Vec<FileSet>) -> String {
        Manifest { id: "p".into(), file_sets: sets, ..Default::default() }.problems().join("\n")
    }

    #[test]
    fn a_sets_files_are_each_asked_for_by_their_path() {
        let set = FileSet::new("cores", "Runs games", [file("a.data"), file("linux/x86_64/b")]);
        assert_eq!(problems(vec![set.clone()]), "");
        assert_eq!((set.size(), set.file("linux/x86_64/b").is_some(), set.file("b")), (82, true, None));
        let v = serde_json::to_value(&set).unwrap();
        assert_eq!(v["files"][0]["path"], "a.data");
        assert_eq!(serde_json::from_value::<FileSet>(v).unwrap(), set);
    }

    #[test]
    fn problems_name_what_is_wrong_with_a_file() {
        for bad in ["", "../a", "/a", "a//b", "a\\b", "C:/a", "a\nb"] {
            let p = problems(vec![FileSet::new("cores", "Runs games", [file(bad)])]);
            assert!(p.contains("isn't a plain one"), "{bad:?}: {p}");
        }
        let odd = SetFile { url: "http://files.example/a".into(), sha256: "A".into(), size: 0, ..file("a") };
        let p = problems(vec![FileSet::new("cores", "Runs games", [odd, file("b"), file("b")])]);
        for expected in ["not an https URL", "isn't 64 lower-case hex digits", "not 0", "file \"b\" is declared twice"]
        {
            assert!(p.contains(expected), "missing {expected:?} in:\n{p}");
        }
    }

    #[test]
    fn problems_name_what_is_wrong_with_a_set() {
        let p = problems(vec![FileSet::new("Cores", " ", []), FileSet::new("Cores", "Runs games", [file("a")])]);
        for expected in ["name must be", "say what it's for", "has no files", "file set \"Cores\" is declared twice"] {
            assert!(p.contains(expected), "missing {expected:?} in:\n{p}");
        }
    }

    #[test]
    fn a_state_says_no_more_than_it_knows() {
        let state: SetFileState = serde_json::from_value(json!({"held": false, "got": 3, "size": 9})).unwrap();
        assert_eq!(state, SetFileState { got: 3, size: 9, ..Default::default() });
        assert!(serde_json::to_value(state).unwrap().get("failed").is_none());
    }
}
