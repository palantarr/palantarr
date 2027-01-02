//! The server's HTTP API, under `/api/v1`, on two ports:
//!
//! - [`router`], the UI's: everything the app uses, for the user the login
//!   proxy names. Only the proxy (through the web app) may reach it.
//! - [`plugin_router`], the plugins': registering, and the merged views
//!   (calendar, library, search, media types) for a plugin acting for a
//!   user it was called for. It never trusts the login proxy's headers.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use chrono::{Days, NaiveDate, Utc};
use palantarr_sdk::{
    API_VERSION, CalendarEntry, CalendarQuery, ErrorBody, FromPlugin, MergedCalendar, Registered, Registration,
    RegistrationRefused, features, service,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::User,
    grants::Grants,
    media::{self, fan_out},
    registry::{PluginView, RegisterError, Registry},
    sent::Sent,
    users::{Can, ToBrowse, ToRunFixes},
};

/// Which port a request came in on, and so who may be asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Ui,
    Plugin,
}

#[derive(Clone)]
pub struct AppState {
    pub registry: Registry,
    /// What plugins may act for users with (see `crate::grants`).
    pub grants: Grants,
    /// The session viewers open now.
    pub sessions: crate::sessions::Sessions,
    /// The files plugins read for users.
    pub read_by_plugins: crate::downloads::for_plugins::ReadByPlugins,
    /// Set by [`router`] and [`plugin_router`].
    pub side: Side,
    /// Who's in which group.
    pub users: crate::users::Users,
    /// Seals plugins' secrets; `None` without `PALANTARR_SECRET_KEY`.
    pub sealer: Option<crate::secrets::Sealer>,
    /// Plugins' tokens: each registers only the id it was derived for (see
    /// `plugin_tokens`). None, an open server (tests): any plugin registers
    /// any id, and each is on as soon as it does.
    pub plugin_tokens: Option<crate::plugin_tokens::PluginTokens>,
    /// Per-user settings and requests.
    pub store: palantarr_store::Store,
    /// Optional in-process WebAssembly plugin host (`palantarr-server-wasm`).
    pub host: crate::plugin_host::PluginHost,
    /// What installs plugins from the app: the host while it's on, else
    /// the opt-in Kubernetes installer (`PALANTARR_K8S_INSTALLER=true`),
    /// else the host that's off, refusing.
    pub installer: std::sync::Arc<dyn crate::installer::Installer>,
    /// Short-TTL cache for plugin libraries and request statuses.
    pub media_cache: crate::media::MediaCache,
    /// The plugins failing to answer the merged views: not waited on again.
    pub breaker: crate::media::Breaker,
    /// Reference-only cache for ordered artwork resolution (never stores image bytes).
    pub artwork_cache: crate::artwork::ArtworkCache,
    pub policy_turns: crate::policy::Turns,
    /// What plugins' own Doctor checks last answered.
    pub plugin_checks: crate::doctor::PluginChecks,
    /// Live plugin event bus feeding browser SSE streams.
    pub events: crate::events::EventBus,
    /// The last of the server's log (see `log`).
    pub log: std::sync::Arc<palantarr_sdk::log::recent::Recent>,
    /// The scheduled job runner.
    pub scheduler: crate::jobs::JobScheduler,
    /// Optional deployment overrides for instance branding (`PALANTARR_APP_NAME`, `PALANTARR_APP_LOGO`).
    pub branding_overrides: crate::branding::BrandingOverrides,
    /// What the deployment says of the address large media comes by.
    pub media_address: crate::media_address::Deployed,
    /// Refuse the UI's API to requests no login proxy vouched for.
    pub require_auth: bool,
    /// What the login proxy shows with every user it passes on
    /// (`PALANTARR_LOGIN_SECRET`): behind a login, headers without it name
    /// no one (see `auth`).
    pub login_secret: Option<String>,
    /// The names and addresses the deployment publishes the UI on
    /// (`PALANTARR_PUBLISHED_ON`, lower case): without login, the only names
    /// it answers by besides addresses and `localhost` (see `hosts`), and
    /// the Doctor warns of any beyond this machine.
    pub published_on: Vec<String>,
    /// Whose plugins' screens run in the app (see `trust`).
    pub trust: crate::trust::Trust,
    /// How long a merged view or a brokered call takes at most (see
    /// `media::Deadline`).
    pub view_deadline: std::time::Duration,
    /// How long any read may go unanswered (see `read_limit`).
    pub read_limit: std::time::Duration,
    /// Runs plugins' approved programs: only on the user's own machine (see
    /// `launcher`), never in a container.
    pub launcher: Option<crate::launcher::Launcher>,
    /// The server this one keeps its user's documents in step with (see
    /// `follow`): a device's.
    pub follows: Option<crate::follow::Follow>,
    /// The files plugins need and an admin approved, fetched and kept for
    /// them.
    pub file_sets: crate::file_sets::FileSets,
    /// palantarr's own apps, fetched and offered at `/get/`.
    pub clients: crate::clients::Clients,
    /// The archives of their data users are bringing back.
    pub archives: crate::my_data::Archives,
    /// The copies being made in storage of users' own.
    pub copies: crate::my_data::Copies,
    /// The registry index this build carries, where it isn't an image's file
    /// (see `plugin_index::carried`).
    pub carried_index: Option<std::sync::Arc<palantarr_sdk::CarriedIndex>>,
}

impl AppState {
    /// Binds each plugin id the store knows to the URL it last registered
    /// from, recalls what it offered (see `Registry::recall`), and asks it
    /// to register: on start, before any registers.
    pub async fn recall_plugins(&self) -> palantarr_store::Result<()> {
        let known = self.store.known_plugins().await?;
        let offered = known.iter().filter_map(|p| {
            let m = serde_json::from_str(p.manifest.as_deref()?).ok()?;
            Some((p.id.clone(), m))
        });
        crate::data_versions::recall(&self.store, &self.registry).await?;
        self.registry.recall_manifests(offered);
        self.registry.installed(known.iter().filter(|p| p.installed).map(|p| p.id.clone()));
        self.registry.recall(known.into_iter().map(|p| (p.id, p.url)));
        tokio::spawn(self.registry.clone().ask_to_register());
        Ok(())
    }

