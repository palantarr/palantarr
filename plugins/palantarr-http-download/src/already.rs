//! A file already at a download's destination: whether it is the download,
//! by what the source says of it (a HEAD's length, and its digests where it
//! gives them), never by its name alone.

use std::{io::Read, path::Path};

use base64::Engine as _;

/// How much of a file is read at a time to hash it.
const CHUNK: usize = 1 << 20;

/// What the source says the download is.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Said {
    length: Option<u64>,
    digests: Vec<(Algorithm, Vec<u8>)>,
}

impl Said {
    /// From the source's headers, `header` looking one up by name: its
    /// `Content-Length`, and the digests its `Repr-Digest` (RFC 9530) or
    /// `Digest` (RFC 3230) gives.
    pub(crate) fn from<'a>(header: impl Fn(&str) -> Option<&'a str>) -> Self {
        let length = header("content-length").and_then(|v| v.trim().parse().ok());
        let digests = ["repr-digest", "digest"].into_iter().filter_map(&header).flat_map(digests).collect();
        Self { length, digests }
    }

    /// Whether `file`, `len` bytes, is the download: what showed it is, or
    /// why it isn't known to be. Reads the whole file when there's a digest
    /// to compare.
    pub(crate) fn matches(&self, file: &Path, len: u64) -> Result<String, String> {
        let Some(length) = self.length else {
            return Err("the source doesn't say its size".into());
        };
        if len != length {
            return Err(format!("it's {len} bytes, the source's {length}"));
        }
        let mut by = vec![format!("its size ({length} bytes)")];
        for (algorithm, given) in &self.digests {
            let got = algorithm.of(file).map_err(|e| format!("couldn't read it to compare: {e}"))?;
            if &got != given {
                return Err(format!("its {} isn't the source's", algorithm.name()));
            }
            by.push(algorithm.name().into());
        }
        Ok(by.join(", "))
    }
}

/// A digest a source may give: RFC 9530's active algorithms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Algorithm {
    Sha256,
    Sha512,
}

impl Algorithm {
    /// The one `name` is, as `Repr-Digest` or `Digest` names it.
    fn named(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "sha-256" | "sha256" => Some(Self::Sha256),
            "sha-512" | "sha512" => Some(Self::Sha512),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Sha256 => "sha-256",
            Self::Sha512 => "sha-512",
        }
    }

    /// `file`'s digest by this algorithm, read a chunk at a time.
    fn of(self, file: &Path) -> std::io::Result<Vec<u8>> {
        match self {
            Self::Sha256 => hashed::<sha2::Sha256>(file),
            Self::Sha512 => hashed::<sha2::Sha512>(file),
        }
    }
}

/// `file`'s digest by `D`.
fn hashed<D: sha2::Digest>(file: &Path) -> std::io::Result<Vec<u8>> {
    let mut f = std::fs::File::open(file)?;
    let mut hasher = D::new();
    let mut buf = vec![0; CHUNK];
    loop {
        match f.read(&mut buf)? {
            0 => return Ok(hasher.finalize().to_vec()),
            n => hasher.update(&buf[..n]),
        }
    }
}

/// The digests a `Repr-Digest` (`sha-256=:<base64>:`) or `Digest`
/// (`SHA-256=<base64>`) value gives, of the algorithms known.
fn digests(value: &str) -> Vec<(Algorithm, Vec<u8>)> {
    value
        .split(',')
        .filter_map(|item| {
            let (name, given) = item.split_once('=')?;
            let given = given.split(';').next()?.trim().trim_matches(':');
            let bytes = base64::engine::general_purpose::STANDARD.decode(given).ok()?;
            Some((Algorithm::named(name)?, bytes))
        })
        .collect()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    use palantarr_sdk::testing::TempDir;

    const SHA256: &str = "iOHll6zkP8o5dMyqxdBi+l/rtiPUfKfGM53U9D0Q4l0=";
    const SHA512: &str = "BbVJ95NAqZXUQr/E3IIkRW1jtcBAvxeIuw+JWL7JhalKErZbSg3droZv3sjIW0EPEZZzK5wJ4CXW4UMLPvsibQ==";

    fn said(headers: &[(&str, &str)]) -> Said {
        Said::from(|name| headers.iter().find(|(k, _)| *k == name).map(|(_, v)| *v))
    }

    #[test]
    fn a_digest_is_read_as_either_rfc_gives_it() {
        let repr = said(&[("repr-digest", &format!("sha-512=:{SHA512}:, sha-256=:{SHA256}:"))]);
        assert_eq!(repr.digests.iter().map(|d| d.0).collect::<Vec<_>>(), [Algorithm::Sha512, Algorithm::Sha256]);
        let legacy = said(&[("digest", &format!("SHA-256={SHA256};q=1, MD5=abc="))]);
        assert_eq!(legacy.digests, repr.digests[1..]);
        assert!(said(&[("repr-digest", "sha-256=:not base64!:")]).digests.is_empty());
        assert_eq!(said(&[("content-length", " 18 ")]).length, Some(18));
        assert_eq!(said(&[("content-length", "lots")]).length, None);
    }

    #[test]
    fn a_file_is_the_download_by_its_size_and_every_digest_given() {
        let tmp = TempDir::new("http-dl-said");
        let file = tmp.path().join("book.epub");
        std::fs::write(&file, b"epub-payload-bytes").unwrap();
        let both = format!("sha-256=:{SHA256}:, sha-512=:{SHA512}:");
        assert_eq!(
            said(&[("content-length", "18"), ("repr-digest", &both)]).matches(&file, 18).unwrap(),
            "its size (18 bytes), sha-256, sha-512"
        );
        assert_eq!(said(&[("content-length", "18")]).matches(&file, 18).unwrap(), "its size (18 bytes)");
        assert!(said(&[]).matches(&file, 18).unwrap_err().contains("doesn't say its size"));
        let other = format!("sha-256=:{SHA256}:, sha-512=:{SHA256}:");
        assert!(
            said(&[("content-length", "18"), ("repr-digest", &other)])
                .matches(&file, 18)
                .unwrap_err()
                .contains("sha-512")
        );
    }
}
