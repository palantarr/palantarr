//! palantarr-server: knows its plugins, and answers the UI by asking them.
//!
//! Environment:
//! - `PORT`: the UI's API (8080). Only the login proxy, through the web
//!   app, may reach it: it trusts the proxy's user headers.
//! - `PALANTARR_UI_HOST`: the address (or a name for it) `PORT` listens on;
//!   unset, every interface behind a login (`PALANTARR_REQUIRE_AUTH`), and
//!   `127.0.0.1` without one. Compose names the server on the UI's network
//!   alone, so plugins on theirs can't reach it; the chart sets `0.0.0.0`.
//! - `PLUGIN_PORT`: the plugins' API (8081): registering, and the merged
//!   views for a plugin acting for a user. It trusts no user headers.
//! - `PALANTARR_PLUGIN_TOKEN_KEY`: what each plugin's token is derived
//!   from with its id (see `plugin_tokens`); a token registers its own id
//!   alone. Never given to a plugin.
//! - `PALANTARR_PLUGIN_TOKEN_KEY_FILE`: without `PALANTARR_PLUGIN_TOKEN_KEY`,
//!   the key is read from this file, made (random) on first boot; with
//!   neither, one is made for this run and no outside plugin registers
//! - `PALANTARR_EXPECTED_PLUGINS`: those of `PALANTARR_DEPLOYED_PLUGINS` it
//!   starts, whose absence the Doctor says (unset: all).
//! - `PALANTARR_DEPLOYED_PLUGINS`: the ids of the plugins the deployment
//!   runs itself (comma-separated): each is on for every service it offers
//!   until an admin says otherwise; another starts off, unless palantarr
//!   installed it
//! - `PALANTARR_PLUGIN_TOKEN_DIR`: where each of those has its token
//!   written (`<id>/plugin-token`) on start, for Compose's plugins to mount
//! - `PALANTARR_REQUIRE_AUTH`: `true` refuses the UI's API to requests without
//!   a login proxy's user headers (see `auth`); otherwise everyone is the one
//!   default user
//! - `PALANTARR_DATA_DIR`: where the database lives (the image sets `/data`);
//!   unset, everything is kept in memory and lost on restart
//! - `PALANTARR_ADMINS`: the admins' ids (emails), comma-separated; with
//!   `PALANTARR_REQUIRE_AUTH`, the server refuses to start without one
//! - `PALANTARR_LOGIN_SECRET`: what the web app sends beside the login's
//!   user headers (`X-Palantarr-Login`), 32 characters at least; with
//!   `PALANTARR_REQUIRE_AUTH`, needed, and headers without it name no one
//! - `PALANTARR_SECRET_KEY`: seals plugins' secrets at rest
//! - `PALANTARR_SECRET_KEY_FILE`: without it, the key in this file, made on
//!   first boot
//! - with neither, a server with `PALANTARR_DATA_DIR` refuses to start (its
//!   key is never kept beside its data); one without stores no secrets
//! - `PALANTARR_DEFAULT_PLUGINS`: plugins to install on first start (`id` or
//!   `id@version`, comma-separated), from the registries' index through the
//!   active installer, each once (see `defaults`)
//! - `PALANTARR_PLUGIN_INDEXES`: the registries' indexes those are found in
//! - `PALANTARR_PLUGIN_HOST`: `true` enables the in-process WebAssembly plugin
//!   host (only in `palantarr-server-wasm`; lean builds refuse to start)
//! - `PALANTARR_PLUGINS`: declarative in-process plugins (`id`, `id@version`,
//!   or `id=ref`, comma-separated; implies `PALANTARR_PLUGIN_HOST=true`)
//! - `PALANTARR_PLUGINS_DIR`: directory of pre-mounted `.wasm` plugins
//!   (read-only; implies `PALANTARR_PLUGIN_HOST=true`)
//! - `PALANTARR_PUBLISHED_ON`: the address the deployment publishes the UI
//!   on (compose: `PALANTARR_BIND`); the Doctor warns of one beyond this
//!   machine without `PALANTARR_REQUIRE_AUTH`
//! - `PALANTARR_TRUSTED_SIGNERS`: signers (`<issuer> <identity>`, comma-
//!   separated) whose signature earns a plugin the in-app default, besides
//!   the signer of the registry the image was built with
//! - `PALANTARR_FOLLOWS`: the server this one keeps its user's documents in
//!   step with (a device's, without `PALANTARR_REQUIRE_AUTH`), and
//!   `PALANTARR_FOLLOWS_TOKEN` the user's token there, passed on (see `follow`)
//! - `PALANTARR_ART_CACHE_MB`: with a data folder, the most its copy's
//!   thumbnails of art for titles not held take (200; see `offline`)
//! - `PALANTARR_DATA_RESERVE_MB`: what users' data leaves free of the data
//!   folder's disk: what would take it is refused
//! - `PALANTARR_LIBRARY_CACHE_MB`: the most the libraries kept in memory
//!   take together (96; see `media::cache`)
//! - `PALANTARR_CLIENT_ANDROID_ENABLED`, `_LINUX_`, `_WINDOWS_`, `_MACOS_`:
//!   `true` fetches that app of this version's release, and offers it at
//!   `/get/` (see `clients`); `PALANTARR_CLIENTS_FROM`, from elsewhere
//! - `RUST_LOG`: log filter (`info`)
//!
//! `--healthcheck` asks this server's own `/healthz` on `PLUGIN_PORT` (which
//! listens everywhere, unlike the UI's port) and exits 0
//! or 1, for container healthchecks. `backup <file|->`, `restore <file|->`
//! and `check` are one-off commands on `PALANTARR_DATA_DIR` (see `admin`).
//! `plugin-token <id>...` prints each id's token, and `plugin-token --write`
//! writes the deployed plugins' (see `plugin_tokens`).