    pub fn new(
        registry: Registry,
        store: palantarr_store::Store,
        plugin_tokens: Option<crate::plugin_tokens::PluginTokens>,
        require_auth: bool,
    ) -> Self {
        let clock = registry.clock().clone();
        let breaker = crate::media::Breaker::new(clock.clone());
        AppState {
            registry,
            grants: Grants::default(),
            sessions: Default::default(),
            read_by_plugins: Default::default(),
            side: Side::Ui,
            users: Default::default(),
            sealer: None,
            plugin_tokens,
            store,
            host: crate::plugin_host::PluginHost::disabled(),
            installer: std::sync::Arc::new(crate::plugin_host::PluginHost::disabled()),
            media_cache: crate::media::MediaCache::new(crate::media::CACHE_TTL, clock.clone(), breaker.clone()),
            breaker,
            artwork_cache: crate::artwork::ArtworkCache::new(crate::artwork::REF_CACHE_TTL, clock.clone()),
            policy_turns: Default::default(),
            plugin_checks: crate::doctor::PluginChecks::new(clock),
            events: Default::default(),
            log: crate::log::recent(),
            scheduler: Default::default(),
            branding_overrides: Default::default(),
            media_address: Default::default(),
            require_auth,
            login_secret: None,
            published_on: Vec::new(),
            trust: crate::trust::Trust::new(crate::contributions::env_in_app_plugins(), Vec::new()),
            view_deadline: crate::media::VIEW_DEADLINE,
            read_limit: crate::read_limit::READ_LIMIT,
            launcher: None,
            follows: None,
            file_sets: Default::default(),
            clients: Default::default(),
            archives: Default::default(),
            copies: Default::default(),
            carried_index: None,
        }
    }

    /// Whether `p` is on where an admin hasn't said, for a service it offers
    /// or, offering none, at all: on an open server, any; otherwise as the registry
    /// says (see `Registry::admitted`).
    pub fn admitted(&self, p: &crate::registry::Plugin) -> bool {
        self.plugin_tokens.is_none() || self.registry.admitted(p)
    }

    /// What the Doctor's sign-in check is told.
    pub fn login(&self) -> crate::doctor::Login {
        crate::doctor::Login { require_auth: self.require_auth, published_on: self.published_on.clone() }
    }

    /// Where the deployment publishes the UI (see [`AppState::published_on`]):
    /// `PALANTARR_PUBLISHED_ON` as given.
    /// Trusts `signers`: a plugin they signed runs in the app by default.
    pub fn with_trusted_signers(self, signers: Vec<palantarr_sdk::ExpectedSigner>) -> Self {
        AppState { trust: self.trust.clone().with_signers(signers), ..self }
    }

    /// Takes the login proxy's users only with `secret` (see
    /// [`AppState::login_secret`]).
    pub fn with_login_secret(self, secret: impl Into<String>) -> Self {
        AppState { login_secret: Some(secret.into()), ..self }
    }

    pub fn with_published_on(self, published_on: Option<&str>) -> Self {
        AppState { published_on: crate::hosts::parse(published_on), ..self }
    }

    /// The registry index this build carries (the app's own).
    pub fn with_carried_index(self, index: palantarr_sdk::CarriedIndex) -> Self {
        AppState { carried_index: Some(index.into()), ..self }
    }

    /// The time the registry and caches go by: a test moves it on.
    pub fn clock(&self) -> crate::clock::Clock {
        self.registry.clock().clone()
    }

    /// `plugin` changed (its settings, version, or what it holds): nothing
    /// it answered before is kept.
    pub fn changed(&self, plugin: &str) {
        self.media_cache.invalidate(plugin);
        self.breaker.forget(plugin);
        self.artwork_cache.invalidate(plugin);
        self.plugin_checks.forget(plugin);
    }

    /// Overrides the library and request-status cache TTL (e.g. for tests).
    pub fn with_cache_ttl(self, ttl: std::time::Duration) -> Self {
        AppState {
            artwork_cache: crate::artwork::ArtworkCache::new(ttl, self.clock()),
            media_cache: self.media_cache.lasting(ttl),
            ..self
        }
    }

    /// Keeps to `bytes` what the libraries kept take together.
    pub fn with_library_cache(self, bytes: usize) -> Self {
        AppState { media_cache: self.media_cache.within(bytes), ..self }
    }

    /// A merged view starting now answers by this. One a plugin asks for
    /// (a feature built on others, a widget among them) has half as long,
    /// so it answers within the call that's waiting on that plugin.
    pub fn deadline(&self) -> crate::media::Deadline {
        match self.side {
            Side::Plugin => crate::media::Deadline::after(self.view_deadline / 2),
            Side::Ui => crate::media::Deadline::after(self.view_deadline),
        }
    }

    /// Overrides how long a merged view takes at most (e.g. for tests).
    pub fn with_view_deadline(self, view_deadline: std::time::Duration) -> Self {
        AppState { view_deadline, ..self }
    }

    /// Runs plugins' approved programs on this machine: the user's own,
    /// the desktop app's server (`start::Given::launcher`). No setting turns it on,
    /// so no container's server has one.
    pub fn with_launcher(self, launcher: crate::launcher::Launcher) -> Self {
        tracing::info!("a launcher: plugins' approved programs run on this machine");
        AppState { launcher: Some(launcher), ..self }
    }

    /// Keeps the files plugins need and an admin approved.
    pub fn with_file_sets(self, file_sets: crate::file_sets::FileSets) -> Self {
        AppState { file_sets, ..self }
    }

    /// Offers palantarr's own apps at `/get/`.
    pub fn with_clients(self, clients: crate::clients::Clients) -> Self {
        AppState { clients, ..self }
    }

