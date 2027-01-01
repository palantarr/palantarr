//! An item's assets: what the server holds for it, and their bytes.

use async_trait::async_trait;
use palantarr_media_server::assets::{is_id, listed_with_poster, subtitle, subtitle_ext, video};
use palantarr_media_server::converted::{self, Converts, MAX_KBPS, MAX_SIZE, converted};
use palantarr_media_server::{Api, Gets, body_text};
use palantarr_sdk::integration::Assets;
use palantarr_sdk::{
    AssetsResponse, MediaAsset,
    runtime::{AssetSource, PluginError, asset_parts},
};
use palantarr_titles::media_type::SERIES;
use serde_json::json;

use crate::{
    Client, Config, ITEM_FIELDS, Server, own_id,
    upstream::{ItemsResponse, ServerItem, external_ids_of, media_type_of},
};

#[async_trait]
impl<S: Server> Assets for Client<S> {
    async fn assets(&self, c: &Config, _media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        let item_id = own_id::<S>(item_id)?;
        let fields = format!("{},MediaSources", ITEM_FIELDS);
        let resp: ItemsResponse =
            self.get(c, &Self::items_path(c), &[("Ids", item_id.into()), ("Fields", fields)]).await?;
        let Some(item) = resp.items.into_iter().next() else {
            return Ok(AssetsResponse::default());
        };
        let mut assets = vec![];
        if media_type_of(&item.kind) == Some(SERIES) {
            for episode in self.episodes(c, item_id).await?.iter().filter(|e| !e.media_sources.is_empty()) {
                assets.extend(files_of(episode));
            }
        } else {
            assets.extend(files_of(&item));
        }
        let poster = item.image_tags.contains_key("Primary").then(|| format!("art:{item_id}:Primary"));
        Ok(listed_with_poster(assets, poster, item_id))
    }

    async fn asset(&self, c: &Config, asset_id: &str, range: Option<&str>) -> Result<AssetSource, PluginError> {
        if let Some(([id, src], part)) = converted::asked(asset_id)? {
            let id = own_id::<S>(id)?;
            return converted::answered(&Live { client: self, c, id, src }, part).await;
        }
        let parts = asset_parts(asset_id)?;
        if let Some(id) = parts.get(1) {
            own_id::<S>(id)?;
        }
        let (url, fallback_ct) = match parts.as_slice() {
            ["primary", id] => (format!("{}/Items/{id}/Download", c.url), "application/octet-stream"),
            ["sub", id, src, idx, ext] if idx.parse::<i32>().is_ok() && matches!(*ext, "srt" | "ass" | "vtt") => {
                (format!("{}/Videos/{id}/{src}/Subtitles/{idx}/Stream.{ext}", c.url), "text/plain; charset=utf-8")
            }
            ["art", id, "Primary"] => (format!("{}/Items/{id}/Images/Primary", c.url), "image/jpeg"),
            ["meta", id] => {
                let resp: ItemsResponse =
                    self.get(c, &Self::items_path(c), &[("Ids", (*id).into()), ("Fields", ITEM_FIELDS.into())]).await?;
                let meta = resp
                    .items
                    .first()
                    .map(|j| {
                        json!({
                            "id": j.id,
                            "title": j.name,
                            "year": j.production_year,
                            "overview": j.overview,
                            "genres": j.genres,
                            "external_ids": external_ids_of(j),
                        })
                    })
                    .unwrap_or_else(|| json!({ "id": id }));
                return AssetSource::json(&meta);
            }
            _ => return Err(PluginError::BadRequest(format!("unknown asset id {asset_id:?}"))),
        };
        Ok(AssetSource::fetch(self.http.get(url).header("Authorization", c.auth_header()), range, fallback_ct))
    }
}

