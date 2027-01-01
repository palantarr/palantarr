//! The launcher through a real server: a plugin's declared program runs only
//! where the server offers a launcher (the user's own machine), once an admin
//! approves it with its path, as one of its templates with every value
//! checked; each launch logged, read and stoppable, and every request it
//! makes held to public addresses.
//!
//! The program is this test binary, there wherever the tests run: `--list`
//! lists its tests matching a filter and exits.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{sync::Arc, time::Duration};

use palantarr_sdk::{
    ArgPart, ArgTemplate, Launch, LaunchRequest, LaunchState, Manifest, Program, ProgramSource, Setting, SettingKind,
    SlotKind,
    runtime::{self, Host, HostError},
    testing::{Logs, TempDir, cut_off, first_leaves_within},
    under_way::CUT_OFF,
};
use palantarr_server::{api, launcher::Launcher, program_downloads, registry::Registry};
use serde_json::{Value, json};

const PLUGIN: &str = "fetcher";

fn this_binary() -> String {
    std::env::current_exe().unwrap().display().to_string()
}

fn manifest() -> Manifest {
    let list = |id: &str, slot: ArgPart| ArgTemplate::new(id, [ArgPart::literal("--list"), slot]);
    Manifest {
        id: PLUGIN.into(),
        name: "Fetcher".into(),
        version: "1".into(),
        settings: vec![Setting::new("root", "Download folder", SettingKind::Directory)],
        programs: vec![
            Program::new("lister", "Lists its tests")
                .runs(list("list", ArgPart::slot("filter", SlotKind::Id)))
                .runs(list("in", ArgPart::slot("path", SlotKind::Path { under: "root".into() })))
                .runs(list("fetch", ArgPart::slot("url", SlotKind::Url)))
                .runs(ArgTemplate::new(
                    "wait",
                    ["--ignored", "--exact", "launched_and_left_waiting"].map(ArgPart::literal),
                ))
                .runs(ArgTemplate::new(
                    "leave",
                    ["--ignored", "--exact", "--nocapture", "launched_and_leaving_another"].map(ArgPart::literal),
                ))
                .runs(ArgTemplate::new(
                    "proxied",
                    ["--ignored", "--exact", "--nocapture", "launched_and_fetching"]
                        .map(ArgPart::literal)
                        .into_iter()
                        .chain([ArgPart::proxy()]),
                )),
        ],
        ..Default::default()
    }
}

/// A server, with a launcher or not, and the plugin's own way to it.
async fn server(launcher: bool) -> (common::Server, Host) {
    serving(manifest(), launcher.then(Launcher::default)).await
}

/// A server with `launcher` or none, and `plugin`'s own way to it.
async fn serving(plugin: Manifest, launcher: Option<Launcher>) -> (common::Server, Host) {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false);
    let state = match launcher {
        Some(launcher) => state.with_launcher(launcher),
        None => state,
    };
    let server = common::Server::serve(state.with_login_secret(common::LOGIN_SECRET)).await;
    let url = common::spawn(runtime::router(Arc::new(common::Fixed(plugin)))).await;
    let host = Host::new(&server.plugins, &url, None);
    host.register().await.unwrap();
    (server, host)
}

/// The plugin, its `lister` got from `url` for this machine.
fn got_from(url: &str) -> Manifest {
    let mut m = manifest();
    let (os, arch) = program_downloads::this_machine();
    m.programs[0].get.push(ProgramSource {
        os: os.into(),
        arch: arch.into(),
        url: url.into(),
        sha256: "0".repeat(64),
        size: Some(41_166_968),
        member: None,
    });
    m
}

/// The plugin, its `lister` got for this machine as `member` of the
/// archive at `url`.
fn packed_in(url: &str, member: &str) -> Manifest {
    let mut m = got_from(url);
    m.programs[0].get[0].member = Some(member.into());
    m
}

/// An admin's say on the plugin's program `lister` (its path, to approve).
async fn decide(server: &common::Server, body: Value) -> reqwest::Response {
    reqwest::Client::new()
        .put(format!("{}/api/v1/broker/grants/{PLUGIN}/runs.lister", server.ui))
        .json(&body)
        .send()
        .await
        .unwrap()
}

