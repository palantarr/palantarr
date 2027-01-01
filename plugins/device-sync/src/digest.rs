//! A file's digest, taken a part at a time over any number of calls: a
//! large file takes longer to read than one call lasts.
//!
//! It's a chain: each part's SHA-256, hashed onto the chain so far. Two
//! files have the same one only if they're the same, both read in parts of
//! [`PART`] bytes.

use std::{
    fs::File,
    io::{self, Read as _, Seek as _, SeekFrom},
    path::Path,
};

use sha2::{Digest as _, Sha256};

/// How much is read, fetched or written at a time.
pub use palantarr_file_ops::look::PART;

/// The digest of no bytes yet.
pub fn start() -> String {
    hex::encode(Sha256::digest(b""))
}

/// The digest once `part` is added to what `so_far` is of.
pub fn then(so_far: &str, part: &[u8]) -> String {
    let chain = Sha256::new().chain_update(so_far.as_bytes()).chain_update(Sha256::digest(part));
    hex::encode(chain.finalize())
}

/// The part of the file at `path` from `from` on: short only at its end.
pub fn part_at(path: &Path, from: u64) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(from))?;
    let mut part = Vec::new();
    file.take(PART).read_to_end(&mut part)?;
    Ok(part)
}

#[cfg(test)]
mod tests {
    use super::*;
    use palantarr_sdk::testing::TempDir;

    #[test]
    fn a_digest_is_its_bytes_and_their_parts() {
        let one = then(&start(), b"ab");
        assert_eq!(one, then(&start(), b"ab"));
        assert_ne!(one, then(&start(), b"ba"));
        assert_ne!(one, then(&then(&start(), b"a"), b"b"), "cut elsewhere, another");
        assert_ne!(then(&one, b""), one);
    }

    #[test]
    fn a_part_is_short_only_at_the_end() {
        let dir = TempDir::new("sync-parts");
        let at = dir.path().join("f");
        std::fs::write(&at, vec![7u8; usize::try_from(PART).unwrap() + 3]).unwrap();
        assert_eq!(part_at(&at, 0).unwrap().len() as u64, PART);
        assert_eq!(part_at(&at, PART).unwrap(), [7, 7, 7]);
        assert_eq!(part_at(&at, PART + 3).unwrap(), b"");
    }
}