use std::net::SocketAddr;

use palantarr_server::start;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let port: u16 = var("PORT").map(|p| p.parse()).transpose()?.unwrap_or(8080);
    let plugin_port: u16 = var("PLUGIN_PORT").map(|p| p.parse()).transpose()?.unwrap_or(8081);
    // `--healthcheck`: ask our own /healthz and exit (compose, on a
    // shell-less image).
    palantarr_sdk::runtime::exit_if_healthcheck(plugin_port).await;
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(said) = start::command(&args, var).await {
        print!("{}", said.map_err(anyhow::Error::msg)?);
        return Ok(());
    }
    let _telemetry = start::telemetry();
    let start::FromEnv { data_dir, keys, defaults } = start::prepare(var).map_err(anyhow::Error::msg)?;
    let require_auth = start::require_auth(var).unwrap_or_default();
    anyhow::ensure!(
        port != plugin_port,
        "PORT and PLUGIN_PORT must differ: the UI and plugins are trusted differently"
    );

    let sealer_source = keys.sealer_source;
    let state = start::state(start::Given {
        data_dir,
        sealer: keys.sealer,
        plugin_tokens: keys.plugin_tokens,
        require_auth,
        plugin_url: format!("http://127.0.0.1:{plugin_port}"),
        plugin_host: None,
        launcher: None,
        follows: None,
    })
    .await
    .map_err(start::StartError::for_operator)?;
    tracing::info!(port, plugin_port, sealer_source, "ports and sealing key");

    tracing::info!(require_auth, "users come from the login proxy's headers");

    let host = start::ui_host(var("PALANTARR_UI_HOST"), require_auth);
    let addr = tokio::net::lookup_host((host.as_str(), port))
        .await?
        .next()
        .ok_or_else(|| anyhow::anyhow!("PALANTARR_UI_HOST {host} doesn't resolve"))?;
    let plugin_addr = SocketAddr::from(([0, 0, 0, 0], plugin_port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let plugin_listener = tokio::net::TcpListener::bind(plugin_addr).await?;
    tracing::info!(ui = %addr, plugins = %plugin_addr, "palantarr-server started");
    let start = start::Start { state, ui: listener, plugins: plugin_listener, defaults, jobs_every: start::JOBS_EVERY };
    start::run(start, palantarr_sdk::runtime::shutdown()).await?;
    Ok(())
}
