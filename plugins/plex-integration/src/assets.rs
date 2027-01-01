//! A title's assets: what Plex holds for it, and their bytes.

use async_trait::async_trait;
use palantarr_media_server::assets::{listed_with_poster, subtitle, subtitle_ext, video};
use palantarr_media_server::converted::{self, Converts, MAX_KBPS, MAX_SIZE, Part, converted};
use palantarr_media_server::{Api, admitted, body_text};
use palantarr_sdk::integration::Assets;
use palantarr_sdk::{
    AssetsResponse, MediaAsset,
    runtime::{AssetSource, PluginError, asset_parts},
};
use palantarr_titles::media_type::SERIES;
use serde_json::json;

use crate::{
    Config, Plex,
    upstream::{Envelope, MetadataList, PlexMeta, PlexPart, PlexStream, external_ids_of, is_rating_key, media_type_of},
};

#[async_trait]
impl Assets for Plex {
    async fn assets(&self, c: &Config, _media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        let Some(meta) = self.fetch_meta(c, item_id).await? else {
            return Ok(AssetsResponse::default());
        };
        let assets = match media_type_of(&meta.kind) {
            Some(SERIES) => self.episodes(c, item_id).await?.iter().flat_map(files_of).collect(),
            _ => files_of(&meta),
        };
        let poster = own(meta.thumb.as_deref()).map(|_| format!("art:{item_id}:thumb"));
        Ok(listed_with_poster(assets, poster, item_id))
    }

    async fn asset(&self, c: &Config, asset_id: &str, range: Option<&str>) -> Result<AssetSource, PluginError> {
        if let Some(([rk, mi, pi], part)) = converted::asked(asset_id)? {
            return converted::answered(&Live { plex: self, c, rk, mi, pi }, part).await;
        }
        let (path, fallback_ct) = match asset_parts(asset_id)?.as_slice() {
            ["part", rk, mi, pi] => {
                let part = self.part(c, rk, mi, pi).await?;
                let key = own(part.key.as_deref()).ok_or_else(|| PluginError::BadRequest("no such part".into()))?;
                (key.to_owned(), "application/octet-stream")
            }
            ["sub", rk, mi, pi, si] => {
                let si: usize = si.parse().map_err(|_| PluginError::BadRequest("bad stream index".into()))?;
                let part = self.part(c, rk, mi, pi).await?;
                let key = part
                    .streams
                    .into_iter()
                    .nth(si)
                    .and_then(|s| subtitle_key(&s).map(str::to_owned))
                    .ok_or_else(|| PluginError::BadRequest("no such subtitle".into()))?;
                (key, "text/plain; charset=utf-8")
            }
            ["art", rk, "thumb"] if !rk.is_empty() && rk.chars().all(|ch| ch.is_ascii_digit()) => {
                (format!("/library/metadata/{rk}/thumb"), "image/jpeg")
            }
            ["meta", rk] => {
                let meta = self.fetch_meta(c, rk).await?.ok_or_else(|| PluginError::BadRequest("not found".into()))?;
                return AssetSource::json(&json!({
                    "id": meta.rating_key,
                    "title": meta.title,
                    "year": meta.year,
                    "summary": meta.summary,
                    "external_ids": external_ids_of(&meta),
                }));
            }
            _ => return Err(PluginError::BadRequest(format!("unknown asset id {asset_id:?}"))),
        };
        let url = format!("{}/{}", c.url, path.trim_start_matches('/'));
        Ok(AssetSource::fetch(self.http.get(url).header("X-Plex-Token", &c.token), range, fallback_ct))
    }
}

