//! Hosted (a WebAssembly component, which runs no process), yt-dlp runs
//! through the server's launcher: its templates filled with the values it
//! runs them with natively, each download followed by the queue job to its
//! end and stopped when it's removed, and every refusal said.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_plugin_yt_dlp_integration::{YtDlp, YtDlpConfig, build_yt_dlp_args, download_values, programs};
use palantarr_sdk::{
    LaunchRequest, SearchQuery,
    downloads::DownloadJob,
    testing::{FakeLaunch, FakeServer, eventually},
};
use serde_json::{Value, json};

const URL: &str = "https://video.example/watch?v=1";

fn hosted() -> YtDlpConfig {
    YtDlpConfig { launched: true, allowed_hosts: vec!["video.example".into()], ..Default::default() }
}

/// A launch that writes `lines` (`!` first: on standard error) and exits
/// with `exit_code`, said to be running the first `running_for` times it's
/// asked about.
fn writes(lines: &[&str], exit_code: i32, running_for: usize) -> FakeLaunch {
    let lines = lines.iter().map(|l| (l.starts_with('!'), l.trim_start_matches('!').to_owned())).collect();
    FakeLaunch { lines, exit_code, running_for }
}

async fn submit(plugin: &YtDlp, cfg: &YtDlpConfig) -> Value {
    let asked = json!({ "url": URL, "category": "films", "media_type": "video" });
    palantarr_downloader::capability(plugin, cfg, "download.submit", asked).await.unwrap()
}

/// The one job in the queue, as it's listed.
async fn the_job(plugin: &YtDlp, cfg: &YtDlpConfig) -> Value {
    let q = palantarr_downloader::capability(plugin, cfg, "queue", json!({})).await.unwrap();
    q["items"][0].clone()
}

/// The job `submit` makes, as yt-dlp's values are filled for it.
fn submitted() -> DownloadJob {
    DownloadJob { category: Some("films".into()), ..DownloadJob::new("i", URL, "t", false) }
}

#[test]
fn hosted_and_natively_yt_dlp_gets_the_same_arguments() {
    let cfg = YtDlpConfig { format: "best".into(), ..hosted() };
    let values = download_values(&cfg, &submitted());
    let yt_dlp = programs().into_iter().find(|p| p.name == "yt-dlp").unwrap();
    let launched = yt_dlp.template("download").unwrap().render(&values, |_, _| None, |_| None, Some("http://p:1"));
    assert_eq!(launched.unwrap(), build_yt_dlp_args(&cfg, &submitted(), "http://p:1").unwrap());
}

#[tokio::test]
async fn hosted_a_download_runs_through_the_launcher_and_the_queue_job_follows_it_to_its_end() {
    let server = FakeServer::start().await;
    let done = "/media/downloads/films/A [1].mkv";
    server.answer_launches(move |_| Ok(writes(&["[download]  50.0% of 10.00MiB", done], 0, 2)));
    let (plugin, cfg) = (YtDlp::default(), hosted());
    server
        .within(async {
            assert_eq!(submit(&plugin, &cfg).await["status"], "downloading");
            let job = the_job(&plugin, &cfg).await;
            assert_eq!((job["status"].as_str(), job["progress"].as_f64()), (Some("downloading"), Some(50.0)), "{job}");
            plugin.follow_hosted(&cfg).await;
            let job = the_job(&plugin, &cfg).await;
            assert_eq!((job["status"].as_str(), job["path"].as_str()), (Some("completed"), Some(done)), "{job}");
        })
        .await;
    let launched = server.launched();
    assert_eq!(launched.len(), 1, "launched once, then followed");
    let want =
        LaunchRequest { values: download_values(&cfg, &submitted()), ..LaunchRequest::new("yt-dlp", "download") };
    assert_eq!(launched[0].0, want);
    assert!(server.events().iter().any(|e| e.kind == "download.completed"), "{:?}", server.events());
}

/// Waits for the one job's progress to be `percent`.
async fn progress_reaches(plugin: &YtDlp, cfg: &YtDlpConfig, percent: f64) {
    let job = eventually(|| the_job(plugin, cfg), |job| job["progress"].as_f64() == Some(percent)).await;
    assert_eq!(job["progress"].as_f64(), Some(percent), "{job}");
}

#[tokio::test]
async fn hosted_a_downloads_progress_follows_its_launch_as_it_writes() {
    let server = FakeServer::start().await;
    server.answer_launches(|_| Ok(writes(&[], 0, usize::MAX)));
    let (plugin, cfg) = (YtDlp::default(), hosted());
    let done = "/media/downloads/films/A [1].mkv";
    server
        .within(async {
            submit(&plugin, &cfg).await;
            let writing = async {
                for percent in [10.0, 60.0] {
                    server.launch_writes("launch-1", false, &format!("[download]  {percent:.1}% of 10.00MiB"));
                    progress_reaches(&plugin, &cfg, percent).await;
                }
                server.launch_writes("launch-1", false, done);
                server.launch_exits("launch-1", 0);
            };
            let (outcome, ()) = tokio::join!(plugin.follow_hosted(&cfg), writing);
            assert!(outcome.ok, "{}", outcome.message);
            let job = the_job(&plugin, &cfg).await;
            assert_eq!((job["status"].as_str(), job["path"].as_str()), (Some("completed"), Some(done)), "{job}");
        })
        .await;
    assert_eq!(server.events().iter().filter(|e| e.kind == "download.completed").count(), 1);
}

