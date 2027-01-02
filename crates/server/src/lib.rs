//! The palantarr server as a library, so tests can run it in-process.

pub mod accounts;
pub mod admin;
pub mod api;
pub mod artwork;
pub mod auth;
pub mod body;
pub mod branding;
pub mod broker;
pub mod certificates;
pub mod clients;
pub mod clock;
pub mod contributions;
mod data_versions;
pub mod defaults;
pub mod doctor;
pub mod downloads;
pub mod events;
pub mod file_sets;
pub mod follow;
mod followed;
pub mod frontends;
pub mod grants;
pub mod groups;
pub mod hosts;
pub mod installer;
pub mod jobs;
pub mod k8s_installer;
pub mod launcher;
pub mod library_page;
pub mod log;
pub mod media;
pub mod media_address;
mod modules;
pub mod my_data;
pub mod oci;
pub mod offline;
pub mod paths;
mod places;
pub mod plugin_host;
pub mod plugin_index;
pub mod plugin_settings;
pub mod plugin_store;
pub mod plugin_tokens;
pub mod plugin_ui;
pub mod policy;
pub mod program_archives;
pub mod program_downloads;
pub mod programs;
pub mod providers;
pub mod read_limit;
pub mod registry;
pub mod secret_manifest;
pub mod secrets;
mod sent;
pub mod sessions;
pub mod settings;
pub mod shelves;
pub mod signing;
pub mod sites;
pub mod start;
pub mod switches;
pub mod sync;
pub mod tags;
mod take_over;
pub mod telemetry;
#[cfg(feature = "testing")]
pub mod testing;
pub mod trust;
pub mod update_check;
pub mod user_files;
pub mod users;
pub mod version;
pub mod viewers;

pub use palantarr_sdk::runtime::healthcheck;

/// How long a stopping server waits for requests in flight (a download, a
/// plugin's slow answer) and scheduled jobs running before it stops anyway.
pub const DRAIN: std::time::Duration = std::time::Duration::from_secs(10);

/// Serves the UI's and the plugins' APIs until `stop` resolves, then shuts
/// both down: live-update streams end at once, no scheduled job starts, and
/// other requests and running jobs get [`DRAIN`] to finish. Either failing
/// stops the server.
pub async fn serve(
    ui: (tokio::net::TcpListener, axum::Router),
    plugins: (tokio::net::TcpListener, axum::Router),
    state: api::AppState,
    stop: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let (tx, rx) = tokio::sync::watch::channel(false);
    let stopped = |mut rx: tokio::sync::watch::Receiver<bool>| async move {
        let _ = rx.wait_for(|s| *s).await;
    };
    let serving = async {
        tokio::try_join!(
            axum::serve(ui.0, ui.1).with_graceful_shutdown(stopped(rx.clone())).into_future(),
            axum::serve(plugins.0, plugins.1).with_graceful_shutdown(stopped(rx)).into_future(),
        )
    };
    tokio::pin!(serving);
    tokio::select! {
        r = &mut serving => return r.map(|_| ()),
        () = stop => {}
    }
    tracing::info!("stopping");
    state.events.close();
    let _ = tx.send(true);
    let draining = async {
        let (served, ()) = tokio::join!(serving, state.scheduler.stop());
        served
    };
    match tokio::time::timeout(DRAIN, draining).await {
        Ok(r) => r.map(|_| ()),
        Err(_) => {
            tracing::warn!(drain = ?DRAIN, "stopping with requests or jobs still running");
            Ok(())
        }
    }
}