/// The file of `item`, a film or an episode: as it is, converted as it
/// plays, and its own subtitles.
fn files_of(item: &ServerItem) -> Vec<MediaAsset> {
    let item_id = &item.id;
    let src = item.media_sources.first();
    let ext = src
        .and_then(|s| s.container.as_deref())
        .and_then(|ct| ct.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("mkv");
    let path = src.and_then(|s| s.path.as_deref());
    let mut assets = vec![video(format!("primary:{item_id}"), path, ext, &item.name, src.and_then(|s| s.size))];
    let Some(src) = src else { return assets };
    let src_id = src.id.as_deref().unwrap_or(item_id);
    if is_id(src_id) {
        assets.push(converted(format!("live:{item_id}:{src_id}"), &assets[0]));
    }
    for st in src.media_streams.iter().filter(|st| st.kind.eq_ignore_ascii_case("Subtitle") && st.is_external) {
        let ext = subtitle_ext(st.codec.as_deref());
        let id = format!("sub:{item_id}:{src_id}:{}:{ext}", st.index);
        assets.push(subtitle(id, &item.name, st.language.clone(), ext));
    }
    assets
}

impl<S: Server> Client<S> {
    /// The episodes of the series `id`, in order.
    async fn episodes(&self, c: &Config, id: &str) -> Result<Vec<ServerItem>, PluginError> {
        let query = [
            ("ParentId", id.to_owned()),
            ("Recursive", "true".into()),
            ("IncludeItemTypes", "Episode".into()),
            ("Fields", "MediaSources".into()),
            ("SortBy", "ParentIndexNumber,IndexNumber".into()),
        ];
        let resp: ItemsResponse = self.get(c, &Self::items_path(c), &query).await?;
        Ok(resp.items)
    }
}

/// Item `id`'s file `src`, converted as it plays: what a browser plays of
/// it is left as it is (H.264), the rest converted.
struct Live<'a, S> {
    client: &'a Client<S>,
    c: &'a Config,
    id: &'a str,
    src: &'a str,
}

#[async_trait]
impl<S: Server> Converts for Live<'_, S> {
    async fn answer(&self, session: &str, piece: Option<&str>) -> Result<AssetSource, PluginError> {
        let Live { client, c, id, src } = *self;
        let (width, height) = MAX_SIZE;
        let mut query = vec![
            ("DeviceId", "palantarr".to_owned()),
            ("MediaSourceId", src.to_owned()),
            ("PlaySessionId", session.to_owned()),
            ("SegmentContainer", "ts".into()),
            ("SegmentLength", "3".into()),
            ("MinSegments", "1".into()),
            ("VideoCodec", "h264".into()),
            ("h264-profile", "high,main,baseline,constrainedbaseline".into()),
            ("h264-videobitdepth", "8".into()),
            ("VideoBitrate", (MAX_KBPS * 1000).to_string()),
            ("MaxWidth", width.to_string()),
            ("MaxHeight", height.to_string()),
            ("AudioCodec", "aac".into()),
            ("AudioBitrate", "192000".into()),
            ("MaxAudioChannels", "2".into()),
        ];
        query.extend(S::DROP_SUBTITLES.map(|how| ("SubtitleMethod", how.to_owned())));
        let Some(piece) = piece else {
            let at = client.api_url(c, &format!("Videos/{id}/main.m3u8"));
            let req = client.http.get(at).query_pairs(&query);
            return converted::playlist(&body_text(client.send(c, req).await?)?, piece_name::<S>);
        };
        let bad = || PluginError::BadRequest(format!("no part {piece:?}"));
        let of = piece.strip_suffix(".ts").ok_or_else(bad)?.split('-').map(str::parse::<u64>);
        let of = of.collect::<Result<Vec<_>, _>>().map_err(|_| bad())?;
        let (n, at) = match of[..] {
            [n] => (n, None),
            [n, at, ticks] => (n, Some([("runtimeTicks", at), ("actualSegmentLengthTicks", ticks)])),
            _ => return Err(bad()),
        };
        query.extend(at.into_iter().flatten().map(|(k, v)| (k, v.to_string())));
        let req = client.http.get(client.api_url(c, &format!("Videos/{id}/hls1/main/{n}.ts"))).query_pairs(&query);
        Ok(AssetSource::fetch(Client::<S>::sign(c, req), None, "video/mp2t"))
    }
}

