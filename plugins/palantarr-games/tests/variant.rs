//! A Games instance with a variant: a request's variant names the
//! instance, not a platform, and naming another is refused.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_manager::Keeper;
use palantarr_plugin_palantarr_games::{Games, GamesConfig};
use palantarr_sdk::{ItemRef, runtime::PluginError, testing::FakeServer};

#[tokio::test]
async fn a_request_names_the_instances_variant_not_a_platform() {
    FakeServer::serving(async {
        let plugin = Games::default();
        let retail = GamesConfig { variant: Some("retail".into()), ..GamesConfig::default() };
        let asked = |id: &str, v: &str| ItemRef { variant: Some(v.into()), ..ItemRef::new("game", id) };

        let refused = plugin.request_with(&retail, asked("igdb-1", "gba")).await.unwrap_err();
        assert!(matches!(refused, PluginError::BadRequest(_)));
        plugin.request_with(&retail, asked("igdb-1", "retail")).await.unwrap();
        assert_eq!(plugin.games.named("igdb-1").await.unwrap().unwrap().platform, "pc", "its default");

        // Without the setting, the variant is the platform, as before.
        plugin.request_with(&GamesConfig::default(), asked("igdb-2", "gba")).await.unwrap();
        assert_eq!(plugin.games.named("igdb-2").await.unwrap().unwrap().platform, "gba");
    })
    .await;
}
