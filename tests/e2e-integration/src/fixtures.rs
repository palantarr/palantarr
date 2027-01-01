//! Real bytes a live test needs (public-domain or CC media), fetched once,
//! held to their SHA-256 and kept by it: in `target/fixtures`, or
//! `PALANTARR_FIXTURES`.

use std::{
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

use palantarr_stack_tests::components::repo;
use sha2::{Digest, Sha256};

/// How long nothing may come of a file before its server is given up on: one
/// may go quiet without closing.
const QUIET: Duration = Duration::from_secs(30);

/// Where a fixture comes from, and the hash its bytes must have.
pub struct Fixture<'a> {
    pub url: &'a str,
    pub sha256: &'a str,
}

/// The first `bytes` alone of a large file (its headers), held to its
/// `of`'s hash. They start at `from`: past 0 for a file stored whole in a zip.
pub struct Head<'a> {
    pub of: Fixture<'a>,
    pub from: u64,
    pub bytes: u64,
}

/// NASA's "Zvezda" animation (public domain), the Internet Archive's
/// original (its MD5 is the Archive's, 628d360b…).
pub const ZVEZDA: Fixture<'static> = Fixture {
    url: "https://archive.org/download/HSF-mov-zvezda/zvezda.mpg",
    sha256: "be153f2efe89381c6b0fe68c60e7d74285d303eeaceb923abad3c1d15777af1e",
};

/// Big Buck Bunny (Blender, CC-BY) whole, at 320 by 180, as the Internet
/// Archive has it.
pub const BIG_BUCK_BUNNY: Fixture<'static> = Fixture {
    url: "https://archive.org/download/BigBuckBunny_328/BigBuckBunny_512kb.mp4",
    sha256: "3aaecd80a8fa3cbe6df8e79364af0412b7da6fa423d14c8c6bd332b32d7626b7",
};

/// The Lone Ranger's first episode (1949, public domain), as the Internet
/// Archive has it (its SHA-1 is the Archive's, 5889e002…).
pub const THE_LONE_RANGER: Fixture<'static> = Fixture {
    url: "https://archive.org/download/the-lone-ranger-1949-s-01-e-01-enter-the-lone-ranger/The%20Lone%20Ranger%20%201949%20(S01%20E01)%20Enter%20the%20Lone%20Ranger.mp4",
    sha256: "3265dd28dc5fecbb8273ded361cec676020e7d3f69a67a965ee4932a9839020e",
};

/// Sintel's trailer as Blender publishes it: its file's name and bytes.
pub const SINTEL_TRAILER: [(&str, Fixture); 3] = [
    (
        "sintel_trailer-480p.mp4",
        Fixture {
            url: "https://download.blender.org/durian/trailer/sintel_trailer-480p.mp4",
            sha256: "b670602fa00934ca27c4351bb0efe7ea7a07fae57284e44226025eeed7c51254",
        },
    ),
    (
        "sintel_trailer-720p.mp4",
        Fixture {
            url: "https://download.blender.org/durian/trailer/sintel_trailer-720p.mp4",
            sha256: "cb0fe73fc0a7d543459996c0cdab730997e6eac1013d3ede18796f777cb7f273",
        },
    ),
    (
        "sintel_trailer-1080p.mp4",
        Fixture {
            url: "https://download.blender.org/durian/trailer/sintel_trailer-1080p.mp4",
            sha256: "34bbd52a4b89fdf63c8ace50b268da26653a59508288100cd3c23de276db7931",
        },
    ),
];

/// Sintel at 1080p, Blender's Matroska: its headers alone. The Internet
/// Archive's copy (its MD5 whole is Blender's, 89b52d27…): Blender has only
/// a zip of it now.
pub const SINTEL_1080P_HEAD: Head = head(
    "https://archive.org/download/satplus-sintel/Sintel.2010.1080p.mkv",
    "92a7dcf3378afa3fe6fe2f5f9fd3943df4208388506539a07159eb7004ffdafa",
);

/// Sintel in 4K, Blender's Matroska, stored in its zip: its headers alone.
pub const SINTEL_4K_HEAD: Head = Head {
    from: 96,
    ..head(
        "https://download.blender.org/durian/movies/Sintel.2010.4k.mkv.zip",
        "52b650a87d89c5ffcda6d180d6be9cc4dfe27bb0c07609b01ee4730340e31c77",
    )
};

