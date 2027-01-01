//! Plugins' outside programs (`palantarr_sdk::programs`): an admin
//! approving one for its plugin, and the plugin launching it through the
//! [`Launcher`](crate::launcher::Launcher), where there is one.
//!
//! An approval is a `runs.<program>` grant with the program's path on this
//! machine, and the SHA-256 of the file and of the plugin's templates for
//! it then: a file or templates changed since are refused until approved
//! again. A launch names a template; every slot's value is checked against
//! its kind (a path where it leads, under the directory its setting holds
//! as an admin set it; a URL not written as a local address), and the
//! arguments are the template's, in order. Each launch gets an egress
//! proxy of its own, held to public addresses ([`Egress`]), its address
//! the template's proxy part.
//!
//! Where the launcher starts apps (Android), a program is the app it
//! declares ([`AndroidApp`]): approved as installed, its package and the
//! SHA-256 of its signing certificates in place of a path and a file's,
//! and launched as one of its intents, its slots checked the same way.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use axum::{
    Json,
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use palantarr_sdk::{
    AndroidApp, ArgPart, ArgTemplate, Launch, LaunchRequest, Manifest, Program, SlotKind,
    outbound::{self, Egress, Reach},
};
use palantarr_store::broker_grants::ProgramApproval;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{
    api::{AppState, error, refused},
    auth::PluginCaller,
    broker::calling,
    launcher::Launcher,
    program_downloads,
    registry::Plugin,
};

/// A refusal, boxed: a `Response` is too big an error to pass around bare.
pub type Refused = Box<Response>;

/// Said where the server isn't the user's own machine.
pub const NO_LAUNCHER: &str =
    "no launcher here: only a server on the user's own machine (the desktop app's) runs programs";

/// The grant running `program` is approved as.
pub fn runs_grant(program: &str) -> String {
    format!("{}{program}", Manifest::RUNS_APPROVAL)
}

/// The SHA-256 of how `program` is launched: its templates, or where the
/// launcher starts `apps`, its Android app. What's approved with it.
pub fn declared_sha256(program: &Program, apps: bool) -> String {
    let declared = match apps {
        true => serde_json::to_vec(&program.android),
        false => serde_json::to_vec(&program.runs),
    };
    hex::encode(Sha256::digest(declared.expect("templates serialize")))
}

/// What's pinned of the program approved at `path` now: the file's
/// SHA-256, or where `launcher` starts apps, the package's signers'.
async fn pinned(launcher: &Launcher, path: &str) -> Result<String, String> {
    match launcher.starts_apps() {
        true => launcher.signer(path).await.map_err(|e| format!("{path} {e}")),
        false => file_sha256(path).await,
    }
}

/// The SHA-256 of the file at `path`, read off the async workers.
async fn file_sha256(path: &str) -> Result<String, String> {
    let at = path.to_owned();
    let read = tokio::task::spawn_blocking(move || -> std::io::Result<String> {
        let mut file = std::fs::File::open(&at)?;
        let mut hash = Sha256::new();
        std::io::copy(&mut file, &mut hash)?;
        Ok(hex::encode(hash.finalize()))
    });
    match read.await {
        Ok(Ok(sha)) => Ok(sha),
        Ok(Err(e)) => Err(format!("{path} can't be read: {e}")),
        Err(e) => Err(format!("{path} wasn't read: {e}")),
    }
}

fn no_launcher() -> Response {
    error(StatusCode::NOT_IMPLEMENTED, NO_LAUNCHER)
}

fn store_failed(e: impl std::fmt::Display) -> Response {
    tracing::error!(error = %e, "program grants");
    error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
}

// --- Approving ---

