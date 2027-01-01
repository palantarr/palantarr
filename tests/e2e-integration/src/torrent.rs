//! Torrents of files here, fetched from a web seed alone.

use std::path::Path;

use sha1::{Digest, Sha1};

/// How many bytes each of a torrent's hashes is of.
const PIECE: usize = 256 * 1024;

/// A torrent: its file, and the hash it's known by.
pub struct Torrent {
    pub bytes: Vec<u8>,
    pub hash: String,
}

/// `s` as a torrent writes it: its length, then it.
fn text(s: &str) -> Vec<u8> {
    [format!("{}:", s.len()).as_bytes(), s.as_bytes()].concat()
}

fn number(n: usize) -> Vec<u8> {
    format!("i{n}e").into_bytes()
}

/// A torrent of the file or the folder of files at `path`, which `seed` (a
/// URL ending in `/`) serves by its name.
pub fn torrent(path: &Path, seed: &str) -> Torrent {
    let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
    let mut content = vec![];
    // Its keys in order, as the format asks: `files` or `length`, `name`,
    // `piece length`, `pieces`.
    let mut info = b"d".to_vec();
    if path.is_dir() {
        let mut files: Vec<_> = std::fs::read_dir(path).unwrap().map(|f| f.unwrap().path()).collect();
        files.sort();
        info.extend([text("files"), b"l".to_vec()].concat());
        for file in files {
            let bytes = std::fs::read(&file).unwrap();
            let path = [b"l".to_vec(), text(&name(&file)), b"e".to_vec()].concat();
            info.extend(
                [b"d".to_vec(), text("length"), number(bytes.len()), text("path"), path, b"e".to_vec()].concat(),
            );
            content.extend(bytes);
        }
        info.push(b'e');
    } else {
        content = std::fs::read(path).unwrap();
        info.extend([text("length"), number(content.len())].concat());
    }
    let hashes: Vec<u8> = content.chunks(PIECE).flat_map(|piece| Sha1::digest(piece).to_vec()).collect();
    info.extend([text("name"), text(&name(path)), text("piece length"), number(PIECE), text("pieces")].concat());
    info.extend([format!("{}:", hashes.len()).as_bytes(), &hashes, b"e"].concat());
    let hash = hex::encode(Sha1::digest(&info));
    let bytes = [b"d".to_vec(), text("info"), info, text("url-list"), text(seed), b"e".to_vec()].concat();
    Torrent { bytes, hash }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::TempDir;

    use super::*;

    #[test]
    fn a_file_s_and_a_folder_s_torrent_is_as_the_format_has_it() {
        let dir = TempDir::new("torrent");
        let folder = dir.path().join("two");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.txt"), "abc").unwrap();
        std::fs::write(folder.join("b.txt"), "de").unwrap();
        let said = |path: &Path| String::from_utf8_lossy(&torrent(path, "http://seed/").bytes).into_owned();
        let of = said(&folder.join("a.txt"));
        assert!(of.starts_with("d4:infod6:lengthi3e4:name5:a.txt12:piece lengthi262144e6:pieces20:"), "{of}");
        assert!(of.ends_with("e8:url-list12:http://seed/e"), "{of}");
        let of = said(&folder);
        let files = "d4:infod5:filesld6:lengthi3e4:pathl5:a.txteed6:lengthi2e4:pathl5:b.txteee4:name3:two";
        assert!(of.starts_with(files), "{of}");
    }
}
