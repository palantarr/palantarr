//! What's in a zip, handed on a part at a time, however large it is. A part
//! of what's deflated goes on from where the one before it left the
//! unpacking, kept in the plugin's storage: the next part may be asked of a
//! component that has just started.

use std::{
    fs::File,
    io::{BufReader, Read as _},
    path::Path,
};

use palantarr_probe::{Inside, Mark};
use palantarr_sdk::{
    file_version,
    plugin::AssetBytes,
    runtime::{Expect, PluginError},
};
use serde::{Deserialize, Serialize};

use crate::{
    assets::{base_name, content_type_for_path, span},
    files::off_runtime,
};

/// Where the marks are kept, and how many: another's is written over.
const MARKS: &str = "unpacking";
const MARKS_MAX: u64 = 64;

/// Where the unpacking of an entry was when a part ended.
#[derive(Serialize, Deserialize)]
struct Left {
    /// Of which entry, and the part that goes on from it.
    of: String,
    mark: String,
}

/// An entry of a zip, opened.
pub(crate) struct Opened {
    entry: Inside<BufReader<File>>,
    name: String,
    /// Which bytes it is: its zip's version.
    version: Option<String>,
    /// Which entry it is, for what's kept of its unpacking.
    of: String,
}

impl Opened {
    /// The entry `name` of the archive at `path`; none when it isn't in a
    /// zip, or not packed so that it can be read in parts.
    pub(crate) fn at(path: &Path, name: &str) -> Result<Option<Self>, PluginError> {
        let failed = |e| PluginError::Upstream(format!("{}: {e}", path.display()));
        let file = File::open(path).map_err(failed)?;
        let is = file.metadata().map_err(failed)?;
        let Some(entry) = Inside::open(BufReader::new(file), is.len(), name).map_err(failed)? else {
            return Ok(None);
        };
        let version = file_version(&is);
        let of = format!("{}\n{name}\n{}", path.display(), version.as_deref().unwrap_or_default());
        Ok(Some(Opened { entry, name: name.to_owned(), version, of }))
    }

    /// `range` of it, or its first part.
    pub(crate) async fn part(self, range: Option<&str>) -> Result<AssetBytes, PluginError> {
        let total = self.entry.size();
        let (start, end, is_partial) = span(range, total, true)?;
        let mark = if start > 0 && self.entry.is_packed() { kept(&self.of, start).await } else { None };
        let (of, unread) = (self.of.clone(), end + 1 < total);
        let count = if total == 0 { 0 } else { end - start + 1 };
        let (read, mark) = off_runtime(move || self.read_now(start, count, mark)).await??;
        if let Some(mark) = mark.filter(|_| unread) {
            keep(&of, end + 1, &mark).await;
        }
        Ok(AssetBytes { content_range: is_partial.then(|| format!("bytes {start}-{end}/{total}")), ..read })
    }

    fn read_now(
        mut self,
        start: u64,
        count: u64,
        mark: Option<Mark>,
    ) -> Result<(AssetBytes, Option<Mark>), PluginError> {
        let mut bytes = Vec::with_capacity(count as usize);
        let read = self.entry.go_to(start, mark).and_then(|()| self.entry.by_ref().take(count).read_to_end(&mut bytes));
        read.map_err(|e| PluginError::Upstream(format!("{} can't be unpacked: {e}", self.name)))?;
        let about = AssetBytes {
            filename: Some(base_name(&self.name).to_owned()),
            etag: self.version.map(|v| format!("\"{v}\"")),
            total_size: Some(self.entry.size()),
            ..AssetBytes::new(content_type_for_path(&self.name).0, bytes)
        };
        Ok((about, self.entry.mark()))
    }

    /// The whole of it, as it's unpacked.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn stream(self) -> palantarr_sdk::plugin::AssetStream {
        let total = self.entry.size();
        palantarr_sdk::plugin::AssetStream {
            content_type: content_type_for_path(&self.name).0.to_owned(),
            filename: Some(base_name(&self.name).to_owned()),
            etag: self.version.map(|v| format!("\"{v}\"")),
            total_size: Some(total),
            content_range: None,
            chunks: crate::assets::sent(self.entry, total),
        }
    }
}

/// The key a mark is kept under, few enough that they're written over.
fn slot(of: &str) -> String {
    (u64::from(crc32fast::hash(of.as_bytes())) % MARKS_MAX).to_string()
}

fn at(of: &str, start: u64) -> String {
    format!("{of}\n{start}")
}

/// The mark kept for the part of `of` that starts at `start`: without it,
/// the entry is unpacked from its start.
async fn kept(of: &str, start: u64) -> Option<Mark> {
    let of = at(of, start);
    let left = match palantarr_sdk::runtime::host()?.store().get::<Left>(MARKS, &slot(&of)).await {
        Ok(left) => left?.value,
        Err(e) => {
            tracing::warn!(error = %e, "where an archive's unpacking was isn't known: it's unpacked from its start");
            return None;
        }
    };
    (left.of == of).then(|| Mark::from_bytes(&hex::decode(left.mark).ok()?)).flatten()
}

/// Keeps `mark` for the part of `of` that starts at `start`.
async fn keep(of: &str, start: u64, mark: &Mark) {
    let Some(host) = palantarr_sdk::runtime::host() else { return };
    let of = at(of, start);
    let (key, left) = (slot(&of), Left { of, mark: hex::encode(mark.to_bytes()) });
    // told: a write that fails is logged there, and the next part does without.
    let _ = host.store().put(MARKS, &key, &left, Expect::Any).await;
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_probe::testing::{In, noise, zip};
    use palantarr_sdk::testing::{FakeServer, TempDir};

    use super::*;

    const LEN: usize = 9_000_001;

    fn opened(path: &Path) -> Opened {
        Opened::at(path, "Orbit Racer.gba").expect("the zip is read").expect("it has the entry")
    }

    #[tokio::test]
    async fn an_entrys_parts_are_it_whole_each_gone_on_with_from_the_last() {
        let whole = noise(LEN);
        let tmp = TempDir::new("inside");
        let path = tmp.path().join("Orbit Racer.zip");
        std::fs::write(&path, zip(&[In("Orbit Racer.gba", &whole, true)])).unwrap();
        let server = FakeServer::start().await;
        server
            .within(async {
                let (mut got, mut range) = (vec![], None);
                loop {
                    let part = opened(&path).part(range.as_deref()).await.unwrap();
                    assert_eq!(part.total_size, Some(LEN as u64));
                    assert!(part.etag.is_some(), "which copy it is a part of");
                    let to = got.len() + part.bytes.len();
                    assert_eq!(part.content_range, Some(format!("bytes {}-{}/{LEN}", got.len(), to - 1)));
                    got.extend(part.bytes);
                    if to == LEN {
                        break;
                    }
                    let of = opened(&path).of;
                    assert!(kept(&of, to as u64).await.is_some(), "the next part goes on from {to}");
                    assert!(kept(&of, to as u64 + 1).await.is_none(), "which another place isn't");
                    range = Some(format!("bytes={to}-"));
                }
                assert!(got == whole);
            })
            .await;
        let without_a_server = opened(&path).part(Some("bytes=5000000-5000003")).await.unwrap();
        assert_eq!(without_a_server.bytes, whole[5_000_000..=5_000_003]);
        let mut stream = opened(&path).stream();
        let mut got = vec![];
        while let Some(chunk) = stream.chunks.recv().await {
            got.extend(chunk.unwrap());
        }
        assert!(got == whole);
    }
}