/// Pioneer One's season 1, VODO's release of each episode: its name, and
/// its file's first MiB (the Archive's SHA-1 of each whole is VODO's).
pub const PIONEER_ONE: [(&str, Head); 6] = [
    (
        "Pioneer.One.S01E01.720p.x264-VODO.mkv",
        head(
            "https://archive.org/download/pioneer.one.season1.720p.x264-vodo/Pioneer.One.SEASON1.720p.x264-VODO/Pioneer.One.S01E01.720p.x264-VODO.mkv",
            "00f83093fbcec182c1f9525691616ab612fc600da306a133145587c1919a1acf",
        ),
    ),
    (
        "Pioneer.One.S01E02.720p.x264-VODO.mkv",
        head(
            "https://archive.org/download/pioneer.one.season1.720p.x264-vodo/Pioneer.One.SEASON1.720p.x264-VODO/Pioneer.One.S01E02.720p.x264-VODO.mkv",
            "90792297876001b7f99436d556f44eab853519a9b45ec9f2fbdae7a22858b01a",
        ),
    ),
    (
        "Pioneer.One.S01E03.720p.x264-VODO.mkv",
        head(
            "https://archive.org/download/pioneer.one.season1.720p.x264-vodo/Pioneer.One.SEASON1.720p.x264-VODO/Pioneer.One.S01E03.720p.x264-VODO.mkv",
            "446ded18a9715c724469b9547cf41036b4ad0753851c7334444d8f64d2591657",
        ),
    ),
    (
        "Pioneer.One.S01E04.720p.x264-VODO.mkv",
        head(
            "https://archive.org/download/pioneer.one.season1.720p.x264-vodo/Pioneer.One.SEASON1.720p.x264-VODO/Pioneer.One.S01E04.720p.x264-VODO.mkv",
            "344e5ad76e561009a554e5fa2a8ff5678bbad5a98a699cbf2cb44e5083badb98",
        ),
    ),
    (
        "Pioneer.One.S01E05.720p.x264-VODO.mkv",
        head(
            "https://archive.org/download/pioneer.one.season1.720p.x264-vodo/Pioneer.One.SEASON1.720p.x264-VODO/Pioneer.One.S01E05.720p.x264-VODO.mkv",
            "465e339675d7593493f8fec9bb8161ede10c3693560f26b027cc7e6516e36b7a",
        ),
    ),
    (
        "Pioneer.One.S01E06.720p.x264-VODO.mkv",
        head(
            "https://archive.org/download/pioneer.one.season1.720p.x264-vodo/Pioneer.One.SEASON1.720p.x264-VODO/Pioneer.One.S01E06.720p.x264-VODO.mkv",
            "fcbef8f3934b34570db82ca161992c45f29f852f914d160cb3943b7f868edbc3",
        ),
    ),
];

const fn head(url: &'static str, sha256: &'static str) -> Head<'static> {
    Head { of: Fixture { url, sha256 }, from: 0, bytes: 1024 * 1024 }
}
/// Shock Lobster, an open-source Game Boy game (zlib licence), its first
/// and fourth releases as its author published them on GitHub.
pub const SHOCK_LOBSTER_1: Fixture = Fixture {
    url: "https://github.com/tbsp/shock-lobster/releases/download/1/Shock.Lobster.zip",
    sha256: "1cf1c1105d06648ba0f15e922ce8b57cf43ac68779c0fd742b3eb923d454fb42",
};
pub const SHOCK_LOBSTER_1_3: Fixture = Fixture {
    url: "https://github.com/tbsp/shock-lobster/releases/download/3/Shock.Lobster.zip",
    sha256: "44bebcf26ca17a5dc37d9d576cb28c1fd8d3fcb2e11b150c29f6be394d4eed4e",
};

/// µCity 1.2, an open-source Game Boy Color game (GPL-3.0) that keeps its
/// cities in a battery save, as its author gave it to the Internet Archive.
pub const UCITY: Fixture = Fixture {
    url: "https://archive.org/download/ucity-1.2/ucity.gbc",
    sha256: "39a254f95672c3dafe8ae0e12763366b990bc9993fab13bd0c8283b0459be102",
};

/// Project Gutenberg's "Viewpoint", its EBook #23563, as its Archive
/// mirror has it.
pub const GUTENBERG_EPUB: Fixture = Fixture {
    url: "https://archive.org/download/viewpoint23563gut/pg23563.epub",
    sha256: "b764a00d49cff15fab902a694b1e5585ae26039f285e3b25a3dc6e4d66697379",
};

/// Standard Ebooks' The Turn of the Screw (CC0), as it gave the Archive.
pub const STANDARD_EBOOKS_EPUB: Fixture = Fixture {
    url: "https://archive.org/download/henry-james_the-turn-of-the-screw/henry-james_the-turn-of-the-screw.epub",
    sha256: "08353e367f02ba67c248718746d8cf8e56efc3a5d93ee8c9e3f7c64d9200d570",
};