/// A piece's name here, from its address in the server's playlist
/// (`hls1/main/3.ts?...`): which it is and, where the server says them, when
/// it starts and how long it is: all it wants back beside what the session was
/// asked with.
fn piece_name<S: Server>(address: &str) -> Result<String, PluginError> {
    let (path, query) = address.split_once('?').unwrap_or((address, ""));
    let said = |name: &str| {
        let value = query.split('&').filter_map(|q| q.split_once('=')).find(|(k, _)| k.eq_ignore_ascii_case(name));
        value.and_then(|(_, v)| v.parse::<u64>().ok())
    };
    let n = path.rsplit('/').next().and_then(|f| f.strip_suffix(".ts")).and_then(|n| n.parse::<u64>().ok());
    match (n, said("runtimeTicks"), said("actualSegmentLengthTicks")) {
        (Some(n), Some(at), Some(ticks)) => Ok(format!("{n}-{at}-{ticks}.ts")),
        (Some(n), None, None) => Ok(format!("{n}.ts")),
        _ => Err(PluginError::Upstream(format!("a playlist not as {}'s are", S::NAME))),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_media_server::testing;
    use palantarr_sdk::AssetRole;
    use palantarr_sdk::testing::{Answer, Upstream};

    use super::*;
    use crate::tests::TestClient;

    #[tokio::test]
    async fn lists_and_streams_jellyfin_assets_over_mock_http() {
        let up = Upstream::start(|asked| {
            let bytes = |body: &str| Answer::text("application/json", body);
            if asked.is("GET", "/Items") && asked.query.starts_with("Ids=jf-1") {
                Answer::json(json!({
                    "Items": [{
                        "Id": "jf-1",
                        "Name": "Dune",
                        "Type": "Movie",
                        "ProductionYear": 2021,
                        "ImageTags": { "Primary": "t1" },
                        "MediaSources": [{
                            "Id": "src1",
                            "Path": "/media/movies/Dune.2021.mkv",
                            "Container": "mkv",
                            "Size": 1024,
                            "MediaStreams": [{
                                "Type": "Subtitle",
                                "Index": 2,
                                "IsExternal": true,
                                "Language": "eng",
                                "Codec": "srt"
                            }]
                        }]
                    }]
                }))
            } else if asked.is("GET", "/Items/jf-1/Download") {
                bytes("MOVIEBYTES")
            } else if asked.is("GET", "/Videos/jf-1/src1/Subtitles/2/Stream.srt") {
                bytes("1\n00:00:01,000 --> 00:00:02,000\nHello\n")
            } else if asked.is("GET", "/Items/jf-1/Images/Primary") {
                bytes("JPEGDATA")
            } else if asked.is("GET", "/Videos/jf-1/main.m3u8") {
                bytes(
                    "#EXTM3U\n#EXTINF:3.0,\nhls1/main/0.ts?ApiKey=k&runtimeTicks=0&actualSegmentLengthTicks=30000000\n\
                     #EXT-X-ENDLIST\n",
                )
            } else if asked.is("GET", "/Videos/jf-1/hls1/main/0.ts") {
                bytes(&asked.query)
            } else {
                bytes("{}").with_status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = TestClient::default();
        let cfg = Config { url, api_key: "k".into(), public_url: None, user_id: None, media_root: None };
        let res = plugin.assets(&cfg, "movie", "jf-1").await.unwrap();
        assert_eq!(res.assets.len(), 5);
        assert_eq!(res.assets[0].role, AssetRole::Primary);
        assert_eq!(res.assets[0].filename, "Dune.2021.mkv");
        assert_eq!(res.assets[1].converts.as_ref(), Some(&res.assets[0].id));
        assert_eq!(res.assets[2].role, AssetRole::Subtitle);
        assert_eq!(res.assets[2].language.as_deref(), Some("eng"));
        assert_eq!(res.assets[3].role, AssetRole::Artwork);
        assert_eq!(res.assets[4].role, AssetRole::Metadata);

        let movie = plugin.asset(&cfg, &res.assets[0].id, None).await.unwrap().bytes().await.unwrap();
        assert_eq!(movie.bytes, b"MOVIEBYTES");
        let sub = plugin.asset(&cfg, &res.assets[2].id, None).await.unwrap().bytes().await.unwrap();
        assert!(String::from_utf8_lossy(&sub.bytes).contains("Hello"));
        let live = async |part: &str| testing::part(&plugin, &cfg, &res.assets[1].id, part).await;
        let start = live("index.m3u8").await;
        let playlist = start.lines().last().unwrap();
        let pieces = live(playlist).await;
        assert_eq!(pieces, "#EXTM3U\n#EXTINF:3.0,\n0-0-30000000.ts\n#EXT-X-ENDLIST\n", "and no key of Jellyfin's");
        let all: serde_json::Value = serde_json::from_str(&live("parts.json").await).unwrap();
        assert_eq!(all["parts"], json!(["index.m3u8", "0-0-30000000.ts"]));
        assert_eq!(live(&format!("{}/index.m3u8", all["under"].as_str().unwrap())).await, pieces, "asked for under it");
        let session = playlist.strip_suffix("/index.m3u8").unwrap();
        let piece = live(&format!("{session}/0-0-30000000.ts")).await;
        assert!(piece.contains(&format!("PlaySessionId={session}")) && piece.contains("runtimeTicks=0"), "{piece}");
        for not in ["live:jf-1:src1/s/1-2.ts", "primary:jf-1/index.m3u8", "live:jf-1:src1/../x"] {
            assert!(matches!(plugin.asset(&cfg, not, None).await, Err(PluginError::BadRequest(_))), "{not}");
        }
        let meta = plugin.asset(&cfg, &res.assets[4].id, None).await.unwrap().bytes().await.unwrap();
        assert!(String::from_utf8_lossy(&meta.bytes).contains("Dune"));
    }

    /// A series has no file of its own: the server answers its download with
    /// an error.
    #[tokio::test]
    async fn a_series_files_are_its_episodes_in_their_order() {
        let up = Upstream::start(|asked| {
            let episode = |id: &str, file: Option<&str>| {
                let sources = file.map(|f| json!({ "Id": id, "Path": f, "Container": "mp4", "Size": 7 }));
                json!({ "Id": id, "Name": id, "Type": "Episode", "MediaSources": sources.iter().collect::<Vec<_>>() })
            };
            if asked.query_value("Ids").as_deref() == Some("s1") {
                Answer::json(json!({ "Items": [
                    { "Id": "s1", "Name": "Dark", "Type": "Series", "ImageTags": { "Primary": "t" } }
                ] }))
            } else if asked.query_value("ParentId").as_deref() == Some("s1")
                && asked.query_value("IncludeItemTypes").as_deref() == Some("Episode")
                && asked.query_value("SortBy").as_deref() == Some("ParentIndexNumber,IndexNumber")
            {
                Answer::json(json!({ "Items": [
                    episode("e1", Some("/tv/Dark/S01E01.mp4")), episode("e2", None), episode("e3", Some("/tv/Dark/S01E03.mp4"))
                ] }))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let cfg =
            Config { url: up.url().into(), api_key: "k".into(), public_url: None, user_id: None, media_root: None };
        let listed = TestClient::default().assets(&cfg, "series", "s1").await.unwrap().assets;
        let said: Vec<_> = listed.iter().map(|a| (a.role, a.id.as_str(), a.filename.as_str())).collect();
        assert_eq!(
            said,
            [
                (AssetRole::Primary, "primary:e1", "S01E01.mp4"),
                (listed[1].role, "live:e1:e1", listed[1].filename.as_str()),
                (AssetRole::Primary, "primary:e3", "S01E03.mp4"),
                (listed[3].role, "live:e3:e3", listed[3].filename.as_str()),
                (AssetRole::Artwork, "art:s1:Primary", "poster.jpg"),
                (AssetRole::Metadata, "meta:s1", "metadata.json"),
            ],
            "the one with no file here left out"
        );
    }
}