#[tokio::test]
async fn a_hosted_download_removed_while_its_followed_stays_removed() {
    let server = FakeServer::start().await;
    server.answer_launches(|_| Ok(writes(&[], 0, usize::MAX)));
    let (plugin, cfg) = (YtDlp::default(), hosted());
    let left = server
        .within(async {
            let id = submit(&plugin, &cfg).await["id"].clone();
            let removing = async {
                server.launch_writes("launch-1", false, "[download]  10.0% of 10.00MiB");
                progress_reaches(&plugin, &cfg, 10.0).await;
                let removed = json!({ "id": id, "delete_files": false });
                palantarr_downloader::capability(&plugin, &cfg, "download.remove", removed).await.unwrap();
            };
            tokio::join!(plugin.follow_hosted(&cfg), removing);
            palantarr_downloader::capability(&plugin, &cfg, "queue", json!({})).await.unwrap()
        })
        .await;
    assert_eq!(left["items"], json!([]), "{left}");
    assert_eq!(server.launched().iter().map(|(_, stopped)| *stopped).collect::<Vec<_>>(), [true]);
    assert!(server.events().iter().all(|e| e.kind != "download.failed"), "{:?}", server.events());
}

#[tokio::test]
async fn hosted_without_a_launcher_a_download_fails_saying_so() {
    let server = FakeServer::start().await;
    let (plugin, cfg) = (YtDlp::default(), hosted());
    let job = server
        .within(async {
            submit(&plugin, &cfg).await;
            the_job(&plugin, &cfg).await
        })
        .await;
    assert_eq!(job["status"], "failed");
    let error = job["error"].as_str().unwrap();
    assert!(error.contains("no launcher here") && error.contains("own image"), "{error}");
}

#[tokio::test]
async fn hosted_an_unapproved_program_says_what_to_approve_and_where() {
    let server = FakeServer::start().await;
    let why = "yt-dlp-integration isn't approved to run ffmpeg: an admin approves it on the Plugins page, with its path on this machine";
    server.answer_launches(move |_| Err((403, why.to_owned())));
    let (plugin, cfg) = (YtDlp::default(), hosted());
    let (job, check) = server
        .within(async {
            submit(&plugin, &cfg).await;
            (the_job(&plugin, &cfg).await, plugin.check_binary_with(&cfg).await)
        })
        .await;
    assert_eq!((job["status"].as_str(), job["error"].as_str()), (Some("failed"), Some(why)), "{job}");
    assert!(!check.ok && check.message.contains(why), "{}", check.message);
}

#[tokio::test]
async fn hosted_a_failed_download_says_what_yt_dlp_wrote() {
    let server = FakeServer::start().await;
    server.answer_launches(|_| Ok(writes(&["!WARNING: slow", "!ERROR: video unavailable"], 1, 0)));
    let (plugin, cfg) = (YtDlp::default(), hosted());
    let job = server
        .within(async {
            submit(&plugin, &cfg).await;
            the_job(&plugin, &cfg).await
        })
        .await;
    assert_eq!(job["status"], "failed");
    assert!(job["error"].as_str().unwrap().ends_with("ERROR: video unavailable"), "{job}");
}

#[tokio::test]
async fn removing_a_hosted_download_stops_its_launch() {
    let server = FakeServer::start().await;
    server.answer_launches(|_| Ok(writes(&[], 0, 100)));
    let (plugin, cfg) = (YtDlp::default(), hosted());
    server
        .within(async {
            let id = submit(&plugin, &cfg).await["id"].clone();
            let removed = json!({ "id": id, "delete_files": false });
            palantarr_downloader::capability(&plugin, &cfg, "download.remove", removed).await.unwrap();
        })
        .await;
    assert_eq!(server.launched().iter().map(|(_, stopped)| *stopped).collect::<Vec<_>>(), [true]);
}

#[tokio::test]
async fn hosted_search_reads_a_url_through_the_launcher() {
    let server = FakeServer::start().await;
    let entry = r#"{"title": "A clip", "webpage_url": "https://video.example/watch?v=1", "uploader": "Studio"}"#;
    server.answer_launches(move |_| Ok(writes(&[entry, "", "not json"], 0, 1)));
    let query = SearchQuery { q: URL.into(), media_type: Some("video".into()) };
    let found = server.within(palantarr_plugin_yt_dlp_integration::search_with(&hosted(), &query)).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].item.title.as_str(), found[0].item.subtitle.as_deref()), ("A clip", Some("Studio")));
    let asked = &server.launched()[0].0;
    assert_eq!((asked.template.as_str(), asked.values.get("url").map(String::as_str)), ("probe", Some(URL)));
}

#[tokio::test]
async fn hosted_the_doctor_check_runs_yt_dlp_through_the_launcher() {
    let server = FakeServer::start().await;
    server.answer_launches(|_| Ok(writes(&["2026.10.26"], 0, 1)));
    let check = server.within(YtDlp::default().check_binary_with(&hosted())).await;
    assert!(check.ok && check.message.contains("2026.10.26"), "{}", check.message);
    assert_eq!(server.launched()[0].0, LaunchRequest::new("yt-dlp", "version"));
}