/// The files of `meta`, a film or an episode: each as it is, converted as
/// it plays, and its own subtitles.
fn files_of(meta: &PlexMeta) -> Vec<MediaAsset> {
    let rk = &meta.rating_key;
    let mut assets = Vec::new();
    for (mi, med) in meta.media.iter().enumerate() {
        for (pi, part) in med.parts.iter().enumerate() {
            if own(part.key.as_deref()).is_some() {
                let ext = part.container.as_deref().unwrap_or("mkv");
                let file = video(format!("part:{rk}:{mi}:{pi}"), part.file.as_deref(), ext, &meta.title, part.size);
                let live = converted(format!("live:{rk}:{mi}:{pi}"), &file);
                assets.extend([file, live]);
            }
            for (si, st) in part.streams.iter().enumerate() {
                if subtitle_key(st).is_some() {
                    let id = format!("sub:{rk}:{mi}:{pi}:{si}");
                    let ext = subtitle_ext(st.codec.as_deref());
                    assets.push(subtitle(id, &meta.title, st.language_code.clone(), ext));
                }
            }
        }
    }
    assets
}

/// Where Plex converts what plays.
const TRANSCODE: &str = "video/:/transcode/universal";

/// Title `rk`'s media `mi`'s part `pi`, converted as it plays: what a
/// browser plays of it is left as it is, the rest converted.
struct Live<'a> {
    plex: &'a Plex,
    c: &'a Config,
    rk: &'a str,
    mi: &'a str,
    pi: &'a str,
}

#[async_trait]
impl Converts for Live<'_> {
    async fn answer(&self, session: &str, name: Option<&str>) -> Result<AssetSource, PluginError> {
        let (plex, c) = (self.plex, self.c);
        let at = plex.api_url(c, &format!("{TRANSCODE}/session/{session}/base/{}", name.unwrap_or("index.m3u8")));
        let req = plex.http.get(at).header("X-Plex-Token", &c.token);
        if name.is_some() {
            return Ok(AssetSource::fetch(req, None, "video/mp2t"));
        }
        let said = body_text(admitted(req.send().await.map_err(PluginError::upstream)?, plex.api(c).refused)?)?;
        converted::playlist(&said, |address| {
            let name = address.split('?').next().and_then(|path| path.rsplit('/').next()).unwrap_or_default();
            let piece = format!("{session}/{name}");
            Part::of(&piece).map_err(|_| PluginError::Upstream("a playlist not as Plex's are".into()))?;
            Ok(name.to_owned())
        })
    }

    async fn begin(&self) -> Result<String, PluginError> {
        let Live { plex, c, rk, mi, pi } = *self;
        let session = converted::new_session();
        plex.part(c, rk, mi, pi).await?;
        let (width, height) = MAX_SIZE;
        let query = [
            ("path", format!("/library/metadata/{rk}")),
            ("mediaIndex", mi.to_owned()),
            ("partIndex", pi.to_owned()),
            ("protocol", "hls".into()),
            ("directPlay", "0".into()),
            ("directStream", "1".into()),
            ("directStreamAudio", "1".into()),
            ("fastSeek", "1".into()),
            ("subtitles", "none".into()),
            ("maxVideoBitrate", MAX_KBPS.to_string()),
            ("videoResolution", format!("{width}x{height}")),
            ("session", session.clone()),
            ("X-Plex-Session-Identifier", session.clone()),
            ("X-Plex-Client-Identifier", session.clone()),
            ("X-Plex-Product", "palantarr".into()),
            ("X-Plex-Platform", "Chrome".into()),
        ];
        let at = plex.api_url(c, &format!("{TRANSCODE}/start.m3u8"));
        let begun = plex.http.get(at).query_pairs(&query).header("X-Plex-Token", &c.token).send().await;
        body_text(admitted(begun.map_err(PluginError::upstream)?, plex.api(c).refused)?)?;
        Ok(session)
    }
}

impl Plex {
    /// Title `rk`'s media `mi`'s part `pi`, by the indexes an asset id gives.
    async fn part(&self, c: &Config, rk: &str, mi: &str, pi: &str) -> Result<PlexPart, PluginError> {
        let mi: usize = mi.parse().map_err(|_| PluginError::BadRequest("bad media index".into()))?;
        let pi: usize = pi.parse().map_err(|_| PluginError::BadRequest("bad part index".into()))?;
        let meta = self.fetch_meta(c, rk).await?.ok_or_else(|| PluginError::BadRequest("not found".into()))?;
        meta.media
            .into_iter()
            .nth(mi)
            .and_then(|m| m.parts.into_iter().nth(pi))
            .ok_or_else(|| PluginError::BadRequest("no such part".into()))
    }

