//! A server's state, built the same way by every binary that starts one:
//! the deployment's server and the desktop app's.
#![allow(clippy::unwrap_used)]

use palantarr_server::{
    plugin_tokens::PluginTokens,
    registry::Plugin,
    start::{self, Given, StartError},
};
use palantarr_store::plugin_trust::{PluginTrust, UiMode};

fn signed_by(issuer: &str, identity: &str) -> PluginTrust {
    PluginTrust {
        plugin: "p".into(),
        signed: true,
        issuer: Some(issuer.into()),
        identity: Some(identity.into()),
        source_repository: None,
        source_ref: None,
        digest: None,
        ui_mode: UiMode::Default,
    }
}

/// A server of one user's, its data in `dir`.
fn given(dir: &std::path::Path) -> Given {
    Given {
        data_dir: Some(dir.to_owned()),
        sealer: None,
        plugin_tokens: PluginTokens::new("k3y"),
        require_auth: false,
        plugin_url: "http://127.0.0.1:1".into(),
        plugin_host: None,
        launcher: None,
        follows: None,
    }
}

#[tokio::test]
async fn the_environment_and_the_store_shape_every_server_alike() {
    // SAFETY: this test binary runs this one test.
    unsafe {
        std::env::set_var("PALANTARR_ADMINS", "boss@example.com");
        std::env::set_var("PALANTARR_TRUSTED_SIGNERS", "https://issuer.example ci@example.com");
    }
    let dir = std::env::temp_dir().join(format!("palantarr-start-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let tokens = dir.join("tokens");
    // SAFETY: as above.
    unsafe {
        std::env::set_var("PALANTARR_DEPLOYED_PLUGINS", "films");
        std::env::set_var("PALANTARR_PLUGIN_TOKEN_DIR", &tokens);
    }
    std::fs::create_dir_all(&dir).unwrap();
    let store = palantarr_store::Store::open(&dir).await.unwrap();
    store.remember_plugin("films", "Films", "http://films.example:8080", "{}", &[]).await.unwrap();
    drop(store);

    let state = start::state(given(&dir)).await.unwrap();

    assert!(state.users.is_named_admin("boss@example.com"));
    assert!(state.launcher.is_none(), "no launcher unless the desktop app asks for one");
    assert!(state.trust.trusted_signer(Some(&signed_by("https://issuer.example", "ci@example.com"))));
    // Plugin ids stay bound to where they registered from.
    assert_eq!(state.registry.recalled("films").as_deref(), Some("http://films.example:8080"));
    // The deployment's plugins: each on, and its token where it mounts it.
    let deployed = |id: &str| Plugin {
        url: String::new(),
        manifest: palantarr_sdk::Manifest { id: id.into(), ..Default::default() },
        last_seen: std::time::Instant::now(),
        key: String::new(),
        settings: Default::default(),
        install: None,
    };
    assert!(state.registry.admitted(&deployed("films")));
    // And expected: missed, once it has had time to start.
    assert!(state.registry.overdue().is_empty());
    state.clock().advance(palantarr_server::registry::STARTS_WITHIN);
    assert_eq!(state.registry.overdue(), ["films"]);
    assert!(!state.registry.admitted(&deployed("stranger")));
    let written = std::fs::read_to_string(tokens.join("films").join("plugin-token")).unwrap();
    assert_eq!(written.trim(), PluginTokens::new("k3y").token("films"));

    drop(state);
    another_versions_data_is_told_apart(&dir.join("other")).await;

    let _ = std::fs::remove_dir_all(&dir);
}

/// Refused as its own error, so whoever shows it can say how to begin again.
async fn another_versions_data_is_told_apart(other: &std::path::Path) {
    palantarr_server::testing::made_by_another_version(other).await;
    let refused = start::state(given(other)).await.err().expect("refused");
    let StartError::OtherVersion { said, dir: at } = &refused else { panic!("{refused}") };
    assert!(said.contains("made by another version"), "{said}");
    assert_eq!(at, &other.display().to_string());
    let to_operator = refused.for_operator().to_string();
    assert!(to_operator.contains("palantarr.db-wal") && to_operator.contains("other"), "{to_operator}");
}