/// What `consumer`'s program `name` is approved as at `path` (admins):
/// only where there's a launcher, for a program the live plugin declares,
/// at a whole path to a file that isn't a script a shell runs. Without a
/// path, its download for this machine, fetched ([`fetch`]).
pub async fn approval(
    s: &AppState,
    consumer: &str,
    name: &str,
    path: Option<&str>,
) -> Result<ProgramApproval, Refused> {
    let Some(program) = s.registry.find(consumer).and_then(|p| p.manifest.program(name).cloned()) else {
        return Err(Box::new(error(StatusCode::NOT_FOUND, format!("{consumer} declares no program {name:?}"))));
    };
    let Some(launcher) = &s.launcher else {
        return Err(Box::new(no_launcher()));
    };
    let unfit = |why: String| Err(Box::new(error(StatusCode::UNPROCESSABLE_ENTITY, why)));
    if launcher.starts_apps() {
        return match &program.android {
            Some(app) => app_approval(launcher, &program, app, path).await.or_else(unfit),
            None => unfit(format!("{consumer} declares no Android app for {name}: it runs on desktops only")),
        };
    }
    let fetched;
    let path = match path.map(str::trim).filter(|p| !p.is_empty()) {
        Some(path) => path,
        None => {
            fetched = fetch(s, consumer, &program).await?;
            fetched.as_str()
        }
    };
    let at = Path::new(path);
    if !at.is_absolute() {
        return unfit(format!("{path:?}: the program's whole (absolute) path"));
    }
    let ext = at.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if matches!(ext.as_str(), "bat" | "cmd") {
        return unfit(format!("{path}: a .{ext} file runs through a shell: approve the program itself"));
    }
    if !at.is_file() {
        return unfit(format!("{path} isn't a file on this machine"));
    }
    let sha256 = match file_sha256(path).await {
        Ok(sha) => sha,
        Err(why) => return unfit(why),
    };
    Ok(ProgramApproval { path: path.to_owned(), sha256, declared: declared_sha256(&program, false) })
}

/// `program`'s Android `app` as approved: its package, as installed; a
/// path other than the package refused.
async fn app_approval(
    launcher: &Launcher,
    program: &Program,
    app: &AndroidApp,
    path: Option<&str>,
) -> Result<ProgramApproval, String> {
    let package = &app.package;
    if let Some(path) = path.map(str::trim).filter(|p| !p.is_empty() && p != package) {
        return Err(format!("{path}: an app is approved by the package it declares ({package}), not a path"));
    }
    let sha256 = pinned(launcher, package).await?;
    Ok(ProgramApproval { path: package.clone(), sha256, declared: declared_sha256(program, true) })
}

/// `consumer`'s `program`, fetched from its download for this machine,
/// checked, unpacked where it's an archive and kept in the launcher's
/// folder, for an admin approving it without a path: where it's kept.
/// Refused, saying why, where it declares no download here, the launcher
/// keeps none, its source isn't on the public internet, or the file isn't
/// the one declared or its member isn't the program.
async fn fetch(s: &AppState, consumer: &str, program: &Program) -> Result<String, Refused> {
    let name = &program.name;
    let (os, arch) = program_downloads::this_machine();
    let instead = format!("approving {name} takes its path on this machine");
    let unfit = |why: String| Box::new(error(StatusCode::UNPROCESSABLE_ENTITY, format!("{instead}: {why}")));
    let Some(source) = program.source_for(os, arch) else {
        return Err(unfit(format!("{consumer} declares no download of it for {os}/{arch}")));
    };
    let Some(dir) = s.launcher.as_ref().and_then(|l| l.programs_dir()) else {
        return Err(unfit("this server has no folder to keep a download in".into()));
    };
    let url = &source.url;
    let public = reqwest::Url::parse(url).is_ok_and(|u| outbound::url_reaches(&u, Reach::Public));
    let at = program_downloads::kept_at(dir, consumer, name, source);
    let fetched = match public {
        true => program_downloads::fetch(crate::oci::public(), source, &at).await,
        false => Err(format!("{url} isn't on the public internet")),
    };
    match fetched {
        Ok(got) => {
            let member = source.member.as_deref().unwrap_or_default();
            tracing::info!(plugin = %consumer, program = %name, %url, size = got.size, sha256 = %source.sha256, member, kept = got.kept, path = %at.display(), "program fetched");
            Ok(at.display().to_string())
        }
        Err(why) => {
            tracing::warn!(plugin = %consumer, program = %name, %url, %why, "program not fetched");
            Err(Box::new(error(StatusCode::BAD_GATEWAY, format!("{name} wasn't fetched from {url}: {why}"))))
        }
    }
}

/// Where `plugin`'s `program` is, as approved and unchanged since; its
/// refusal, saying why, if it isn't.
async fn approved(s: &AppState, launcher: &Launcher, plugin: &str, program: &Program) -> Result<String, Refused> {
    let name = &program.name;
    let capability = runs_grant(name);
    let grant = s.store.grant(plugin, &capability).await.map_err(|e| Box::new(store_failed(e)))?;
    let again = "an admin approves it again on the Plugins page";
    let why = match grant {
        None => format!(
            "{plugin} isn't approved to run {name}: an admin approves it on the Plugins page, with its path on this machine"
        ),
        Some(g) if !g.approved => format!("an admin revoked {plugin}'s running {name}"),
        Some(g) => match g.program {
            None => format!("{name} was approved without its path: {again}"),
            Some(a) if a.declared != declared_sha256(program, launcher.starts_apps()) => {
                format!("{plugin} runs {name} otherwise than when it was approved: {again}")
            }
            Some(a) => match pinned(launcher, &a.path).await {
                Ok(sha) if sha == a.sha256 => return Ok(a.path),
                Ok(_) => format!("{} changed since it was approved for {plugin}: {again}", a.path),
                Err(e) => format!("{e}: {again}"),
            },
        },
    };
    tracing::warn!(%plugin, program = %name, %why, "launch refused");
    Err(Box::new(refused(capability, why)))
}

