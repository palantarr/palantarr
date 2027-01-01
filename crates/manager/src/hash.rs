//! A file's identity as catalogues of files list it (DAT files, a comic's
//! scan): its IEEE CRC-32, SHA-1 and size, read a chunk at a time.

use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A file's lowercase hex CRC-32 and SHA-1, and its size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hashes {
    pub crc32: String,
    pub sha1: String,
    pub size: u64,
}

/// Hashes what `reader` yields a chunk at a time, so a disc image never has
/// to fit in memory.
pub fn hashes(mut reader: impl std::io::Read) -> std::io::Result<Hashes> {
    use sha1::Digest;
    let (mut crc, mut sha, mut size) = (crc32fast::Hasher::new(), sha1::Sha1::new(), 0u64);
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        crc.update(&buf[..n]);
        sha.update(&buf[..n]);
        size += n as u64;
    }
    Ok(Hashes { crc32: format!("{:08x}", crc.finalize()), sha1: hex::encode(sha.finalize()), size })
}

/// A file's size, and when it was last changed, as its filesystem says.
pub type Stamp = (u64, DateTime<Utc>);

/// Whether the hashes read of a file when it was of `size` and last changed
/// at `modified` stand, it being as `now` says.
pub fn stand(now: Option<Stamp>, size: Option<u64>, modified: Option<DateTime<Utc>>) -> bool {
    now.is_some() && now == size.zip(modified)
}

/// [`stamp_of`], on the thread it's called on.
pub(crate) fn stamp_now(path: &Path) -> Option<Stamp> {
    let meta = crate::files::found(path, std::fs::metadata(path))?;
    Some((meta.len(), meta.modified().ok()?.into()))
}

/// The [`Stamp`] of the file at `path`, read off the async runtime.
pub async fn stamp_of(path: &Path) -> Option<Stamp> {
    let path = path.to_path_buf();
    palantarr_sdk::runtime::blocking(move || stamp_now(&path)).await.ok().flatten()
}

/// Hashes a file off the async runtime.
pub async fn hash_file(path: std::path::PathBuf) -> std::io::Result<Hashes> {
    palantarr_sdk::runtime::blocking(move || hashes(std::fs::File::open(path)?)).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_match_the_standard_vectors() {
        let of = |b: &[u8]| hashes(b).unwrap();
        assert_eq!(of(b"123456789").crc32, "cbf43926");
        assert_eq!(
            of(b""),
            Hashes { crc32: "00000000".into(), sha1: "da39a3ee5e6b4b0d3255bfef95601890afd80709".into(), size: 0 }
        );
        assert_eq!(of(b"abc").sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            of(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq").sha1,
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }

    #[test]
    fn hashes_span_chunks() {
        // Larger than one read: a million 'a's is FIPS 180's long vector.
        let million = vec![b'a'; 1_000_000];
        let both = [million.as_slice(), million.as_slice()].concat();
        assert_eq!(hashes(million.as_slice()).unwrap().sha1, "34aa973cd4c4daa4f61eeb2bdbad27316534016f");
        assert_eq!(hashes(both.as_slice()).unwrap().size, 2_000_000);
    }
}