async fn approve(server: &common::Server, path: &str) {
    let r = decide(server, json!({ "approved": true, "path": path })).await;
    assert!(r.status().is_success(), "approving: {}", r.text().await.unwrap());
}

fn list(filter: &str) -> LaunchRequest {
    LaunchRequest::new("lister", "list").value("filter", filter)
}

/// `launch` once it ends, with every line it wrote.
async fn ended(host: &Host, launch: Launch) -> Launch {
    let mut lines = vec![];
    for _ in 0..600 {
        let now = host.launch_status(&launch.id, lines.last().map_or(0, |l: &palantarr_sdk::OutputLine| l.n)).await;
        let now = now.unwrap();
        lines.extend(now.lines.clone());
        if !now.running() {
            return Launch { lines, ..now };
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{} still running", launch.id);
}

#[tokio::test]
async fn a_container_server_offers_no_launcher() {
    let (server, host) = server(false).await;
    let refused = host.launch(&list("x")).await.unwrap_err();
    assert!(refused.to_string().contains("no launcher here"), "{refused}");
    // Nor is a program approved there: its path would be the container's.
    let r = decide(&server, json!({ "approved": true, "path": this_binary() })).await;
    assert_eq!(r.status(), 501);
    assert!(r.text().await.unwrap().contains("no launcher here"));
    let grants: Value =
        reqwest::get(format!("{}/api/v1/broker/grants", server.ui)).await.unwrap().json().await.unwrap();
    assert_eq!(grants["launcher"], false);
    let lister = grants["grants"].as_array().unwrap().iter().find(|g| g["capability"] == "runs.lister").unwrap();
    assert_eq!(
        (lister["reason"].as_str(), lister["effective_allowed"].as_bool()),
        (Some("Lists its tests"), Some(false))
    );
}

#[tokio::test]
async fn a_launch_needs_the_users_approval() {
    let (server, host) = server(true).await;
    let ask = list("a_launch_needs_the_users_approval");
    match host.launch(&ask).await.unwrap_err() {
        HostError::PermissionDenied { permission, message } => {
            assert_eq!(permission, "runs.lister");
            assert!(message.contains("approves it"), "{message}");
        }
        other => panic!("{other}"),
    }
    approve(&server, &this_binary()).await;
    let grants: Value =
        reqwest::get(format!("{}/api/v1/broker/grants", server.ui)).await.unwrap().json().await.unwrap();
    assert_eq!(grants["launcher"], true);
    let lister = grants["grants"].as_array().unwrap().iter().find(|g| g["capability"] == "runs.lister").unwrap();
    assert_eq!((lister["path"].as_str(), lister["effective_allowed"].as_bool()), (Some(&*this_binary()), Some(true)));

    let done = ended(&host, host.launch(&ask).await.unwrap()).await;
    assert_eq!((done.state, done.exit_code), (LaunchState::Exited, Some(0)), "{done:?}");
    assert!(done.lines.iter().any(|l| l.text == "a_launch_needs_the_users_approval: test"), "{done:?}");
}

#[tokio::test]
async fn approving_without_a_path_takes_a_download_declared_for_this_machine() {
    let (os, arch) = program_downloads::this_machine();
    let (server, _) = server(true).await;
    let r = decide(&server, json!({ "approved": true })).await;
    assert_eq!(r.status(), 422);
    let why = r.text().await.unwrap();
    assert!(why.contains(&format!("declares no download of it for {os}/{arch}")), "{why}");

    // Declared, but a server with nowhere to keep it fetches nothing.
    let (server, _) = serving(got_from("https://tools.example/lister"), Some(Launcher::default())).await;
    let r = decide(&server, json!({ "approved": true })).await;
    assert_eq!(r.status(), 422);
    assert!(r.text().await.unwrap().contains("no folder to keep"));
}

#[tokio::test]
async fn a_download_is_fetched_from_the_public_internet_only() {
    let logs = Logs::capture();
    let kept = TempDir::new("launch-kept");
    for local in ["https://127.0.0.1:9/lister", "https://[::1]:9/lister", "https://10.0.0.5/lister"] {
        let launcher = Launcher::default().keeping_programs_in(kept.path());
        let (server, host) = serving(got_from(local), Some(launcher)).await;
        let r = decide(&server, json!({ "approved": true })).await;
        assert_eq!(r.status(), 502, "{local}");
        let why = r.text().await.unwrap();
        assert!(why.contains("isn't on the public internet"), "{local}: {why}");
        assert!(host.launch(&list("x")).await.is_err(), "not approved");
    }
    assert!(std::fs::read_dir(kept.path()).unwrap().next().is_none(), "nothing kept");
    assert!(logs.text().contains("program not fetched"), "{}", logs.text());
}

#[tokio::test]
async fn an_archive_is_fetched_from_the_public_internet_only_and_nothing_unpacked() {
    let logs = Logs::capture();
    let kept = TempDir::new("launch-kept-archive");
    let launcher = Launcher::default().keeping_programs_in(kept.path());
    let (server, host) =
        serving(packed_in("https://127.0.0.1:9/lister-1.zip", "lister-1/lister"), Some(launcher)).await;
    let r = decide(&server, json!({ "approved": true })).await;
    assert_eq!(r.status(), 502);
    let why = r.text().await.unwrap();
    assert!(why.contains("isn't on the public internet"), "{why}");
    assert!(host.launch(&list("x")).await.is_err(), "not approved");
    assert!(std::fs::read_dir(kept.path()).unwrap().next().is_none(), "nothing kept");
    assert!(logs.text().contains("program not fetched"), "{}", logs.text());
}

#[tokio::test]
async fn a_plugin_naming_a_member_that_climbs_out_of_its_archive_isnt_registered() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false);
    let server = common::Server::serve(state.with_launcher(Launcher::default())).await;
    let plugin = packed_in("https://tools.example/lister-1.zip", "../../lister");
    let url = common::spawn(runtime::router(Arc::new(common::Fixed(plugin)))).await;
    let refused = Host::new(&server.plugins, &url, None).register().await.unwrap_err().to_string();
    assert!(refused.contains("member \"../../lister\" isn't a plain path"), "{refused}");
}