    /// Overrides the event bus (e.g. faster retry delays in tests).
    pub fn with_event_bus(self, events: crate::events::EventBus) -> Self {
        AppState { events, ..self }
    }

    /// Overrides the job scheduler (e.g. distinct replica owners in cluster tests).
    pub fn with_scheduler(self, scheduler: crate::jobs::JobScheduler) -> Self {
        AppState { scheduler, ..self }
    }

    /// Deployment branding overrides (`PALANTARR_APP_NAME`, `PALANTARR_APP_LOGO`).
    pub fn with_branding_overrides(self, branding_overrides: crate::branding::BrandingOverrides) -> Self {
        AppState { branding_overrides, ..self }
    }

    /// The in-process WebAssembly plugin host: the installer while it's
    /// on, before any other.
    pub fn with_host(self, host: crate::plugin_host::PluginHost) -> Self {
        let installer: std::sync::Arc<dyn crate::installer::Installer> =
            match host.is_enabled() || self.installer.artifact().is_none() {
                true => std::sync::Arc::new(host.clone()),
                false => self.installer,
            };
        AppState { host, installer, ..self }
    }

    /// The opt-in in-cluster Kubernetes plugin installer: the installer
    /// unless the host is on.
    pub fn with_k8s_installer(self, k8s: Option<crate::k8s_installer::K8sInstaller>) -> Self {
        match k8s {
            Some(k8s) if !self.host.is_enabled() => AppState { installer: std::sync::Arc::new(k8s), ..self },
            _ => self,
        }
    }

    /// The key plugins' secrets are sealed with.
    pub fn with_sealer(self, sealer: crate::secrets::Sealer) -> Self {
        AppState { sealer: Some(sealer), ..self }
    }

    /// Admins named by the deployment; with none, the first user is admin.
    pub fn with_admins(self, admins: impl IntoIterator<Item = String>) -> Self {
        AppState { users: crate::users::Users::new(admins), ..self }
    }
}

/// The UI's API.
/// The desktop and mobile apps' own origins: their webviews load the app
/// from `tauri://localhost`, or `https://tauri.localhost` on Windows and
/// Android. Never `http://tauri.localhost`: in a browser, that's whatever
/// answers on loopback port 80.
pub const APP_ORIGINS: [&str; 2] = ["tauri://localhost", "https://tauri.localhost"];

/// Cross-origin access for the desktop and mobile apps, and no one else: a
/// server without login trusts whoever reaches it, so no other site's page
/// may call it from a visitor's browser. Behind a login the web app is
/// same-origin and needs none. But for a file grant, which is its own
/// permission: a framed viewer, whose origin is `null`, spends one.
pub fn cors() -> tower_http::cors::CorsLayer {
    use tower_http::cors::{AllowOrigin, Any, CorsLayer};
    let origins = AllowOrigin::predicate(|origin, asked| {
        APP_ORIGINS.iter().any(|app| origin == app) || asked.uri.path().starts_with(crate::downloads::GRANTS)
    });
    CorsLayer::new().allow_origin(origins).allow_methods(Any).allow_headers(Any).expose_headers(Any)
}

