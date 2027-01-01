//! A cover for a title nobody made one for: the picture its disc brings, or
//! else a frame of its video (`player/still.c`). Resolving one says only
//! that it can be had, and nothing is opened until its image is asked for.

use std::{path::Path, time::Duration};

use palantarr_sdk::{
    ArtworkLookup, ArtworkMatch, ArtworkRole, FromPlugin, IMAGE_MAX_BYTES, ItemRef, content_types,
    http::{decode_component, encode_component},
    image_ref,
    runtime::{self, ImageResponse, PluginError},
};
use palantarr_session_program::{
    library,
    process::{self, Folder},
};
use palantarr_titles::disc::{is_disc, is_library_video};
use tokio::{process::Child, sync::Mutex};

use crate::{disc, disc::Disc, player};

/// The first segment of a cover's reference: the title's plugin, media type
/// and id after it.
const PREFIX: &str = "still";
/// How long one may take, its player's own limit and a little (`ALL_MS`).
const MADE_IN: Duration = Duration::from_secs(14);
/// How long one waits for its turn: with [`MADE_IN`], less than the server
/// waits for an image.
const TURN_IN: Duration = Duration::from_secs(9);

/// The cover `asked` can have: one for a title named, whose file is one the
/// player opens; it yields to any made for it.
pub fn of(asked: &ArtworkLookup) -> ArtworkMatch {
    let opens = |t: &String| t == content_types::VIDEO_DISC || t.starts_with("video/");
    match &asked.item {
        Some(item) if asked.roles.contains(&ArtworkRole::Cover) && asked.asset_types.iter().any(opens) => {
            ArtworkMatch { roles: [(ArtworkRole::Cover, reference(item))].into(), from_file: true, error: None }
        }
        _ => ArtworkMatch::default(),
    }
}

/// The reference of `item`'s cover.
fn reference(item: &FromPlugin<ItemRef>) -> String {
    let named = [&item.plugin, &item.item.media_type, &item.item.item_id].map(|s| encode_component(s));
    image_ref(format!("{PREFIX}/{}", named.join("/")))
}

/// The title whose cover `reference` is; none for another reference.
fn titled(reference: &str) -> Option<FromPlugin<ItemRef>> {
    let mut parts = reference.split('/');
    if parts.next() != Some(PREFIX) {
        return None;
    }
    let (plugin, media_type, id) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || [plugin, media_type, id].contains(&"") {
        return None;
    }
    let item = ItemRef::new(decode_component(media_type), decode_component(id));
    Some(FromPlugin { plugin: decode_component(plugin), item })
}

/// Covers are made one at a time, whoever asks: each decodes video.
#[derive(Default)]
pub struct Turn(Mutex<()>);

impl Turn {
    /// The cover `reference` names, made now from its title's file under
    /// `media_root`: only one its plugin lists is opened. None for a user,
    /// who has it from the title's own plugin, as they may see it.
    pub async fn image(&self, reference: &str, media_root: &Path) -> Result<Option<ImageResponse>, PluginError> {
        let Some(item) = titled(reference).filter(|_| runtime::caller().is_none()) else { return Ok(None) };
        let found = library::title(&library::host()?, &item).await?;
        let file = library::files_of(&found, &item.item.parts).find(|f| is_library_video(Path::new(&f.name)));
        let Some(file) = file else { return Ok(None) };
        let video = Disc::Here(disc::find(media_root, file).await?);
        if is_disc(&file.name) {
            // Part of it may still be seen.
            video.unplayable().await.map_err(PluginError::BadRequest)?;
        }
        let turn = tokio::time::timeout(TURN_IN, self.0.lock()).await;
        let _turn = turn.map_err(|_| PluginError::Upstream("Other covers are being made: ask again later".into()))?;
        tracing::info!(title = %found.title, "making a cover from its file");
        made(&video).await.map(Some)
    }
}

/// The cover the player makes of `video`, in a folder gone with it.
async fn made(video: &Disc) -> Result<ImageResponse, PluginError> {
    let failed = |e: std::io::Error| PluginError::Upstream(format!("The player didn't start: {e}"));
    let folder = player::folder().map_err(failed)?;
    let child = player::still(&video.argument(), &folder).map_err(failed)?;
    taken(child, &folder).await
}

/// The cover `child` was started to leave in `folder`.
async fn taken(child: Child, folder: &Folder) -> Result<ImageResponse, PluginError> {
    process::finished(child, MADE_IN).await.map_err(PluginError::Upstream)?;
    let at = folder.path().join(player::STILL);
    runtime::blocking(move || read(&at)).await.map_err(PluginError::upstream)?
}

/// The cover at `at`: the player opened what's untrusted, so what it left
/// is taken only for what it should be.
fn read(at: &Path) -> Result<ImageResponse, PluginError> {
    let unread = |e: std::io::Error| PluginError::Upstream(format!("The cover made couldn't be read: {e}"));
    let there = std::fs::symlink_metadata(at).map_err(unread)?;
    if !there.is_file() || there.len() > IMAGE_MAX_BYTES as u64 {
        return Err(PluginError::Upstream("The player made something other than a cover".into()));
    }
    Ok(ImageResponse::new("image/jpeg", std::fs::read(at).map_err(unread)?))
}

#[cfg(test)]
mod tests {
    // Test support: a panic is the failure report.
    #![allow(clippy::unwrap_used)]

    use palantarr_probe::testing::{encrypted_units, udf};
    use palantarr_sdk::{
        ArtworkResolveRequest,
        runtime::Plugin as _,
        testing::{FakeServer, TempDir},
    };
    use palantarr_session_program::testing::{put, saying, title_of, words};

