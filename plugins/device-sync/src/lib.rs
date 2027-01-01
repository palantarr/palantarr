//! palantarr-plugin-device-sync: a device's folders in step with what its
//! server keeps offline, for the programs on the device.
//!
//! What's kept of a media type is copied to the folder the user set for
//! it ([`config`]), a pass at a time ([`pass`]): what to do about a file is
//! decided from digests alone ([`steps`]), and done a part at a time, so a
//! large one is gone on with by the next call ([`mod@file`]). Folders of the
//! user's own files go both ways, by the same decisions ([`shared`]).

pub mod config;
pub mod digest;
pub mod file;
pub mod folder;
pub mod pass;
pub mod programs;
pub mod record;
pub mod shared;
pub mod status;

use std::time::{Duration, Instant};

use async_trait::async_trait;
use config::{Shared, Target};
use palantarr_sdk::{
    AppRequest, Doc, JobOutcome, Manifest, NamesUsers, NeededCapability, Resolved, ScheduledJob, Section, Ui,
    UserCollection, View,
    answering::apart,
    one_user::For,
    runtime::{self, Expect, Host, Plugin, PluginError, UiFile},
    service,
    uses::Use,
};
use pass::Pass;
use serde_json::{Value, json};

const ID: &str = "device-sync";
/// The permission its screen and calls need: it writes to this device's
/// folders.
const MANAGE: &str = "manage_plugins";
/// What's kept for the user it reads what's kept for: that they asked it to.
const USER: &str = "user";
/// How long a pass goes on: well inside a hosted call's minute.
const JOB: Duration = Duration::from_secs(40);
/// What the page asks for, besides how the folders stand.
const ASKS: [&str; 4] = ["sync", "retry", "choose", "restart"];
/// How long one asked for by the page goes on, which waits for it.
const ASKED: Duration = Duration::from_secs(9);
const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M3 6h6l2 2h10v11H3z'/%3E%3Cpath d='M12 11v5m-2.5-2.5L12 16l2.5-2.5'/%3E%3C/svg%3E";

pub struct DeviceSync;

fn host() -> Result<Host, PluginError> {
    runtime::host().ok_or_else(|| PluginError::Upstream("no server to ask".into()))
}

fn pass<'a>(host: &'a Host, user: &'a str, shared: &'a [Shared], lasts: Duration) -> Pass<'a> {
    let until = Instant::now() + lasts;
    Pass { host, user, until, write: folder::write_at, shared, settle: shared::SETTLE }
}

/// The job's pass, for the user who first asked for one.
pub async fn by_itself(host: &Host, targets: &[Target], shared: &[Shared]) -> Result<JobOutcome, PluginError> {
    let Some(user) = host.whom_for().await?.map(|f| f.id) else {
        return Ok(JobOutcome::ok("waiting for Sync now on the Device folders page, the first time"));
    };
    Ok(match pass(host, &user, shared, JOB).run(targets).await {
        Ok(_) => status::of(host, targets, shared).await?.outcome(),
        Err(e) => JobOutcome::failed(e.to_string()),
    })
}

#[async_trait]
impl Plugin for DeviceSync {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![Use::Tools],
            views: vec![View {
                id: "folders".into(),
                label: "Device folders".into(),
                icon: Some(ICON.into()),
                section: Section::Admin,
                order: 30,
                ui: Ui { module: "device-sync.js".into(), element: "palantarr-device-sync".into() },
                needs: Some(MANAGE.into()),
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            needs: vec![
                NeededCapability::new(service::KEPT_FILES)
                    .reason("Copy what this device keeps offline into the folders you set"),
            ],
            jobs: vec![
                ScheduledJob::every("sync", "Sync the folders", 20)
                    .describe("Copy what's kept into its folders, and take away unchanged copies no longer kept."),
            ],
            settings: config::settings(),
            user_collections: vec![
                UserCollection::new(USER).labelled("Whose device this is").device_only(),
                UserCollection::new(shared::entry::FILES).labelled("Files from your devices").with_files(),
            ],
            names_users: vec![NamesUsers::not_theirs(pass::STATE, "whose titles this device's folders are kept for")],
            docs: vec![
                Doc::operating(
                    "Device folders",
                    "Kept titles copied into folders on this device, for its own programs.",
                ),
                Doc::administering("Device folders", "The folders, how files are placed, and what's refused."),
            ],
            on_devices: palantarr_sdk::OnDevices::OnRequestForSharedFolders,
            ..Manifest::new(ID, "Device folders", env!("CARGO_PKG_VERSION"))
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "device-sync.js").then(|| UiFile::module(include_str!("../ui/device-sync.js")))
    }

    palantarr_sdk::guides!();

    async fn app(&self, request: AppRequest) -> Result<Value, PluginError> {
        runtime::require(MANAGE)?;
        let (host, settings) = (host()?, runtime::settings());
        let me = runtime::caller().map(|c| For::from(&c)).unwrap_or_default();
        if request.method == "POST" && ASKS.contains(&request.path.as_str()) {
            pass::take_for(&host, &me).await?;
            // From now on the job may read what's kept for them.
            let _ = host.user_store().put(USER, "me", &json!({}), Expect::Any).await?;
        } else if (request.method.as_str(), request.path.as_str()) != ("GET", "status") {
            return Err(PluginError::Unsupported);
        }
        apart(async move { page(&host, &settings, &me, request).await }).await
    }

    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        if id != "sync" {
            return Err(PluginError::Unsupported);
        }
        let settings = runtime::settings();
        let (targets, shared) = (config::targets(&settings), config::shared(&settings));
        if targets.is_empty() && shared.is_empty() {
            return Ok(JobOutcome::ok("no folders set"));
        }
        let host = host()?;
        apart(async move { by_itself(&host, &targets, &shared).await }).await
    }
}

/// What the page's `request` is answered, from `me`: how the folders stand,
/// once what it asked for is done.
async fn page(host: &Host, settings: &Resolved, me: &For, request: AppRequest) -> Result<Value, PluginError> {
    let (targets, shared) = (config::targets(settings), config::shared(settings));
    if request.method == "POST" {
        let pass = pass(host, &me.id, &shared, ASKED);
        told(&pass, &request.path, &request.body.unwrap_or_default(), &targets).await?;
        if let Err(e) = pass.run(&targets).await {
            // Said by the status, with what's placed.
            palantarr_sdk::log::warn!(error = e; "the folders weren't kept in step");
        }
    }
    status::of(host, &targets, &shared).await.map(|s| json!(s))
}

/// What the user said to do before the pass that does it, by the path
/// `asked` and its `body`.
async fn told(pass: &Pass<'_>, asked: &str, body: &Value, targets: &[Target]) -> Result<(), PluginError> {
    let said = |of: &str| body[of].as_str().unwrap_or_default();
    match asked {
        "retry" => pass.retry(targets).await,
        "choose" => pass.choose(said("name"), said("path"), said("keep")).await,
        "restart" => pass.restart(said("name")).await,
        _ => Ok(()),
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(DeviceSync, DeviceSync);