/// Exciting Comics #10 (Better/Nedor, 1941), as its uploader gave the
/// Archive in 2010, which marks it public domain: Nedor's comics weren't
/// renewed. A zip, for all its `.cbr`, of a folder of 64 scanned pages.
pub const EXCITING_COMICS_10: Fixture = Fixture {
    url: "https://archive.org/download/ExcitingComics10/ExcitingComics010.cbr",
    sha256: "968be741d859d1ea9b263ed47acc4ffc01765bd708be2d3a255adeda2f163add",
};

/// The fixture's file, fetched if it isn't kept yet.
pub async fn fetch(f: &Fixture<'_>) -> PathBuf {
    fetch_into(&kept_in(), f).await.unwrap_or_else(|e| panic!("{e}"))
}

/// [`fetch`], kept in `dir`. Bytes that aren't the hash are refused, and not kept.
pub async fn fetch_into(dir: &Path, f: &Fixture<'_>) -> Result<PathBuf, String> {
    keep(dir, f, None, QUIET).await
}

/// The head's file, fetched if it isn't kept yet.
pub async fn fetch_head(h: &Head<'_>) -> PathBuf {
    fetch_head_into(&kept_in(), h).await.unwrap_or_else(|e| panic!("{e}"))
}

/// [`fetch_head`], kept in `dir`: the range asked for, or those bytes of a
/// server's whole file.
pub async fn fetch_head_into(dir: &Path, h: &Head<'_>) -> Result<PathBuf, String> {
    keep(dir, &h.of, Some((h.from, h.bytes)), QUIET).await
}

/// Where fixtures are kept.
fn kept_in() -> PathBuf {
    std::env::var_os("PALANTARR_FIXTURES").map(PathBuf::from).unwrap_or_else(|| repo().join("target/fixtures"))
}

/// `f` (its `head`, from where and how many bytes, where given), kept in
/// `dir` by its hash; given up on when nothing of it comes for `quiet`.
pub async fn keep(dir: &Path, f: &Fixture<'_>, head: Option<(u64, u64)>, quiet: Duration) -> Result<PathBuf, String> {
    let kept = dir.join(f.sha256);
    if kept.is_file() {
        return Ok(kept);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let partial = dir.join(format!(".{}.partial", f.sha256));
    let fetched = download(f.url, head, quiet, &partial).await;
    match fetched {
        Ok(got) if got == f.sha256 => {
            std::fs::rename(&partial, &kept).map_err(|e| format!("{}: {e}", kept.display()))?;
            Ok(kept)
        }
        other => {
            let _ = std::fs::remove_file(&partial);
            Err(match other {
                Ok(got) => format!("{} is {got}, not {}", f.url, f.sha256),
                Err(e) => e,
            })
        }
    }
}

/// Streams `url` (its `head`, as [`keep`] has it) to `to`, answering the
/// bytes' SHA-256.
async fn download(url: &str, head: Option<(u64, u64)>, quiet: Duration, to: &Path) -> Result<String, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{url}: {e}");
    let client = reqwest::Client::builder().read_timeout(quiet).build().map_err(|e| fail(&e))?;
    let mut asked = client.get(url);
    if let Some((from, n)) = head {
        asked = asked.header(reqwest::header::RANGE, format!("bytes={from}-{}", (from + n).saturating_sub(1)));
    }
    let mut res = asked.send().await.and_then(|r| r.error_for_status()).map_err(|e| fail(&e))?;
    let mut file = std::fs::File::create(to).map_err(|e| fail(&e))?;
    let mut hash = Sha256::new();
    let (from, mut left) = head.unwrap_or((0, u64::MAX));
    // A server ignoring the range sends the whole file: what's asked is kept.
    let mut before = if res.status() == reqwest::StatusCode::PARTIAL_CONTENT { 0 } else { from };
    while left > 0
        && let Some(chunk) = res.chunk().await.map_err(|e| fail(&e))?
    {
        let skip = chunk.len().min(usize::try_from(before).unwrap_or(usize::MAX));
        before -= skip as u64;
        let take = &chunk[skip..];
        let take = &take[..take.len().min(usize::try_from(left).unwrap_or(usize::MAX))];
        left -= take.len() as u64;
        hash.update(take);
        file.write_all(take).map_err(|e| fail(&e))?;
    }
    Ok(hex::encode(hash.finalize()))
}
