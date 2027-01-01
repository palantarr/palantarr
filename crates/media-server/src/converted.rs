//! A title converted as it plays, for a browser that can't play its file:
//! an HLS playlist and its parts, as a server's transcoder answers them,
//! none of the server's own addresses or credentials in them.

use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use palantarr_sdk::{
    AssetParts, AssetRole, MediaAsset,
    plugin::AssetBytes,
    runtime::{AssetSource, PluginError, asset_parts},
};

use crate::assets::{checked_id, file};

const PLAYLIST: &str = "application/vnd.apple.mpegurl";
/// The most a conversion asks for, in kbit/s, and its picture's size:
/// what a browser anywhere on a home network plays.
pub const MAX_KBPS: u32 = 8_000;
pub const MAX_SIZE: (u32, u32) = (1920, 1080);

/// `of`, converted as it plays, under `id`.
pub fn converted(id: String, of: &MediaAsset) -> MediaAsset {
    let name = format!("{} (converted)", of.filename);
    MediaAsset { converts: Some(of.id.clone()), keepable: true, ..file(id, AssetRole::Primary, name, PLAYLIST, None) }
}

/// What `asset_id` asks of a conversion (`live:<ids>/<part>`): of which
/// one, by the `N` ids after `live`. None, if it's no part's id.
pub fn asked<const N: usize>(asset_id: &str) -> Result<Option<([&str; N], Part<'_>)>, PluginError> {
    let Some((id, part)) = asset_id.split_once('/') else { return Ok(None) };
    let ids = asset_parts(id)?;
    match ids.split_first() {
        Some((&"live", ids)) if ids.len() == N => {
            let ids = std::array::from_fn(|n| ids[n]);
            Ok(Some((ids, Part::of(part)?)))
        }
        _ => Err(PluginError::BadRequest(format!("{id:?} has no parts"))),
    }
}

/// What's asked of a conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    /// Its first playlist: a session begins.
    Start,
    /// What its parts are, to keep them all ([`all`]): a session begins.
    All,
    /// The parts of `session`'s, in order.
    Playlist { session: &'a str },
    /// One of them, by the name its playlist was given ([`playlist`]).
    Piece { session: &'a str, name: &'a str },
}

impl<'a> Part<'a> {
    /// What `part`, of an asset's id's end, asks for.
    pub fn of(part: &'a str) -> Result<Self, PluginError> {
        if part == "index.m3u8" {
            return Ok(Part::Start);
        }
        if part == AssetParts::NAME {
            return Ok(Part::All);
        }
        let (session, name) = part.split_once('/').ok_or_else(|| unknown(part))?;
        let session = checked_id(session, "session")?;
        if name == "index.m3u8" {
            return Ok(Part::Playlist { session });
        }
        let plain = name.split('.').all(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        if plain { Ok(Part::Piece { session, name }) } else { Err(unknown(part)) }
    }
}

fn unknown(part: &str) -> PluginError {
    PluginError::BadRequest(format!("no part {part:?} of a converted title"))
}

/// One title a server converts as it plays.
#[async_trait]
pub trait Converts {
    /// Has the server begin a session, where it must be told: its name.
    async fn begin(&self) -> Result<String, PluginError> {
        Ok(new_session())
    }

    /// `session`'s `piece`, by the name its playlist was given; with none,
    /// that [`playlist`].
    async fn answer(&self, session: &str, piece: Option<&str>) -> Result<AssetSource, PluginError>;
}

/// `part` of `title`.
pub async fn answered(title: &(impl Converts + Sync), part: Part<'_>) -> Result<AssetSource, PluginError> {
    match part {
        Part::Start => Ok(start(&title.begin().await?)),
        Part::All => {
            let session = title.begin().await?;
            all(&session, title.answer(&session, None).await?).await
        }
        Part::Playlist { session } => title.answer(session, None).await,
        Part::Piece { session, name } => title.answer(session, Some(name)).await,
    }
}

/// A session's name, each its own.
pub fn new_session() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("p{:x}", now.as_nanos())
}

/// The answer to [`Part::Start`]: `session`'s playlist is the one to play.
fn start(session: &str) -> AssetSource {
    let bandwidth = MAX_KBPS * 1000;
    said(format!("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH={bandwidth}\n{session}/index.m3u8\n"))
}