// --- Launching ---

/// A launch refused, saying why, and logged.
fn refuse(plugin: &str, req: &LaunchRequest, status: StatusCode, why: String) -> Refused {
    tracing::warn!(%plugin, program = %req.program, template = %req.template, %why, "launch refused");
    Box::new(error(status, why))
}

/// The arguments `req` runs `template` with: each other program it names as
/// approved, each value checked ([`Roots::check`]), and `proxy` for its proxy part.
async fn arguments(
    s: &AppState,
    launcher: &Launcher,
    plugin: &Plugin,
    req: &LaunchRequest,
    template: &ArgTemplate,
    proxy: &str,
) -> Result<Vec<String>, Refused> {
    let id = &plugin.manifest.id;
    let mut programs = BTreeMap::new();
    for part in &template.args {
        if let ArgPart::Program { program, .. } = part {
            let Some(other) = plugin.manifest.program(program) else {
                let why = format!("{id} declares no program {program:?} to give {}", req.program);
                return Err(refuse(id, req, StatusCode::UNPROCESSABLE_ENTITY, why));
            };
            programs.insert(program.as_str(), approved(s, launcher, id, other).await?);
        }
    }
    let roots = Roots::of(s, plugin, template.slots()).await;
    template
        .render(&req.values, |k, v| roots.check(k, v), |p| programs.get(p).cloned(), Some(proxy))
        .map_err(|why| refuse(id, req, StatusCode::UNPROCESSABLE_ENTITY, format!("{}: {why}", req.program)))
}

/// The directories `Path` slots lead under, by setting: what checks a
/// value ([`Roots::check`]).
struct Roots<'a>(BTreeMap<&'a str, Result<PathBuf, String>>);

impl<'a> Roots<'a> {
    /// Those of `slots`, as an admin set them for `plugin`.
    async fn of(s: &AppState, plugin: &Plugin, slots: impl Iterator<Item = (&'a str, &'a SlotKind)>) -> Roots<'a> {
        let mut roots = BTreeMap::new();
        for (_, takes) in slots {
            if let SlotKind::Path { under } = takes
                && !roots.contains_key(under.as_str())
            {
                roots.insert(under.as_str(), root(s, plugin, under).await);
            }
        }
        Roots(roots)
    }

    /// Why `value` doesn't fit a slot taking `takes`: its kind, and for a
    /// path where it leads; none if it does.
    fn check(&self, takes: &SlotKind, value: &str) -> Option<String> {
        takes.refuses(value).or_else(|| match takes {
            SlotKind::Path { under } => match self.0.get(under.as_str()) {
                Some(Ok(root)) => is_under(root, Path::new(value)).err(),
                Some(Err(why)) => Some(why.clone()),
                None => Some("can't be checked".into()),
            },
            _ => None,
        })
    }
}

/// The directory `plugin`'s setting `setting` holds as an admin set it.
async fn root(s: &AppState, plugin: &Plugin, setting: &str) -> Result<PathBuf, String> {
    let m = &plugin.manifest;
    let label = m.settings.iter().find(|x| x.id == setting).map_or(setting, |x| x.label.as_str());
    let stored = crate::plugin_settings::stored_values_with(&s.store, s.sealer.as_ref(), &m.id, Some(&m.settings))
        .await
        .map_err(|e| {
            tracing::error!(plugin = %m.id, error = %e, "settings for a launch");
            format!("can't be checked: {label} can't be read (see the server log)")
        })?;
    let set = stored.get(setting).and_then(|v| v.as_str()).filter(|v| !v.trim().is_empty());
    set.map(PathBuf::from)
        .ok_or_else(|| format!("can't be checked: {label} isn't set (an admin sets it on {}'s page)", m.name))
}