pub fn router(state: AppState) -> Router {
    let state = AppState { side: Side::Ui, ..state };
    Router::new()
        .route("/api/v1/health", get(health))
        .route(
            "/api/v1/branding",
            get(crate::branding::get).put(crate::branding::put).layer(axum::extract::DefaultBodyLimit::max(512 * 1024)),
        )
        .route("/api/v1/branding/logo", get(crate::branding::logo))
        .route("/api/v1/me", get(me))
        .route("/api/v1/doctor", get(doctor))
        .route("/api/v1/doctor/fix/{id}", post(doctor_fix))
        .route("/api/v1/events", get(crate::events::stream))
        .route("/api/v1/log", get(crate::log::stream))
        .route("/api/v1/jobs", get(crate::jobs::list))
        .route("/api/v1/jobs/runs/{id}", get(crate::jobs::run_details))
        .route("/api/v1/jobs/{plugin}/{id}/run", post(crate::jobs::run_now))
        .merge(crate::broker::grant_routes())
        .route("/api/v1/client-error", post(client_error))
        .route("/api/v1/plugins", get(list_plugins))
        .route("/api/v1/host", get(host_status))
        .route("/api/v1/host/install", post(host_install))
        .route("/api/v1/host/plugins/{id}", axum::routing::delete(host_uninstall))
        .route("/api/v1/users", get(crate::users::list))
        .route("/api/v1/plugins/{plugin}/settings", get(crate::plugin_settings::get).put(crate::plugin_settings::put))
        .route("/api/v1/plugins/{plugin}/account", put(crate::accounts::put))
        .route("/api/v1/plugins/{plugin}/settings/{id}/test", post(crate::plugin_settings::test_entry))
        .route("/api/v1/plugins/{plugin}/trust", put(set_plugin_trust))
        .route("/api/v1/users/{id}", put(crate::users::set_group))
        .route("/api/v1/users/{id}/expected", put(crate::users::expect).delete(crate::users::unexpect))
        .merge(crate::groups::routes())
        .merge(crate::take_over::routes())
        .route("/api/v1/media-types", get(media::list_media_types))
        .route("/api/v1/contributions", get(crate::contributions::list))
        .route("/api/v1/datasets", get(crate::contributions::list_datasets))
        .route("/api/v1/datasets/{plugin}/{id}", get(crate::contributions::dataset_rows))
        .route("/api/v1/reports/templates", get(crate::contributions::list_plugin_reports))
        .route("/api/v1/fills/{plugin}/{id}", get(crate::contributions::fill_data))
        .route("/api/v1/plugins/{plugin}/ui/{*path}", get(crate::plugin_ui::ui_file))
        .route("/api/v1/plugins/{plugin}/docs/{*path}", get(crate::plugin_ui::doc_file))
        .route("/api/v1/plugins/{plugin}/images/{*path}", get(crate::artwork::proxy_image))
        .route("/api/v1/downloads/{plugin}/{media_type}/{item_id}/assets", get(crate::downloads::list_assets))
        .route(
            "/api/v1/downloads/{plugin}/{media_type}/{item_id}/file/{*asset_id}",
            get(crate::downloads::download_file),
        )
        .route(
            "/api/v1/downloads/{plugin}/{media_type}/{item_id}/grant/{*asset_id}",
            post(crate::downloads::mint_asset_grant),
        )
        .route("/api/v1/downloads/{plugin}/{media_type}/{item_id}/keep", get(crate::downloads::list_to_keep))
        .route("/api/v1/downloads/{plugin}/{media_type}/{item_id}/keep/{*asset_id}", get(crate::downloads::keep_file))
        .merge(crate::media_address::routes())
        .merge(crate::downloads::grant_routes())
        .route("/api/v1/downloads/{plugin}/{media_type}/{item_id}/bundle", get(crate::downloads::download_bundle))
        .route("/api/v1/viewers/{plugin}/{viewer}/open", get(crate::viewers::open_viewer))
        .route("/api/v1/viewers/{plugin}/{viewer}/available", get(crate::viewers::viewer_available))
        .route("/api/v1/viewers/{plugin}/{viewer}/sessions", post(crate::sessions::start))
        .route("/api/v1/viewers/{plugin}/{viewer}/sessions/{id}", axum::routing::delete(crate::sessions::end))
        .route("/api/v1/viewers/{plugin}/{viewer}/sessions/{id}/alive", post(crate::sessions::alive))
        .route("/api/v1/session-grants/{token}", get(crate::sessions::stream))
        .route(
            "/api/v1/progress/{plugin}/{media_type}/{item_id}",
            get(crate::viewers::get_progress).put(crate::viewers::put_progress),
        )
        .merge(crate::providers::routes())
        .route(
            "/api/v1/plugins/{plugin}/app/{*path}",
            get(crate::plugin_ui::app)
                .post(crate::plugin_ui::app)
                .layer(axum::extract::DefaultBodyLimit::max(palantarr_sdk::DOC_MAX_BYTES)),
        )
        .merge(merged_view_routes())
        .merge(public_media_routes())
        .merge(crate::sync::routes())
        .merge(crate::my_data::routes())
        .merge(crate::follow::routes())
        .merge(crate::file_sets::followed::routes())
        .merge(crate::clients::routes())
        .merge(crate::followed::routes())
        .merge(crate::offline::routes())
        .merge(crate::modules::routes())
        .route("/api/v1/settings", get(crate::settings::get).put(crate::settings::put).patch(crate::settings::patch))
        .route("/api/v1/settings/export", get(crate::settings::export))
        .merge(crate::tags::routes())
        .route("/api/v1/settings/import", post(crate::settings::import))
        .route("/api/v1/home/default", get(crate::settings::get_home_default).put(crate::settings::put_home_default))
        .merge(crate::frontends::routes())
        .route("/healthz", get(healthz))
        .layer(axum::middleware::from_fn_with_state(state.clone(), crate::followed::pass_on))
        .layer(axum::middleware::from_fn_with_state(state.clone(), crate::frontends::scope_middleware))
        .layer(axum::middleware::from_fn_with_state(state.clone(), crate::hosts::guard))
        .layer(axum::middleware::from_fn(crate::sites::guard))
        .layer(axum::middleware::from_fn(crate::paths::guard))
        .layer(axum::middleware::from_fn_with_state(state.clone(), crate::read_limit::middleware))
        .layer(axum::middleware::from_fn(|req, next| crate::telemetry::http_middleware("ui", req, next)))
        .with_state(state)
}

/// The plugins' API: registering, and the merged views, acting for a user.
/// A plugin calling a merged view is left out of it, so it never calls
/// itself.
pub fn plugin_router(state: AppState) -> Router {
    let state = AppState { side: Side::Plugin, ..state };
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/plugins", get(list_plugins).post(register))
        .route("/api/v1/plugins/stopped", post(plugin_stopped))
        .route("/api/v1/plugins/{id}", axum::routing::delete(forget_plugin))
        .route("/api/v1/host", get(host_status))
        .route("/api/v1/host/index", get(crate::plugin_index::carried))
        .route("/api/v1/host/install", post(host_install_for))
        .route("/api/v1/host/plugins/{id}", axum::routing::delete(host_uninstall))
        .route("/api/v1/plugins/{plugin}/requests", post(media::request_from))
        .route("/api/v1/plugins/{plugin}/requests/status", post(media::request_status_from))
        .route("/api/v1/plugins/{plugin}/requests/allowed", post(media::request_allowed_for))
        .route("/api/v1/broker/call", post(crate::broker::call))
        .route("/api/v1/broker/providers", get(crate::broker::providers))
        .route("/api/v1/launches", post(crate::programs::launch))
        .route("/api/v1/launches/{id}", get(crate::programs::status))
        .route("/api/v1/launches/{id}/stop", post(crate::programs::stop))
        .route("/api/v1/plugin-images/{plugin}/{*path}", get(crate::artwork::for_plugin))
        .route("/api/v1/events", post(crate::events::emit))
        .route("/api/v1/events/{id}/hearers", post(crate::events::hearers))
        .route("/api/v1/policy/check", post(crate::policy::check))
        .route("/api/v1/downloads/{plugin}/{media_type}/{item_id}/assets", get(crate::downloads::for_plugins::list))
        .route(
            "/api/v1/downloads/{plugin}/{media_type}/{item_id}/file/{*asset_id}",
            get(crate::downloads::for_plugins::file),
        )
        .route("/api/v1/kept", get(crate::offline::list_for_plugin))
        .route("/api/v1/kept/{plugin}/{media_type}/{item_id}/file/{*asset_id}", get(crate::offline::file_for_plugin))
        .route("/api/v1/users", get(crate::users::list))
        .route("/api/v1/settings/plugin", get(crate::plugin_settings::for_plugin))
        .route("/api/v1/me", get(crate::users::me_for_plugin))
        .route("/api/v1/doctor", get(doctor))
        .route("/api/v1/media-types", get(media::list_media_types))
        .route("/api/v1/providers/{service}", get(crate::providers::list))
        .route("/api/v1/datasets", get(crate::contributions::list_datasets))
        .route("/api/v1/datasets/{plugin}/{id}", get(crate::contributions::dataset_rows))
        .route("/api/v1/reports/templates", get(crate::contributions::list_plugin_reports))
        .merge(merged_view_routes())
        .merge(store_routes())
        .merge(crate::user_files::plugin_routes())
        .merge(crate::file_sets::routes())
        .route("/healthz", get(healthz))
        .layer(axum::middleware::from_fn_with_state(state.clone(), crate::read_limit::middleware))
        .layer(axum::middleware::from_fn(|req, next| crate::telemetry::http_middleware("plugin", req, next)))
        .with_state(state)
}