#[tokio::test]
async fn the_approve_screen_shows_a_programs_download_with_its_size_and_source() {
    let lister = |grants: Value| {
        grants["grants"].as_array().unwrap().iter().find(|g| g["capability"] == "runs.lister").cloned().unwrap()
    };
    let grants = |s: common::Server| async move {
        reqwest::get(format!("{}/api/v1/broker/grants", s.ui)).await.unwrap().json::<Value>().await.unwrap()
    };
    let (declared, _) = serving(got_from("https://tools.example/lister"), Some(Launcher::default())).await;
    let shown = lister(grants(declared).await);
    assert_eq!(shown["download"]["url"], "https://tools.example/lister");
    assert_eq!(shown["download"]["size"], 41_166_968);
    let (packed, _) =
        serving(packed_in("https://tools.example/lister-1.tar.xz", "lister-1/bin/lister"), Some(Launcher::default()))
            .await;
    let shown = lister(grants(packed).await);
    assert_eq!(shown["download"]["url"], "https://tools.example/lister-1.tar.xz");
    assert_eq!(shown["download"]["member"], "lister-1/bin/lister");
    let (none, _) = server(true).await;
    let shown = lister(grants(none).await);
    assert!(shown.get("download").is_none(), "none declared for this machine: {shown}");
}