    /// The episodes of the show `rating_key`, in order.
    async fn episodes(&self, c: &Config, rating_key: &str) -> Result<Vec<PlexMeta>, PluginError> {
        let list: Option<Envelope<MetadataList>> =
            self.find(c, &format!("library/metadata/{rating_key}/allLeaves"), &[]).await?;
        Ok(list.map(|l| l.container.metadata).unwrap_or_default())
    }

    /// The title `rating_key`, if Plex has it.
    pub(crate) async fn fetch_meta(&self, c: &Config, rating_key: &str) -> Result<Option<PlexMeta>, PluginError> {
        if !is_rating_key(rating_key) {
            return Err(PluginError::BadRequest("invalid Plex rating key".into()));
        }
        let list: Option<Envelope<MetadataList>> =
            self.find(c, &format!("library/metadata/{rating_key}"), &[("includeGuids", "1".into())]).await?;
        Ok(list.and_then(|l| l.container.metadata.into_iter().next()))
    }
}

/// A part's or stream's key when it has one of its own: Plex leaves it out,
/// or blank, for what has no file to fetch.
fn own(key: Option<&str>) -> Option<&str> {
    key.filter(|k| !k.is_empty())
}

/// A stream's key when it is a subtitle (Plex's stream type 3) with a file
/// of its own: what is listed, and all a `sub:` asset serves.
fn subtitle_key(stream: &PlexStream) -> Option<&str> {
    own(stream.key.as_deref()).filter(|_| stream.stream_type == Some(3))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_media_server::testing;
    use palantarr_sdk::testing::{Answer, Upstream};

    use palantarr_sdk::AssetRole;

    use super::*;

    #[tokio::test]
    async fn lists_and_streams_plex_assets_over_mock_http() {
        let up = Upstream::start(|asked| {
            if asked.is("GET", "/library/metadata/42/thumb") {
                Answer::text("application/json", "POSTERBYTES")
            } else if asked.is("GET", "/library/metadata/42") {
                Answer::json(json!({
                    "MediaContainer": {
                        "Metadata": [{
                            "ratingKey": "42",
                            "type": "movie",
                            "title": "Arrival",
                            "year": 2016,
                            "thumb": "/library/metadata/42/thumb",
                            "Media": [{
                                "Part": [{
                                    "key": "/library/parts/99/file.mkv",
                                    "file": "/movies/Arrival.2016.mkv",
                                    "container": "mkv",
                                    "size": 2048,
                                    "Stream": [{
                                        "streamType": 3,
                                        "key": "/library/streams/77",
                                        "languageCode": "eng",
                                        "codec": "srt"
                                    }]
                                }]
                            }]
                        }]
                    }
                }))
            } else if asked.is("GET", "/library/parts/99/file.mkv") {
                Answer::text("application/json", "PLEXMOVIE")
            } else if asked.is("GET", "/library/streams/77") {
                Answer::text("application/json", "SUBDATA")
            } else {
                Answer::text("application/json", "{}").with_status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = Plex::default();
        let cfg = Config { url, token: "t".into(), public_url: None, media_root: None };
        let res = plugin.assets(&cfg, "movie", "42").await.unwrap();
        assert_eq!(res.assets.len(), 5);
        assert_eq!(res.assets[0].role, AssetRole::Primary);
        assert_eq!(res.assets[0].filename, "Arrival.2016.mkv");
        assert_eq!(res.assets[1].converts.as_ref(), Some(&res.assets[0].id));
        assert_eq!(res.assets[2].role, AssetRole::Subtitle);
        assert_eq!(res.assets[3].role, AssetRole::Artwork);
        assert_eq!(res.assets[4].role, AssetRole::Metadata);

        assert_eq!(palantarr_sdk::testing::asset_bytes(&plugin, &cfg, &res.assets[0].id).await, b"PLEXMOVIE");
        assert_eq!(palantarr_sdk::testing::asset_bytes(&plugin, &cfg, &res.assets[2].id).await, b"SUBDATA");
        assert_eq!(palantarr_sdk::testing::asset_bytes(&plugin, &cfg, &res.assets[3].id).await, b"POSTERBYTES");
        assert!(
            String::from_utf8_lossy(&palantarr_sdk::testing::asset_bytes(&plugin, &cfg, &res.assets[4].id).await)
                .contains("Arrival")
        );
    }

    /// A show has no file of its own.
    #[tokio::test]
    async fn a_shows_files_are_its_episodes_in_their_order() {
        let up = Upstream::start(|asked| {
            let episode = |rk: &str| {
                let part =
                    json!({ "key": format!("/library/parts/{rk}/file.mkv"), "file": format!("/tv/Dark/{rk}.mkv") });
                json!({ "ratingKey": rk, "type": "episode", "title": rk, "Media": [{ "Part": [part] }] })
            };
            let titles = match asked.path.as_str() {
                "/library/metadata/5" => json!([{ "ratingKey": "5", "type": "show", "title": "Dark" }]),
                "/library/metadata/5/allLeaves" => json!([episode("51"), episode("52")]),
                _ => return Answer::status(404),
            };
            Answer::json(json!({ "MediaContainer": { "Metadata": titles } }))
        })
        .await;
        let cfg = Config { url: up.url().into(), token: "t".into(), public_url: None, media_root: None };
        let listed = Plex::default().assets(&cfg, "series", "5").await.unwrap().assets;
        let ids: Vec<_> = listed.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["part:51:0:0", "live:51:0:0", "part:52:0:0", "live:52:0:0", "meta:5"]);
        assert_eq!(listed[2].filename, "52.mkv");
    }

    /// A Plex holding title 42 (two parts, the first with a video stream
    /// that has a key and two subtitles, one of them embedded; the second
    /// with no file of its own) and no title 7; and the config that reaches it.
    async fn plex() -> (Upstream, Config) {
        let up = Upstream::start(|asked| {
            if asked.header("x-plex-token") != Some("t") {
                Answer::status(401)
            } else if asked.is("GET", "/library/metadata/42/thumb") {
                Answer::text("image/png", "POSTER")
            } else if asked.is("GET", "/library/metadata/42") {
                Answer::json(json!({ "MediaContainer": { "Metadata": [{
                    "ratingKey": "42",
                    "type": "movie",
                    "title": "Arrival",
                    "year": 2016,
                    "summary": "Linguists meet visitors.",
                    "Guid": [{ "id": "tmdb://329865" }, { "id": "imdb://tt2543164" }],
                    "Media": [{ "Part": [
                        { "key": "/library/parts/99/file.mkv", "Stream": [
                            { "streamType": 1, "key": "/library/streams/76", "codec": "h264" },
                            { "streamType": 3, "key": "/library/streams/77", "codec": "srt" },
                            { "streamType": 3, "codec": "pgs" },
                            { "streamType": 3, "key": "", "codec": "srt" }
                        ] },
                        { "file": "/movies/Arrival.extra.mkv" },
                        { "key": "", "file": "/movies/Arrival.blank.mkv" }
                    ] }]
                }] } }))
            } else if asked.is("GET", "/library/metadata/7") {
                Answer::json(json!({ "MediaContainer": { "Metadata": [] } }))
            } else if asked.is("GET", "/library/parts/99/file.mkv") {
                let range = asked.header("range").unwrap_or("whole").to_owned();
                Answer::text("video/x-matroska", format!("PART {range}"))
            } else if asked.is("GET", "/library/streams/77") {
                Answer::text("text/srt", "SUBTITLE")
            } else if asked.is("GET", "/video/:/transcode/universal/start.m3u8") {
                assert!(asked.query.contains("protocol=hls"), "{}", asked.query);
                Answer::text("application/vnd.apple.mpegurl", "#EXTM3U\nsession/x/base/index.m3u8\n")
            } else if asked.path.starts_with("/video/:/transcode/universal/session/p") {
                let list = "#EXTM3U\n#EXTINF:3,\n00000.ts\n#EXT-X-ENDLIST\n";
                Answer::text("video/mp2t", if asked.path.ends_with("/base/index.m3u8") { list } else { "PIECE" })
            } else {
                Answer::status(404)
            }
        })
        .await;
        let cfg = Config { url: up.url().into(), token: "t".into(), public_url: None, media_root: None };
        (up, cfg)
    }

    /// Why Plex's plugin refuses the asset `id`: held to it refusing it as a
    /// bad request.
    async fn refused(plugin: &Plex, cfg: &Config, id: &str) -> String {
        match plugin.asset(cfg, id, None).await {
            Err(PluginError::BadRequest(why)) => why,
            Err(other) => panic!("{id}: refused otherwise: {other}"),
            Ok(_) => panic!("{id}: served"),
        }
    }

    #[tokio::test]
    async fn a_converted_part_is_a_session_of_plexs_and_its_pieces() {
        let (_up, cfg) = plex().await;
        let plugin = Plex::default();
        let live = async |part: &str| testing::part(&plugin, &cfg, "live:42:0:0", part).await;
        let start = live("index.m3u8").await;
        let playlist = start.lines().last().unwrap();
        assert_eq!(live(playlist).await, "#EXTM3U\n#EXTINF:3,\n00000.ts\n#EXT-X-ENDLIST\n");
        let session = playlist.strip_suffix("/index.m3u8").unwrap();
        assert_eq!(live(&format!("{session}/00000.ts")).await, "PIECE");
        let all: serde_json::Value = serde_json::from_str(&live("parts.json").await).unwrap();
        assert_eq!(all["parts"], json!(["index.m3u8", "00000.ts"]));
        assert_eq!(live(&format!("{}/00000.ts", all["under"].as_str().unwrap())).await, "PIECE", "asked for under it");
        for not in ["part:42:0:0/index.m3u8", "live:42:0:0/../x.ts", "live:42:0:9/index.m3u8"] {
            refused(&plugin, &cfg, not).await;
        }
    }

    #[tokio::test]
    async fn a_part_is_its_file_fetched_with_the_token_and_any_range() {
        let (_up, cfg) = plex().await;
        let plugin = Plex::default();
        let mut passed_on = plugin.asset(&cfg, "part:42:0:0", None).await.unwrap().stream().await.unwrap();
        assert_eq!(passed_on.chunks.recv().await.unwrap().unwrap(), b"PART whole");
        let ranged = plugin.asset(&cfg, "part:42:0:0", Some("bytes=0-3")).await.unwrap().bytes().await.unwrap();
        assert_eq!(ranged.bytes, b"PART bytes=0-3");
        assert_eq!(ranged.content_type, "video/x-matroska");
    }

    #[tokio::test]
    async fn a_part_refused_for_bad_indexes_or_none_there() {
        let (_up, cfg) = plex().await;
        let plugin = Plex::default();
        assert_eq!(refused(&plugin, &cfg, "part:42:x:0").await, "bad media index");
        assert_eq!(refused(&plugin, &cfg, "part:42:0:x").await, "bad part index");
        assert_eq!(refused(&plugin, &cfg, "part:42:1:0").await, "no such part");
        assert_eq!(refused(&plugin, &cfg, "part:42:0:9").await, "no such part");
        // In the title, but no file of its own: Plex's key is missing or blank.
        assert_eq!(refused(&plugin, &cfg, "part:42:0:1").await, "no such part");
        assert_eq!(refused(&plugin, &cfg, "part:42:0:2").await, "no such part");
        assert_eq!(refused(&plugin, &cfg, "part:7:0:0").await, "not found");
        assert_eq!(refused(&plugin, &cfg, "part:abc:0:0").await, "invalid Plex rating key");
    }

    #[tokio::test]
    async fn a_subtitle_is_its_stream_fetched() {
        let (_up, cfg) = plex().await;
        let plugin = Plex::default();
        assert_eq!(palantarr_sdk::testing::asset_bytes(&plugin, &cfg, "sub:42:0:0:1").await, b"SUBTITLE");
    }

    #[tokio::test]
    async fn a_subtitle_refused_for_bad_indexes_or_no_stream_of_its_own() {
        let (_up, cfg) = plex().await;
        let plugin = Plex::default();
        assert_eq!(refused(&plugin, &cfg, "sub:42:0:0:x").await, "bad stream index");
        assert_eq!(refused(&plugin, &cfg, "sub:42:x:0:1").await, "bad media index");
        assert_eq!(refused(&plugin, &cfg, "sub:42:0:x:1").await, "bad part index");
        assert_eq!(refused(&plugin, &cfg, "sub:42:0:5:1").await, "no such part");
        // Not a subtitle, though it has a key.
        assert_eq!(refused(&plugin, &cfg, "sub:42:0:0:0").await, "no such subtitle");
        // Embedded (no key of its own, or a blank one), or past the last.
        assert_eq!(refused(&plugin, &cfg, "sub:42:0:0:2").await, "no such subtitle");
        assert_eq!(refused(&plugin, &cfg, "sub:42:0:0:3").await, "no such subtitle");
        assert_eq!(refused(&plugin, &cfg, "sub:42:0:0:9").await, "no such subtitle");
        assert_eq!(refused(&plugin, &cfg, "sub:7:0:0:0").await, "not found");
    }

    #[tokio::test]
    async fn artwork_is_the_titles_thumb_for_a_rating_key_only() {
        let (up, cfg) = plex().await;
        let plugin = Plex::default();
        let art = plugin.asset(&cfg, "art:42:thumb", None).await.unwrap().bytes().await.unwrap();
        assert_eq!(art.bytes, b"POSTER");
        assert_eq!(art.content_type, "image/png", "Plex's own type, when it says");
        let asked = up.asked().len();
        assert_eq!(refused(&plugin, &cfg, "art:abc:thumb").await, "unknown asset id \"art:abc:thumb\"");
        assert_eq!(refused(&plugin, &cfg, "art:42:banner").await, "unknown asset id \"art:42:banner\"");
        assert_eq!(up.asked().len(), asked, "refused without asking Plex");
    }

    #[tokio::test]
    async fn metadata_is_what_plex_says_of_the_title_as_json() {
        let (_up, cfg) = plex().await;
        let plugin = Plex::default();
        let meta = plugin.asset(&cfg, "meta:42", None).await.unwrap().bytes().await.unwrap();
        assert_eq!(meta.content_type, "application/json");
        let meta: serde_json::Value = serde_json::from_slice(&meta.bytes).unwrap();
        assert_eq!(
            meta,
            json!({
                "id": "42",
                "title": "Arrival",
                "year": 2016,
                "summary": "Linguists meet visitors.",
                "external_ids": { "tmdb": "329865", "imdb": "tt2543164" },
            })
        );
        assert_eq!(refused(&plugin, &cfg, "meta:7").await, "not found");
        assert_eq!(refused(&plugin, &cfg, "meta:abc").await, "invalid Plex rating key");
    }

    #[tokio::test]
    async fn an_id_of_no_kind_it_serves_is_unknown() {
        let (up, cfg) = plex().await;
        let plugin = Plex::default();
        for id in ["cover:42", "part:42:0", "sub:42:0:0", "meta", "meta:42:x", "part:../etc:0:0"] {
            assert!(refused(&plugin, &cfg, id).await.starts_with("unknown asset id"), "{id}");
        }
        assert!(up.asked().is_empty(), "refused without asking Plex");
    }
}