/// The merged views, for a user and for a plugin acting for one.
fn merged_view_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/calendar", get(calendar))
        .route("/api/v1/library/summary", get(media::library_summary))
        .route("/api/v1/requested", get(crate::media::requested))
        .route("/api/v1/library/page", get(crate::library_page::handler))
        .route("/api/v1/search", get(media::search))
}

async fn media_openapi() -> Response {
    ([(header::CONTENT_TYPE, "application/openapi+json; charset=utf-8")], palantarr_api::MEDIA_API_OPENAPI)
        .into_response()
}

/// The versioned public media API (`/api/media/v1`): the media views,
/// downloads, progress (read and written), live events, and its OpenAPI
/// document. Admin and plugin-management endpoints stay under `/api/v1`.
pub fn public_media_routes() -> Router<AppState> {
    Router::new()
        .route("/api/media/v1/openapi.json", get(media_openapi))
        .route("/api/media/v1/media-types", get(media::list_media_types))
        .route("/api/media/v1/library/summary", get(media::library_summary))
        .route("/api/media/v1/library/page", get(crate::library_page::handler))
        .route("/api/media/v1/search", get(media::search))
        .route("/api/media/v1/calendar", get(calendar))
        .route(
            "/api/media/v1/downloads/{plugin}/{media_type}/{item_id}/assets",
            get(crate::downloads::list_to_download),
        )
        .route(
            "/api/media/v1/downloads/{plugin}/{media_type}/{item_id}/file/{*asset_id}",
            get(crate::downloads::download_file),
        )
        .route("/api/media/v1/downloads/{plugin}/{media_type}/{item_id}/bundle", get(crate::downloads::download_bundle))
        .route(
            "/api/media/v1/progress/{plugin}/{media_type}/{item_id}",
            get(crate::viewers::get_progress).put(crate::viewers::put_progress),
        )
        .route("/api/media/v1/events", get(crate::events::stream))
}

/// A plugin's storage: its own data, and what it keeps for a user (the
/// caller, or one it names).
fn store_routes() -> Router<AppState> {
    use crate::plugin_store as ps;
    Router::new()
        .route("/api/v1/store/plugin/{collection}", get(ps::own_list).post(ps::own_query))
        .route("/api/v1/store/plugin/{collection}/{key}", get(ps::own_get).put(ps::own_put).delete(ps::own_delete))
        .route("/api/v1/store/user/{collection}", get(ps::user_list).post(ps::user_query))
        .route("/api/v1/store/user/{collection}/{key}", get(ps::user_get).put(ps::user_put).delete(ps::user_delete))
        .route("/api/v1/store/users", get(ps::users))
        .route("/api/v1/store/users/{user}/{collection}", get(ps::of_list).post(ps::of_query))
        .route("/api/v1/store/users/{user}/{collection}/{key}", get(ps::of_get).put(ps::of_put).delete(ps::of_delete))
        // Refused by its declared size before it's read, or as it passes the
        // limit when it declares none.
        .layer(tower_http::limit::RequestBodyLimitLayer::new(palantarr_sdk::DOC_MAX_BYTES))
        .layer(axum::extract::DefaultBodyLimit::disable())
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
    service: &'static str,
    version: String,
    commit: String,
}

/// What the probes ask: the store answers. 503 when it doesn't, so a
/// wedged pool takes the server out of rotation and, failing on, restarts it.
async fn healthz(State(s): State<AppState>) -> (StatusCode, &'static str) {
    match s.store.ping().await {
        Ok(()) => (StatusCode::OK, "ok"),
        Err(e) => {
            tracing::warn!(error = %e, "healthz: the store doesn't answer");
            (StatusCode::SERVICE_UNAVAILABLE, "store unavailable")
        }
    }
}

/// Liveness and which build: the UI compares `version` with the one it
/// booted with to offer a reload after a redeploy.
async fn health() -> Json<Health> {
    Json(Health {
        status: "ok",
        service: "palantarr-server",
        version: crate::version::version(),
        commit: crate::version::commit(),
    })
}

#[derive(serde::Deserialize)]
struct DoctorQuery {
    /// Ask plugins' own checks again rather than take their last answers:
    /// for who may manage plugins, ignored for anyone else.
    #[serde(default)]
    fresh: bool,
}

/// Health checks over the core and every live plugin, a line at a time (see
/// `crate::doctor::streamed`): where plugins live, for who may manage them.
async fn doctor(Can(user, _): Can<ToBrowse>, State(s): State<AppState>, Query(q): Query<DoctorQuery>) -> Response {
    if q.fresh && user.may("manage_plugins") {
        s.plugin_checks.clear();
    }
    let addresses = crate::doctor::Addresses::for_user(&user);
    crate::doctor::streamed(s, addresses)
}

/// Runs one check's fix, then reports how it stands.
async fn doctor_fix(Can(admin, _): Can<ToRunFixes>, State(s): State<AppState>, Path(id): Path<String>) -> Response {
    match crate::doctor::doctor(&s, crate::doctor::Addresses::for_user(&admin)).await.fix(&id).await {
        Some(result) => {
            crate::telemetry::audit(&admin.id, "doctor.fix", "check", &id, &format!("ok={}", result.ok));
            Json(result).into_response()
        }
        None => error(StatusCode::NOT_FOUND, format!("no check {id} with a fix")),
    }
}