#[tokio::test]
async fn a_launch_argument_cannot_become_a_flag() {
    let logs = Logs::capture();
    let (server, host) = server(true).await;
    approve(&server, &this_binary()).await;
    for bad in ["-o", "--exec=calc", "a\nb", "a\0b", ""] {
        let refused = host.launch(&list(bad)).await.unwrap_err().to_string();
        assert!(refused.contains("HTTP 422") && refused.contains("filter"), "{bad:?}: {refused}");
    }
    let missing = host.launch(&LaunchRequest::new("lister", "list")).await.unwrap_err().to_string();
    assert!(missing.contains("needs a value"), "{missing}");
    let extra = host.launch(&list("x").value("exec", "calc")).await.unwrap_err().to_string();
    assert!(extra.contains("no slot \"exec\""), "{extra}");
    let unknown = host.launch(&LaunchRequest::new("lister", "shell")).await.unwrap_err().to_string();
    assert!(unknown.contains("HTTP 404"), "{unknown}");
    assert!(!logs.text().contains("program launched"), "{}", logs.text());
}

#[tokio::test]
async fn a_revoked_or_changed_approval_refuses() {
    let (server, host) = server(true).await;
    approve(&server, &this_binary()).await;
    let r = decide(&server, json!({ "approved": false })).await;
    assert!(r.status().is_success());
    let revoked = host.launch(&list("x")).await.unwrap_err().to_string();
    assert!(revoked.contains("revoked"), "{revoked}");

    // Pinned: the file approved, not whatever is at its path later.
    let dir = TempDir::new("launch-pinned");
    let file = dir.path().join("tool");
    std::fs::write(&file, b"one").unwrap();
    approve(&server, &file.display().to_string()).await;
    std::fs::write(&file, b"two").unwrap();
    let changed = host.launch(&list("x")).await.unwrap_err().to_string();
    assert!(changed.contains("changed since it was approved"), "{changed}");

    // Only a file, by its whole path, and never a script a shell runs.
    for (path, why) in [("tool", "absolute"), (&*dir.path().display().to_string(), "isn't a file")] {
        let r = decide(&server, json!({ "approved": true, "path": path })).await;
        assert_eq!(r.status(), 422);
        assert!(r.text().await.unwrap().contains(why), "{path}");
    }
    let script = dir.path().join("tool.CMD");
    std::fs::write(&script, b"@echo off").unwrap();
    let r = decide(&server, json!({ "approved": true, "path": script.display().to_string() })).await;
    assert!(r.text().await.unwrap().contains("shell"));
}