/// Why `path` doesn't lead under `root`, links followed as far as it
/// exists; none if it does.
fn is_under(root: &Path, path: &Path) -> Result<(), String> {
    let unread = |at: &Path, e: std::io::Error| format!("can't be checked: {} can't be read ({e})", at.display());
    let real_root = std::fs::canonicalize(root).map_err(|e| unread(root, e))?;
    let outside = || format!("isn't under {}", root.display());
    let mut existing = path;
    while !existing.exists() {
        existing = existing.parent().ok_or_else(outside)?;
    }
    let real = std::fs::canonicalize(existing).map_err(|e| unread(existing, e))?;
    if real.starts_with(&real_root) { Ok(()) } else { Err(outside()) }
}

/// `POST /api/v1/launches` (plugin port): runs one of the calling plugin's
/// approved programs as one of its templates, or where the launcher starts
/// apps, starts its app as one of its intents.
pub async fn launch(caller: PluginCaller, State(s): State<AppState>, Json(req): Json<LaunchRequest>) -> Response {
    let Some(launcher) = s.launcher.clone() else { return no_launcher() };
    let plugin = match calling(&s, &caller) {
        Ok(p) => p,
        Err(refused) => return *refused,
    };
    let id = &plugin.manifest.id;
    let Some(program) = plugin.manifest.program(&req.program) else {
        return *refuse(id, &req, StatusCode::NOT_FOUND, format!("{id} declares no program {:?}", req.program));
    };
    let launched = match launcher.starts_apps() {
        true => launch_app(&s, &launcher, &plugin, program, &req).await,
        false => launch_program(&s, &launcher, &plugin, program, &req).await,
    };
    match launched {
        Ok(launch) => (StatusCode::CREATED, Json(launch)).into_response(),
        Err(refused) => *refused,
    }
}

/// `program`, run as `req`'s template.
async fn launch_program(
    s: &AppState,
    launcher: &Launcher,
    plugin: &Plugin,
    program: &Program,
    req: &LaunchRequest,
) -> Result<Launch, Refused> {
    let id = &plugin.manifest.id;
    let Some(template) = program.template(&req.template) else {
        let why = format!("{} has no template {:?}", req.program, req.template);
        return Err(refuse(id, req, StatusCode::NOT_FOUND, why));
    };
    let path = approved(s, launcher, id, program).await?;
    let egress = Egress::start(Reach::Public)
        .await
        .map_err(|e| refuse(id, req, StatusCode::BAD_GATEWAY, format!("its egress proxy didn't start: {e}")))?;
    let args = arguments(s, launcher, plugin, req, template, egress.url()).await?;
    launcher.start(id, req, &path, &args, egress).map_err(|(status, why)| Box::new(error(status, why)))
}

/// `program`'s Android app, started as `req`'s intent.
async fn launch_app(
    s: &AppState,
    launcher: &Launcher,
    plugin: &Plugin,
    program: &Program,
    req: &LaunchRequest,
) -> Result<Launch, Refused> {
    let id = &plugin.manifest.id;
    let Some((app, template)) = program.android.as_ref().and_then(|a| Some((a, a.intent(&req.template)?))) else {
        let why = format!("{} has no intent {:?} on Android", req.program, req.template);
        return Err(refuse(id, req, StatusCode::NOT_FOUND, why));
    };
    approved(s, launcher, id, program).await?;
    let roots = Roots::of(s, plugin, template.slots()).await;
    let intent = template
        .render(&app.package, &req.values, |k, v| roots.check(k, v))
        .map_err(|why| refuse(id, req, StatusCode::UNPROCESSABLE_ENTITY, format!("{}: {why}", req.program)))?;
    launcher.start_app(id, req, intent).await.map_err(|(status, why)| Box::new(error(status, why)))
}

#[derive(Deserialize)]
pub struct After {
    /// The last line already read.
    #[serde(default)]
    after: u64,
}

fn no_such(id: &str) -> Response {
    error(StatusCode::NOT_FOUND, format!("no launch {id} of yours: one is forgotten a while after it ends"))
}

/// `GET /api/v1/launches/{id}` (plugin port): how the calling plugin's
/// launch is going, with the lines it wrote after `?after=`.
pub async fn status(
    caller: PluginCaller,
    State(s): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Query(q): Query<After>,
) -> Response {
    let Some(launcher) = &s.launcher else { return no_launcher() };
    match launcher.status(&caller.plugin, &id, q.after) {
        Some(launch) => Json(launch).into_response(),
        None => no_such(&id),
    }
}

/// `POST /api/v1/launches/{id}/stop` (plugin port): stops the calling
/// plugin's launch.
pub async fn stop(caller: PluginCaller, State(s): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let Some(launcher) = &s.launcher else { return no_launcher() };
    match launcher.stop(&caller.plugin, &id).await {
        Some(launch) => Json(launch).into_response(),
        None => no_such(&id),
    }
}