#[derive(Deserialize)]
struct ClientError {
    message: String,
    #[serde(default)]
    stack: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    trace_id: String,
}

/// The UI's uncaught errors, into the server's log beside everything else
/// (a browser console is otherwise invisible to whoever runs the server).
/// A browser's text for the log: on one line, at most 2000 characters.
fn one_line(s: &str) -> String {
    palantarr_sdk::log::one_line(s, 2000)
}

/// A trace id the browser sent, if it is one (32 hex digits): anything else
/// could point the log at someone else's trace.
fn trace_id(sent: &str) -> Option<String> {
    let sent = sent.trim();
    (sent.len() == 32 && sent.bytes().all(|b| b.is_ascii_hexdigit())).then(|| sent.to_ascii_lowercase())
}

#[cfg(test)]
mod client_errors {
    use super::*;

    #[test]
    fn a_browsers_error_is_one_line_and_its_trace_a_trace_id() {
        assert_eq!(
            one_line("boom\n2026-12-03 INFO forged line\u{1b}[31m"),
            "boom\\n2026-12-03 INFO forged line\\u{1b}[31m"
        );
        assert_eq!(one_line(&"x".repeat(3000)).len(), 2000);
        assert_eq!(trace_id("4bf92f3577b34da6a3ce929d0e0e4736").as_deref(), Some("4bf92f3577b34da6a3ce929d0e0e4736"));
        assert_eq!(trace_id("someone-elses\ntrace"), None);
        assert_eq!(trace_id(""), None);
    }
}

async fn client_error(user: User, Sent(e): Sent<ClientError>) -> StatusCode {
    let trace_id = trace_id(&e.trace_id).or_else(palantarr_sdk::telemetry::current_trace_id).unwrap_or_default();
    tracing::warn!(
        %trace_id,
        user = %user.id,
        url = %one_line(&e.url),
        stack = %one_line(&e.stack),
        "ui error: {}",
        one_line(&e.message)
    );
    StatusCode::NO_CONTENT
}

/// `plugin` didn't answer: said without its address, which is for the
/// server alone.
pub(crate) fn unanswered(plugin: &str, e: reqwest::Error) -> Response {
    error(StatusCode::BAD_GATEWAY, format!("{plugin}: {}", crate::body::unanswered(e)))
}

/// An error answer; its message also rides on the response
/// ([`ErrorSaid`]), so the request's log line can say why.
pub(crate) fn error(status: StatusCode, message: impl Into<String>) -> Response {
    let message = message.into();
    let mut resp = (status, Json(ErrorBody::new(message.clone()))).into_response();
    resp.extensions_mut().insert(ErrorSaid(message));
    resp
}

/// What an [`error`] answer said, for the server's own log.
#[derive(Clone)]
pub(crate) struct ErrorSaid(pub String);

/// 403 for a plugin refused a permission an admin hasn't approved, naming
/// it: the plugin can say so, and the app offers to review it.
pub(crate) fn refused(permission: impl Into<String>, message: impl Into<String>) -> Response {
    let body = ErrorBody { permission: Some(permission.into()), ..ErrorBody::new(message) };
    (StatusCode::FORBIDDEN, Json(body)).into_response()
}

async fn register(State(s): State<AppState>, headers: HeaderMap, Json(r): Json<Registration>) -> Response {
    // The id its token was derived for: the only one it may register.
    let id = match &s.plugin_tokens {
        Some(tokens) => {
            let sent = headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "));
            let Some(id) = sent.and_then(|sent| tokens.id_of(sent)) else {
                tracing::warn!(url = %r.url, "plugin registration refused: token missing or wrong");
                return error(StatusCode::UNAUTHORIZED, "plugin token missing or wrong");
            };
            Some(id)
        }
        None => None,
    };
    match s.registry.register(&r.url, r.settings.clone(), r.install, r.key.as_deref(), id.as_deref()).await {
        Ok(key) => {
            // Its stored settings' version: a plugin fetches them when it changes.
            let Some(p) = s.registry.by_key(&key) else {
                return error(StatusCode::INTERNAL_SERVER_ERROR, "registered, then gone");
            };
            let m = &p.manifest;
            // Before it has its key: older data is said to be older before
            // any newer is written.
            if let Err(e) = crate::data_versions::registered(&s.store, &s.registry, &m.id).await {
                tracing::error!(error = %e, plugin = %m.id, "which version writes a plugin's data wasn't recorded");
                return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
            }
            if let Err(e) = crate::plugin_store::remember(&s.store, m, &p.url).await {
                tracing::error!(error = %e, plugin = %m.id, "plugin's checks or storage indexes not recorded");
            }
            let id = m.id.clone();
            s.log.told(&id, r.logged);
            match s.store.plugin_settings_version(&id).await {
                Ok(settings_version) => {
                    Json(Registered { key, settings_version, features: features::names() }).into_response()
                }
                Err(e) => {
                    tracing::error!(error = %e, "plugin settings");
                    error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
                }
            }
        }
        Err(RegisterError::RejectedUrl(e)) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, format!("registration URL rejected: {e}"))
        }
        // Why stays in the log: told back, it would map the network for anyone
        // who can register.
        Err(RegisterError::Unreachable(_)) => error(StatusCode::BAD_GATEWAY, "no plugin manifest answered at that URL"),
        Err(RegisterError::Invalid(problems)) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, format!("manifest: {}", problems.join("; ")))
        }
        Err(RegisterError::CantRun { why, lacks }) => {
            let refused = RegistrationRefused { error: why, lacks, features: features::names() };
            (StatusCode::UNPROCESSABLE_ENTITY, Json(refused)).into_response()
        }
        Err(RegisterError::KeyRequired(id)) => {
            error(StatusCode::FORBIDDEN, format!("{id} is registered: register it again with its key"))
        }
        Err(RegisterError::Conflict(id)) => error(
            StatusCode::CONFLICT,
            format!("{id} is already registered from another URL: stop or forget it before replacing it"),
        ),
        Err(RegisterError::Bound(id)) => error(
            StatusCode::CONFLICT,
            format!(
                "{id} was registered from another URL: it registers again from there, or an admin forgets it (the Doctor) first"
            ),
        ),
        Err(RegisterError::Version(v)) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, format!("plugin speaks contract {v}, this server {API_VERSION}"))
        }
        Err(RegisterError::NotItsToken { token, id }) => {
            error(StatusCode::FORBIDDEN, format!("the token is {token}'s: {id} registers with its own"))
        }
    }
}

