//! palantarr-plugin-jellyfin-integration: connects palantarr to a Jellyfin media
//! server for movies and series, surfacing artwork, direct Watch links,
//! recently added entries on the Calendar and Home, and search. All but what
//! only Jellyfin does is `palantarr_emby_client`'s.

use palantarr_emby_client::{Client, Server, is_guid};

/// The plugin.
pub type Jellyfin = Client<JellyfinServer>;

#[derive(Default)]
pub struct JellyfinServer;

impl Server for JellyfinServer {
    const NAME: &'static str = "Jellyfin";
    const SLUG: &'static str = "jellyfin";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const REFUSED: &'static str = "Jellyfin refused the API key";
    const KEYS_AT: &'static str = "Jellyfin: Dashboard, API Keys";

    palantarr_sdk::guides!();

    fn is_own_id(id: &str) -> bool {
        is_guid(id)
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Jellyfin>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::{
        integration::{Datasets, Integrated, Integration},
        runtime::Plugin,
        testing::{Answer, Upstream},
    };

    use palantarr_emby_client::Config;
    use palantarr_sdk::runtime::PluginError;

    use super::*;

    #[test]
    fn manifest_docs_and_types_are_valid() {
        let plugin = Jellyfin::default();
        let m = plugin.manifest();
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert!(plugin.doc_file("README.md").is_some());
        assert!(plugin.doc_file("missing.md").is_none());
    }

    #[tokio::test]
    async fn counts_dataset_and_unknown_check() {
        let up = Upstream::start(|asked| {
            if asked.is("GET", "/Items/Counts") {
                return Answer::text("application/json", r#"{"MovieCount":120,"SeriesCount":30,"EpisodeCount":1400}"#);
            }
            Answer::status(404)
        })
        .await;
        let plugin = Jellyfin::default();
        let cfg = Config {
            url: up.url().to_owned(),
            api_key: "good".into(),
            public_url: None,
            user_id: None,
            media_root: None,
        };
        assert!(matches!(Integrated(Jellyfin::default()).check("unknown").await, Err(PluginError::BadRequest(_))));
        let ds = plugin.dataset(&cfg, "counts").await.unwrap();
        assert_eq!(ds.rows.len(), 3);
        assert_eq!(ds.rows[0]["kind"], "Movies");
        assert_eq!(ds.rows[0]["count"], 120);
        assert!(matches!(plugin.dataset(&cfg, "nope").await, Err(PluginError::Unsupported)));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;
    use palantarr_emby_client::Config;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_jellyfin_answers() {
        let up = Upstream::start(DIR).await;
        let c = Config {
            url: up.url().into(),
            api_key: up.secret().into(),
            public_url: Some("https://jellyfin.example".into()),
            user_id: Some(up.value("user")),
            media_root: None,
        };
        let j = Jellyfin::default();
        up.hold(async |case| palantarr_corpus::answered(&j, &c, case).await).await;
    }
}