    use super::*;
    use crate::Vlc;

    fn asked(id: &str, asset_types: &[&str]) -> ArtworkLookup {
        ArtworkLookup {
            media_type: "a-type".into(),
            roles: vec![ArtworkRole::Cover, ArtworkRole::Backdrop],
            item: Some(FromPlugin { plugin: "shelf".into(), item: ItemRef::new("a-type", id) }),
            asset_types: asset_types.iter().map(|t| (*t).to_owned()).collect(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn a_cover_is_had_for_a_title_named_with_a_file_it_can_play_and_no_other() {
        let video = asked("t1", &["text/plain", "video/x-matroska"]);
        let nameless = ArtworkLookup { item: None, external_ids: [("ref".into(), "1".into())].into(), ..video.clone() };
        let backdrop = ArtworkLookup { roles: vec![ArtworkRole::Backdrop], ..video.clone() };
        let disc = asked("t2", &[content_types::VIDEO_DISC]);
        let items = vec![video, disc, asked("t3", &["application/epub+zip"]), asked("t4", &[]), nameless, backdrop];
        let matched = Vlc::default().artwork_resolve(ArtworkResolveRequest { items }).await.unwrap();
        let covers: Vec<_> = matched.iter().map(|m| m.roles.get(&ArtworkRole::Cover).map(String::as_str)).collect();
        let had = [Some("plugin-image:still/shelf/a-type/t1"), Some("plugin-image:still/shelf/a-type/t2")];
        assert_eq!(covers, [&had[..], &[None; 4]].concat());
        assert!(matched[..2].iter().all(|m| m.from_file && m.roles.len() == 1), "it yields to one made for the title");
        assert!(matched[2..].iter().all(|m| *m == ArtworkMatch::default()));
    }

    #[test]
    fn a_reference_is_its_title_whatever_its_id_is_made_of() {
        for id in ["t1", "a/b", "50% off?", "../..", "é #1"] {
            let item = asked(id, &[]).item.unwrap();
            let reference = reference(&item);
            let own = palantarr_sdk::parse_image_ref(&reference).unwrap();
            assert_eq!(own.split('/').count(), 4, "{own}");
            assert_eq!(titled(own), Some(item));
        }
        for other in ["", "still", "still/shelf/a-type", "still/shelf/a-type/t1/more", "still//a-type/t1", "art/a/b/c"]
        {
            assert_eq!(titled(other), None, "{other}");
        }
    }

    #[tokio::test]
    async fn only_a_title_its_plugin_lists_is_opened_and_only_from_the_media_folder() {
        let (server, tmp) = (FakeServer::start().await, TempDir::new("still-of"));
        put(tmp.path(), "films/Alpha/Alpha.mkv", b"a video");
        put(tmp.path(), "films/Beta/Beta.iso", &udf(&[("BDMV/STREAM/00001.m2ts", &encrypted_units(3))], true));
        put(tmp.path(), "secret.mkv", b"not listed");
        let turn = Turn::default();
        let image = async |item: &FromPlugin<ItemRef>| {
            let reference = reference(item);
            let own = palantarr_sdk::parse_image_ref(&reference).unwrap();
            server.within(turn.image(own, tmp.path())).await.map_err(|e| e.to_string())
        };
        assert_eq!(image(&title_of(&server, &["Notes.txt"])).await, Ok(None), "no video among its files");
        for out in ["../secret.mkv", "/etc/passwd.mkv"] {
            assert!(image(&title_of(&server, &[out])).await.unwrap_err().contains("isn't a path in a library"));
        }
        assert!(image(&title_of(&server, &["Gone/Gone.mkv"])).await.unwrap_err().contains("isn't in"));
        let locked = image(&title_of(&server, &["Beta/Beta.iso"])).await.unwrap_err();
        assert!(locked.contains("This disc can't be played: "), "{locked}");
        // One it would open, had it its player.
        let alpha = title_of(&server, &["Notes.txt", "Alpha/Alpha.mkv"]);
        assert!(image(&alpha).await.unwrap_err().contains("The player didn't start"));
        // A user has it from its own plugin, or not, as they may see it.
        let user = server.acting_for("ada");
        assert_eq!(server.within(user.run(turn.image("still/shelf/a-type/t1", tmp.path()))).await.unwrap(), None);
        assert!(turn.0.try_lock().is_ok(), "the next has its turn");
        assert_eq!(turn.image("art/films/Alpha.mkv", tmp.path()).await.unwrap(), None);
    }

    #[tokio::test]
    async fn what_its_player_leaves_is_the_cover_and_what_stops_it_is_said() {
        let leaves = async |said: &str, cover: Option<&[u8]>| {
            let folder = Folder::new("still-test").unwrap();
            if let Some(cover) = cover {
                std::fs::write(folder.path().join(player::STILL), cover).unwrap();
            }
            taken(saying(&words(said), &folder).unwrap(), &folder).await.map_err(|e| e.to_string())
        };
        let made = leaves("ended ready", Some(b"\xFF\xD8\xFF")).await.unwrap();
        assert_eq!((made.content_type.as_str(), made.body.as_slice()), ("image/jpeg", &b"\xFF\xD8\xFF"[..]));
        assert!(leaves("failed There's nothing to see", None).await.unwrap_err().contains("There's nothing to see"));
        assert!(leaves("ended ready", None).await.unwrap_err().contains("couldn't be read"));
    }
}