/// A plugin, with its key, says it stopped (shutting down): its next
/// instance, which has no key, registers at once.
async fn plugin_stopped(State(s): State<AppState>, caller: crate::auth::PluginCaller) -> StatusCode {
    s.registry.stopped(&caller.plugin);
    s.changed(&caller.plugin);
    StatusCode::NO_CONTENT
}

/// Forgets a stopped plugin (admins): drops it from the registry, and from
/// the store with all that was kept for it. Refused while it still answers.
async fn forget_plugin(
    Can(admin, _): Can<crate::users::ToManagePlugins>,
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    if s.registry.running(&id) {
        return error(StatusCode::CONFLICT, format!("{id} is still running: stop it before forgetting it"));
    }
    s.changed(&id);
    match s.registry.forget_known(&s.store, &id).await {
        Ok(forgotten) => {
            s.file_sets.forget(&id, None).await;
            crate::telemetry::audit(&admin.id, "plugin.forget", "plugin", &id, &format!("forgotten={forgotten}"));
            Json(serde_json::json!({ "forgotten": forgotten })).into_response()
        }
        Err(e) => {
            tracing::error!(plugin = %id, error = %e, "forget plugin");
            error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
        }
    }
}

/// Status of the active plugin installer/host (in-process Wasm or opt-in Kubernetes).
async fn host_status(_: Can<ToBrowse>, State(s): State<AppState>) -> Response {
    match s.installer.status().await {
        Ok(status) => Json(status).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, e),
    }
}

/// Installs or updates a plugin via the active host (in-process Wasm or opt-in Kubernetes).
async fn host_install(
    Can(admin, _): Can<crate::users::ToManagePlugins>,
    State(s): State<AppState>,
    Sent(req): Sent<palantarr_sdk::HostInstallRequest>,
) -> Response {
    installed(admin, s, req).await
}

/// [`host_install`], asked by a plugin: what it says that this server
/// doesn't know is a later version's.
async fn host_install_for(
    Can(admin, _): Can<crate::users::ToManagePlugins>,
    State(s): State<AppState>,
    Json(req): Json<palantarr_sdk::HostInstallRequest>,
) -> Response {
    installed(admin, s, req).await
}

async fn installed(admin: User, s: AppState, req: palantarr_sdk::HostInstallRequest) -> Response {
    let approve = req.approve.clone();
    if let Some(refused) = approve.iter().find(|g| !crate::users::may_approve(&admin, g)) {
        return error(StatusCode::FORBIDDEN, format!("you can't approve {refused}: you don't hold it"));
    }
    match s.installer.install(req).await {
        Ok(p) => {
            s.changed(&p.id);
            crate::telemetry::audit(&admin.id, "plugin.install", "plugin", &p.id, &format!("version={}", p.version));
            for permission in &approve {
                if let Err(e) = s.store.set_capability_grant(&p.id, permission, Some(true)).await {
                    tracing::error!(plugin = %p.id, %permission, error = %e, "couldn't keep an approval");
                    return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
                }
                crate::telemetry::audit(&admin.id, "plugin.approve", "plugin", &p.id, permission);
            }
            Json(p).into_response()
        }
        Err(e) => host_error(e, StatusCode::BAD_GATEWAY),
    }
}

/// A host's failure as an answer: `failed` for one of its own.
fn host_error(e: crate::plugin_host::HostError, failed: StatusCode) -> Response {
    use crate::plugin_host::HostError;
    match e {
        HostError::Disabled(m) => error(StatusCode::NOT_IMPLEMENTED, m),
        HostError::BadRequest(m) => error(StatusCode::UNPROCESSABLE_ENTITY, m),
        HostError::Conflict(m) => error(StatusCode::CONFLICT, m),
        HostError::NotFound(m) => error(StatusCode::NOT_FOUND, m),
        HostError::Failed(m) => error(failed, m),
    }
}

/// Uninstalls a UI-managed plugin from the active host (in-process Wasm or opt-in Kubernetes).
async fn host_uninstall(
    Can(admin, _): Can<crate::users::ToManagePlugins>,
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match s.installer.uninstall(&id).await {
        Ok(uninstalled) => {
            s.changed(&id);
            s.file_sets.forget(&id, None).await;
            crate::telemetry::audit(
                &admin.id,
                "plugin.uninstall",
                "plugin",
                &id,
                &format!("uninstalled={uninstalled}"),
            );
            Json(serde_json::json!({ "uninstalled": uninstalled })).into_response()
        }
        Err(e) => host_error(e, StatusCode::INTERNAL_SERVER_ERROR),
    }
}

#[derive(Serialize)]
struct MeView {
    #[serde(flatten)]
    user: User,
    #[serde(skip_serializing_if = "Option::is_none")]
    locked_frontend: Option<String>,
}

/// Who the UI is talking for.
pub(crate) async fn me(State(s): State<AppState>, user: User) -> Response {
    match crate::frontends::locked_frontend_for(&s, &user).await {
        Ok(locked) => {
            // On a device, the one the server it follows locks them to.
            let locked_frontend = locked.or(crate::followed::locked_frontend(&s, &user).await);
            Json(MeView { user, locked_frontend }).into_response()
        }
        Err(refused) => refused,
    }
}

