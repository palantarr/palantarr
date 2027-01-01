//! palantarr-plugin-emby-integration: connects palantarr to an Emby media
//! server for movies and series, surfacing artwork, direct Watch links,
//! recently added entries on the Calendar and Home, and search. All but what
//! only Emby does is `palantarr_emby_client`'s.

use palantarr_emby_client::{Client, Server, is_number};

/// The plugin.
pub type Emby = Client<EmbyServer>;

/// What Emby does its own way, as 4.10 does.
#[derive(Default)]
pub struct EmbyServer;

impl Server for EmbyServer {
    const NAME: &'static str = "Emby";
    const SLUG: &'static str = "emby";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const REFUSED: &'static str = "Emby refused the API key";
    const KEYS_AT: &'static str = "Emby: Manage Emby Server, Advanced, API Keys";
    /// It says neither unasked: a count of 0, and no date.
    const WATCHED_FIELDS: &'static [&'static str] = &["UserDataPlayCount", "UserDataLastPlayedDate"];
    /// It refuses `Drop`, and leaves them out unasked.
    const DROP_SUBTITLES: Option<&'static str> = None;
    const LINKS_BY_SERVER: bool = true;

    palantarr_sdk::guides!();

    /// Any other is an error, or for a GUID its libraries themselves.
    fn is_own_id(id: &str) -> bool {
        is_number(id)
    }

    fn web_path(id: &str, server: &str) -> String {
        format!("/web/index.html#!/item?id={id}&serverId={server}")
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Emby>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_emby_client::Config;
    use palantarr_sdk::{
        ImageSize,
        integration::{Assets, Integration, Views, Watching},
        runtime::PluginError,
        testing::{Answer, Asked, Upstream},
    };
    use serde_json::json;

    use super::*;

    /// Emby answering as it does: a number's title, an error for any other
    /// id; a play count and its date only where asked for by name; no
    /// `SubtitleMethod=Drop`; a piece only of a session whose playlist was
    /// asked for.
    async fn emby() -> (Upstream, Config) {
        let begun = std::sync::Mutex::new(String::new());
        let up = Upstream::start(move |asked: &Asked| {
            let session = asked.query_value("PlaySessionId").unwrap_or_default();
            if asked.query_value("SubtitleMethod").is_some() {
                return Answer::status(400);
            }
            if asked.is("GET", "/System/Info") {
                return Answer::json(json!({ "Id": "srv1", "ServerName": "Den", "Version": "4.10.3.0" }));
            }
            if asked.is("GET", "/Videos/12/main.m3u8") {
                begun.lock().expect("no answer panics").clone_from(&session);
                let list = format!("#EXTM3U\n#EXTINF:3.0,\nhls1/main/0.ts?PlaySessionId={session}\n#EXT-X-ENDLIST\n");
                return Answer::text("application/x-mpegURL", list);
            }
            if asked.is("GET", "/Videos/12/hls1/main/0.ts") {
                let known = !session.is_empty() && *begun.lock().expect("no answer panics") == session;
                return if known { Answer::text("video/mp2t", asked.query.clone()) } else { Answer::status(404) };
            }
            if !asked.is("GET", "/Items") {
                return Answer::status(404);
            }
            if asked.query_value("Ids").is_some_and(|ids| !ids.split(',').all(is_number)) {
                return Answer::status(500);
            }
            let fields = asked.query_value("Fields").unwrap_or_default();
            let mut watched = json!({ "Played": true, "PlayCount": 0 });
            if fields.contains("UserDataPlayCount") {
                watched["PlayCount"] = json!(2);
            }
            if fields.contains("UserDataLastPlayedDate") {
                watched["LastPlayedDate"] = json!("2026-12-30T12:20:00Z");
            }
            Answer::json(json!({ "Items": [
                { "Id": "12", "Name": "The General", "Type": "Movie", "ServerId": "srv1", "UserData": watched }
            ] }))
        })
        .await;
        let c = Config {
            url: up.url().to_owned(),
            api_key: "good".into(),
            public_url: Some("https://emby.example".into()),
            user_id: None,
            media_root: None,
        };
        (up, c)
    }

    #[test]
    fn manifest_docs_and_types_are_valid() {
        let plugin = Emby::default();
        let m = plugin.manifest();
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert_eq!(m.id, "emby-integration");
        assert!(plugin.doc_file("README.md").is_some() && plugin.doc_file("operating.md").is_some());
    }

    #[tokio::test]
    async fn only_a_number_is_asked_for_by_id() {
        const GUID: &str = "96d6507d0dbb52a389569efa2e5ec383";
        let (up, c) = emby().await;
        let plugin = Emby::default();
        for id in ["abc", GUID] {
            assert!(matches!(plugin.item(&c, "movie", id).await, Err(PluginError::BadRequest(_))), "{id}");
            assert!(matches!(plugin.assets(&c, "movie", id).await, Err(PluginError::BadRequest(_))), "{id}");
            assert!(plugin.image(&c, &format!("{id}/Primary"), ImageSize::Card).await.unwrap().is_none(), "{id}");
            for asset in [format!("primary:{id}"), format!("meta:{id}"), format!("live:{id}:src/index.m3u8")] {
                assert!(matches!(plugin.asset(&c, &asset, None).await, Err(PluginError::BadRequest(_))), "{asset}");
            }
        }
        assert_eq!(up.asked().len(), 0, "nothing of theirs");
        let got = plugin.progress(&c, json!({ "items": ["abc", "12", GUID] })).await.unwrap();
        assert_eq!(got["items"].as_array().unwrap().len(), 1, "{got}");
        assert_eq!(up.asked()[0].query_value("Ids").as_deref(), Some("12"));
    }

    #[tokio::test]
    async fn how_often_and_when_a_film_was_watched_is_asked_for() {
        let (_up, c) = emby().await;
        for of in [json!({}), json!({ "taken_up": true }), json!({ "items": ["12"] })] {
            let got = Emby::default().progress(&c, of.clone()).await.unwrap();
            let film = &got["items"][0];
            assert_eq!((&film["count"], film["last_at"].is_string()), (&json!(2), true), "{of}: {got}");
        }
    }

    #[tokio::test]
    async fn a_film_converts_without_drop_and_by_its_session() {
        let (_up, c) = emby().await;
        let plugin = Emby::default();
        let part = async |part: &str| {
            let of = plugin.asset(&c, &format!("live:12:mediasource_12/{part}"), None).await.unwrap();
            of.bytes().await.map(|b| String::from_utf8(b.bytes).unwrap())
        };
        assert!(part("cold/0.ts").await.is_err(), "no session yet");
        let start = part("index.m3u8").await.unwrap();
        let playlist = start.lines().last().unwrap();
        assert!(part(playlist).await.unwrap().contains("\n0.ts\n"));
        let session = playlist.strip_suffix("/index.m3u8").unwrap();
        let asked = part(&format!("{session}/0.ts")).await.unwrap();
        assert!(asked.contains(session) && !asked.contains("runtimeTicks"), "{asked}");
    }

    #[tokio::test]
    async fn a_link_names_the_server() {
        const AT: &str = "https://emby.example/web/index.html#!/item?id=12&serverId=srv1";
        let (_up, mut c) = emby().await;
        let plugin = Emby::default();
        assert_eq!(plugin.item(&c, "movie", "12").await.unwrap().unwrap().link.as_deref(), Some(AT));
        assert_eq!(plugin.open_viewer(&c, "play", "12").await.unwrap().url, AT);
        c.url = "http://127.0.0.1:9".into();
        assert!(plugin.open_viewer(&c, "play", "12").await.is_err(), "said, not a link that opens nothing");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;
    use palantarr_emby_client::Config;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_emby_answers() {
        let up = Upstream::start(DIR).await;
        let c = Config {
            url: up.url().into(),
            api_key: up.secret().into(),
            public_url: Some("https://emby.example".into()),
            user_id: Some(up.value("user")),
            media_root: None,
        };
        let e = Emby::default();
        up.hold(async |case| palantarr_corpus::answered(&e, &c, case).await).await;
    }
}