/// The server's playlist `text`, each part's address as `named` gives it.
pub fn playlist(text: &str, named: impl Fn(&str) -> Result<String, PluginError>) -> Result<AssetSource, PluginError> {
    if !text.starts_with("#EXTM3U") {
        return Err(PluginError::Upstream("it answered no playlist".into()));
    }
    let mut out = String::with_capacity(text.len());
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            out.push_str(line);
        } else {
            out.push_str(&named(line)?);
        }
        out.push('\n');
    }
    Ok(said(out))
}

/// The answer to [`Part::All`]: `session`'s parts, off its `playlist` as
/// [`playlist`] answers it. One not ended yet, or that names something
/// beside its pieces, can't be kept whole.
async fn all(session: &str, playlist: AssetSource) -> Result<AssetSource, PluginError> {
    let text = playlist.bytes().await?.bytes;
    let text = String::from_utf8_lossy(&text);
    let (said, pieces): (Vec<&str>, Vec<&str>) =
        text.lines().filter(|l| !l.is_empty()).partition(|l| l.starts_with('#'));
    if !said.contains(&"#EXT-X-ENDLIST") || pieces.is_empty() || said.iter().any(|l| l.contains("URI=")) {
        return Err(PluginError::Upstream("its playlist doesn't name every part, so it can't be kept".into()));
    }
    let parts = std::iter::once("index.m3u8").chain(pieces).map(str::to_owned).collect();
    AssetSource::json(&AssetParts { under: session.to_owned(), parts })
}

fn said(text: String) -> AssetSource {
    AssetSource::Ready(AssetBytes::new(PLAYLIST, text.into_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_the_start_a_playlist_or_a_piece_and_nothing_else() {
        assert_eq!(Part::of("index.m3u8").unwrap(), Part::Start);
        assert_eq!(Part::of("parts.json").unwrap(), Part::All);
        assert_eq!(Part::of("p1/index.m3u8").unwrap(), Part::Playlist { session: "p1" });
        assert_eq!(Part::of("p1/0-0-60.ts").unwrap(), Part::Piece { session: "p1", name: "0-0-60.ts" });
        for not in ["", "p1", "p1/", "../index.m3u8", "p1/../x.ts", "p1/a/b.ts", "p1/a?b=c", "p1/a%2Fb", "p1/..ts"] {
            assert!(matches!(Part::of(not), Err(PluginError::BadRequest(_))), "{not}");
        }
    }

    #[test]
    fn a_conversion_is_asked_by_its_ids_and_a_part() {
        assert_eq!(asked::<2>("live:a:b/index.m3u8").unwrap(), Some((["a", "b"], Part::Start)));
        assert_eq!(asked::<2>("live:a:b").unwrap(), None);
        for not in ["live:a/index.m3u8", "live:a:b:c/index.m3u8", "file:a:b/index.m3u8", "live:a:b/x", "live:a:../x/y"]
        {
            assert!(matches!(asked::<2>(not), Err(PluginError::BadRequest(_))), "{not}");
        }
    }

    #[tokio::test]
    async fn a_playlist_names_only_its_own_parts() {
        let theirs = "#EXTM3U\r\n#EXTINF:6.0,\r\nhls1/main/0.ts?api_key=secret\r\n#EXT-X-ENDLIST\r\n";
        let ours = playlist(theirs, |_| Ok("0.ts".into())).unwrap().bytes().await.unwrap();
        assert_eq!(ours.bytes, b"#EXTM3U\n#EXTINF:6.0,\n0.ts\n#EXT-X-ENDLIST\n");
        assert_eq!(ours.content_type, PLAYLIST);
        assert!(playlist("<html>", |_| Ok(String::new())).is_err());
    }

    #[tokio::test]
    async fn every_part_is_listed_only_of_a_playlist_that_names_them_all() {
        let of = async |text: &str| all("p1", said(text.to_owned())).await;
        let listed = of("#EXTM3U\n#EXTINF:3.0,\n0.ts\n1.ts\n#EXT-X-ENDLIST\n").await.unwrap().bytes().await.unwrap();
        let listed: AssetParts = serde_json::from_slice(&listed.bytes).unwrap();
        assert_eq!(
            (listed.under.as_str(), listed.parts),
            ("p1", ["index.m3u8", "0.ts", "1.ts"].map(String::from).into())
        );
        for not in ["#EXTM3U\n0.ts\n", "#EXTM3U\n#EXT-X-ENDLIST\n", "#EXT-X-MAP:URI=\"i.mp4\"\n0.m4s\n#EXT-X-ENDLIST\n"]
        {
            assert!(of(not).await.is_err(), "{not}");
        }
    }
}