#[tokio::test]
async fn a_path_slot_outside_its_directory_is_refused() {
    let (server, host) = server(true).await;
    approve(&server, &this_binary()).await;
    let root = TempDir::new("launch-root");
    let inside = root.path().join("films").join("new.mkv");
    let at = |path: &std::path::Path| LaunchRequest::new("lister", "in").value("path", path.display().to_string());

    let unset = host.launch(&at(&inside)).await.unwrap_err().to_string();
    assert!(unset.contains("Download folder isn't set"), "{unset}");

    let r = reqwest::Client::new()
        .put(format!("{}/api/v1/plugins/{PLUGIN}/settings", server.ui))
        .json(&json!({ "values": { "root": root.path().display().to_string() } }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    std::fs::create_dir_all(inside.parent().unwrap()).unwrap();
    let done = ended(&host, host.launch(&at(&inside)).await.unwrap()).await;
    assert_eq!(done.exit_code, Some(0), "{done:?}");

    let elsewhere = TempDir::new("launch-elsewhere");
    let outside = host.launch(&at(&elsewhere.path().join("x"))).await.unwrap_err().to_string();
    assert!(outside.contains("isn't under"), "{outside}");
    let up = root.path().join("..").join(elsewhere.path().file_name().unwrap()).join("x");
    let climbed = host.launch(&at(&up)).await.unwrap_err().to_string();
    assert!(climbed.contains("no '.' or '..' part"), "{climbed}");
}

#[tokio::test]
async fn a_launch_is_logged() {
    let logs = Logs::capture();
    let (server, host) = server(true).await;
    approve(&server, &this_binary()).await;
    let done = ended(&host, host.launch(&list("a_launch_is_logged")).await.unwrap()).await;
    assert_eq!(done.state, LaunchState::Exited);
    let text = logs.text();
    let launched = text.lines().find(|l| l.contains("program launched")).unwrap_or_else(|| panic!("{text}"));
    for said in [PLUGIN, "lister", "\"--list\", \"a_launch_is_logged\""] {
        assert!(launched.contains(said), "{said} in {launched}");
    }
    assert!(text.contains("program ended"), "{text}");
}

/// A program over while another it started still holds its output: it has
/// ended, with what it wrote so far, and the log says more may be missing.
#[tokio::test]
async fn a_program_over_while_another_holds_its_output_has_ended() {
    let logs = Logs::capture();
    let (server, host) = server(true).await;
    approve(&server, &this_binary()).await;
    let done = ended(&host, host.launch(&LaunchRequest::new("lister", "leave")).await.unwrap()).await;
    assert_eq!((done.state, done.exit_code), (LaunchState::Exited, Some(0)), "{done:?}");
    let other = done.lines.iter().find_map(|l| l.text.split_once("left behind: ")?.1.parse().ok());
    stop(other.unwrap_or_else(|| panic!("{done:?}")));
    let text = logs.text();
    let said = text.lines().find(|l| l.contains("output may be missing")).unwrap_or_else(|| panic!("{text}"));
    assert!(said.contains(PLUGIN) && said.contains(&done.id), "{said}");
}

/// Stops the process `id`, one a test's own program started.
fn stop(id: u32) {
    let id = id.to_string();
    let (program, args) = if cfg!(windows) { ("taskkill", ["/F", "/PID", &id]) } else { ("kill", ["-s", "KILL", &id]) };
    assert!(std::process::Command::new(program).args(args).output().unwrap().status.success());
}

#[tokio::test]
async fn a_launch_can_be_stopped_and_only_by_its_plugin() {
    let (server, host) = server(true).await;
    approve(&server, &this_binary()).await;
    let launch = host.launch(&LaunchRequest::new("lister", "wait")).await.unwrap();
    assert!(launch.running());
    // Another plugin knows nothing of it.
    let other = Manifest { id: "other".into(), name: "Other".into(), version: "1".into(), ..Default::default() };
    let url = common::spawn(runtime::router(Arc::new(common::Fixed(other)))).await;
    let stranger = Host::new(&server.plugins, &url, None);
    stranger.register().await.unwrap();
    assert!(stranger.launch_status(&launch.id, 0).await.unwrap_err().to_string().contains("HTTP 404"));
    assert!(stranger.stop_launch(&launch.id).await.is_err());

    let stopped = host.stop_launch(&launch.id).await.unwrap();
    assert_eq!(stopped.state, LaunchState::Stopped, "{stopped:?}");
    assert_eq!(ended(&host, stopped).await.state, LaunchState::Stopped);
}

#[tokio::test]
async fn whoever_stops_a_launch_may_leave_and_it_stops_for_the_rest() {
    let launcher = Launcher::default();
    let (server, host) = serving(manifest(), Some(launcher.clone())).await;
    approve(&server, &this_binary()).await;
    let begin = async || {
        let id = host.launch(&LaunchRequest::new("lister", "wait")).await.unwrap().id;
        let stop = || {
            let (launcher, id) = (launcher.clone(), id.clone());
            async move { launcher.stop(PLUGIN, &id).await.unwrap().state }
        };
        (stop(), vec![stop(), stop()])
    };
    let points = first_leaves_within(Duration::from_secs(4), begin, |all| {
        assert_eq!(all, [LaunchState::Stopped; 2], "told it's stopped, not left to give up waiting");
    });
    assert!(points.await > 1);
}

#[tokio::test]
async fn a_launch_no_longer_waited_on_has_failed_and_says_why() {
    let launcher = Launcher::default();
    let theirs = launcher.clone();
    let launch = cut_off(async move {
        let (server, host) = serving(manifest(), Some(theirs)).await;
        approve(&server, &this_binary()).await;
        host.launch(&LaunchRequest::new("lister", "wait")).await.unwrap()
    })
    .await;
    let now = launcher.status(PLUGIN, &launch.id, 0).unwrap();
    assert_eq!((now.state, now.error.as_deref()), (LaunchState::Failed, Some(CUT_OFF)));
}

#[tokio::test]
async fn a_url_slot_naming_a_private_address_is_refused() {
    let logs = Logs::capture();
    let (server, host) = server(true).await;
    approve(&server, &this_binary()).await;
    let fetch = |url: &str| LaunchRequest::new("lister", "fetch").value("url", url);
    for local in [
        "http://127.0.0.1:8080/v",
        "http://localhost/v",
        "https://media.localhost/v",
        "http://[::1]/v",
        "http://10.0.0.5/v",
        "http://192.168.1.10/v",
        "http://169.254.169.254/latest/meta-data/",
        "http://2130706433/v",
    ] {
        let refused = host.launch(&fetch(local)).await.unwrap_err().to_string();
        assert!(
            refused.contains("HTTP 422") && refused.contains("this machine or a private network"),
            "{local}: {refused}"
        );
    }
    assert!(!logs.text().contains("program launched"), "{}", logs.text());
    // A public one is launched (the test binary only lists by it).
    let done = ended(&host, host.launch(&fetch("https://93.184.216.34/v")).await.unwrap()).await;
    assert_eq!(done.exit_code, Some(0), "{done:?}");
}

#[tokio::test]
async fn a_launched_programs_requests_are_held_to_public_addresses() {
    let (server, host) = server(true).await;
    approve(&server, &this_binary()).await;
    let done = ended(&host, host.launch(&LaunchRequest::new("lister", "proxied")).await.unwrap()).await;
    assert_eq!(done.exit_code, Some(0), "{done:?}");
    let answered =
        done.lines.iter().find_map(|l| l.text.strip_prefix("answered: ")).unwrap_or_else(|| panic!("{done:?}"));
    assert!(answered.starts_with("HTTP/1.1 403"), "a server on this machine, through the proxy: {answered}");
}

/// What `a_launched_programs_requests_are_held_to_public_addresses`
/// launches: a program that finds its proxy in the standard environment
/// and as its argument, and asks it for a server on this machine.
#[test]
#[ignore = "launched by a_launched_programs_requests_are_held_to_public_addresses"]
fn launched_and_fetching() {
    use std::io::{Read as _, Write as _};
    let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} isn't set"));
    let proxy = env("HTTP_PROXY");
    assert!(proxy.starts_with("http://127.0.0.1:"), "{proxy}");
    for k in ["HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"] {
        assert_eq!(env(k), proxy, "{k}");
    }
    assert_eq!((env("NO_PROXY"), env("no_proxy")), (String::new(), String::new()));
    assert!(std::env::args().any(|a| a == proxy), "given as its proxy part too");

    let origin = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = origin.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut s in origin.incoming().flatten() {
            let _ = s.read(&mut [0u8; 1024]);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nsecret");
        }
    });
    let mut s = std::net::TcpStream::connect(proxy.trim_start_matches("http://")).unwrap();
    write!(s, "GET http://{at}/ HTTP/1.1\r\nHost: {at}\r\n\r\n").unwrap();
    let mut answer = String::new();
    s.read_to_string(&mut answer).unwrap();
    assert!(!answer.contains("secret"), "{answer}");
    println!("answered: {}", answer.lines().next().unwrap_or_default());
}

/// What `a_launch_can_be_stopped_and_only_by_its_plugin` launches: a program
/// that runs until it's stopped.
#[test]
#[ignore = "launched by a_launch_can_be_stopped_and_only_by_its_plugin"]
fn launched_and_left_waiting() {
    std::thread::sleep(Duration::from_secs(120));
}

/// What `a_program_over_while_another_holds_its_output_has_ended`
/// launches: a program that starts another, sharing its output, and is over.
#[test]
#[ignore = "launched by a_program_over_while_another_holds_its_output_has_ended"]
fn launched_and_leaving_another() {
    let mut other = std::process::Command::new(std::env::current_exe().unwrap());
    #[allow(clippy::zombie_processes)] // left behind is what it's for; the test stops it
    let other = other.args(["--ignored", "--exact", "launched_and_left_waiting"]).spawn().unwrap();
    println!("left behind: {}", other.id());
}