fn trust_view_for(
    plugin_id: &str,
    row: Option<&palantarr_store::plugin_trust::PluginTrust>,
    trust: &crate::trust::Trust,
) -> palantarr_sdk::PluginTrustView {
    use palantarr_sdk::{PluginTrustView, PluginUiMode};
    use palantarr_store::plugin_trust::UiMode;
    let ui_mode = match row.map(|r| r.ui_mode).unwrap_or(UiMode::Default) {
        UiMode::Default => PluginUiMode::Default,
        UiMode::InApp => PluginUiMode::InApp,
        UiMode::Framed => PluginUiMode::Framed,
    };
    let signed = row.is_some_and(|r| r.signed);
    PluginTrustView {
        signed,
        issuer: row.and_then(|r| r.issuer.clone()),
        identity: row.and_then(|r| r.identity.clone()),
        digest: row.and_then(|r| r.digest.clone()),
        ui_mode,
        effective_in_app: trust.in_app(plugin_id, row),
        trusted_signer: trust.trusted_signer(row),
    }
}

#[derive(Deserialize)]
struct TrustUpdate {
    ui_mode: palantarr_sdk::PluginUiMode,
}

/// Sets a plugin's UI isolation mode (`default`, `in_app`, or `framed`, admins).
async fn set_plugin_trust(
    Can(admin, _): Can<crate::users::ToManagePlugins>,
    State(s): State<AppState>,
    Path(plugin): Path<String>,
    Sent(body): Sent<TrustUpdate>,
) -> Response {
    use palantarr_sdk::PluginUiMode;
    use palantarr_store::plugin_trust::UiMode;
    if s.registry.find(&plugin).is_none() {
        return error(StatusCode::NOT_FOUND, format!("no live plugin {plugin}"));
    }
    let mode = match body.ui_mode {
        PluginUiMode::Default => UiMode::Default,
        PluginUiMode::InApp => UiMode::InApp,
        PluginUiMode::Framed => UiMode::Framed,
    };
    match s.store.set_plugin_ui_mode(&plugin, mode).await {
        Ok(row) => {
            crate::telemetry::audit(
                &admin.id,
                "plugin.trust",
                "plugin",
                &plugin,
                &format!("ui_mode={} signed={}", mode.as_str(), row.signed),
            );
            Json(trust_view_for(&plugin, Some(&row), &s.trust)).into_response()
        }
        Err(e) => {
            tracing::error!(%plugin, error = %e, "couldn't update plugin trust");
            error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
        }
    }
}

async fn list_plugins(Can(user, _): Can<ToBrowse>, State(s): State<AppState>) -> Response {
    let shown = match crate::frontends::plugins_shown(&s, &user).await {
        Ok(shown) => shown,
        Err(refused) => return refused,
    };
    let stored = crate::trust::Stored::read(&s.store).await;
    // Where a plugin runs, and whether it is trusted, are for those who run them.
    let manages = user.may("manage_plugins");
    let here = crate::switches::all(&s).await.into_iter().map(|on| {
        let switch = on.switch().filter(|_| manages);
        let (p, off) = (on.plugin, on.off.map(|off| off.why));
        let row = stored.of(&p.manifest.id);
        let trust = manages.then(|| trust_view_for(&p.manifest.id, row, &s.trust));
        PluginView {
            last_seen_secs: s.registry.clock().since(p.last_seen).as_secs(),
            url: manages.then(|| p.url.clone()),
            manifest: p.manifest.clone(),
            install: p.install.clone(),
            trust,
            unconfigured: p.unconfigured(),
            off,
            switch,
            runs_on: None,
        }
    });
    let all = here.chain(crate::followed::plugins(&s, &user).await).filter(|p| shown(&p.manifest));
    Json(all.collect::<Vec<_>>()).into_response()
}

#[derive(Deserialize)]
struct CalendarParams {
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
    /// Only these media types' entries, asking only the plugins offering
    /// one of them.
    #[serde(flatten)]
    of: media::OfTypes,
}

/// Every calendar-capable plugin's events in the range (default: the last
/// week and the next four), of the media types asked, merged and in date
/// order.
async fn calendar(Can(user, _): Can<ToBrowse>, State(s): State<AppState>, Query(p): Query<CalendarParams>) -> Response {
    let today = Utc::now().date_naive();
    let start = p.start.unwrap_or(today - Days::new(7));
    let end = p.end.unwrap_or(today + Days::new(28));
    if end < start {
        return error(StatusCode::BAD_REQUEST, "end is before start");
    }
    let query = CalendarQuery { start, end };
    let of = p.of.shown_to(&user);
    let deadline = s.deadline();
    let plugins = media::with(&s, service::CALENDAR, &of.media_types, &user).await;
    let who = media::Who { http: s.registry.http(), user: &user, grants: &s.grants };
    let (answers, mut failures) = fan_out(&plugins, deadline, |p| {
        s.breaker.call::<Vec<CalendarEntry>, _>(who, p, service::CALENDAR, &query, deadline)
    })
    .await;

    let entries: Vec<_> = answers
        .into_iter()
        .flat_map(|(plugin, entries)| entries.into_iter().map(move |item| FromPlugin { plugin: plugin.clone(), item }))
        .filter(|e| of.has(&e.item.media_type))
        .collect();
    let mut entries = media::visible_unmerged(
        &s,
        &user,
        deadline,
        entries,
        &mut failures,
        |e| (e.plugin.as_str(), e.item.media_type.as_str(), &e.item.external_ids),
        |e| palantarr_sdk::PolicyItem {
            plugin: e.plugin.clone(),
            media_type: e.item.media_type.clone(),
            item_id: e.item.id.clone(),
            content_rating: e.item.content_rating.clone(),
            fields: Default::default(),
        },
    )
    .await;
    // A device's copy of the server it follows: its calendar as last seen.
    entries.extend(crate::offline::listed_calendar(&s, &of, start, end));
    entries.sort_by(|a, b| a.item.at.cmp(&b.item.at).then_with(|| a.item.title.cmp(&b.item.title)));
    failures.extend(crate::artwork::enrich_calendar(&s, &user, deadline, &mut entries).await);
    Json(MergedCalendar { start, end, entries, failures }).into_response()
}
