//! Running yt-dlp here, as a process of the plugin's own (its image has
//! yt-dlp, ffmpeg and deno): natively only, as a component runs none.
#![cfg(not(target_arch = "wasm32"))]

use std::time::Duration;

use palantarr_downloader::prelude::*;

use crate::{Ran, YtDlpConfig};

/// The proxy every yt-dlp run fetches through: it resolves each connection
/// itself, the first and every redirect's, and reaches public addresses
/// only, so a name checked as public that yt-dlp would resolve to a
/// private one (DNS rebinding) reaches nothing.
pub async fn egress() -> Result<&'static str, String> {
    use palantarr_sdk::outbound::{Egress, Reach};
    static EGRESS: tokio::sync::OnceCell<Egress> = tokio::sync::OnceCell::const_new();
    EGRESS
        .get_or_try_init(|| Egress::start(Reach::Public))
        .await
        .map(Egress::url)
        .map_err(|e| format!("couldn't start the egress proxy: {e}"))
}

impl Ran {
    /// How a process of yt-dlp's ended, from its `out`put.
    fn of(out: &std::process::Output) -> Self {
        let lines = |b: &[u8]| String::from_utf8_lossy(b).lines().map(str::to_owned).collect();
        Ran {
            ok: out.status.success(),
            ended: format!("exited with {}", out.status),
            out: lines(&out.stdout),
            errors: lines(&out.stderr),
            launched: false,
        }
    }
}

/// Runs yt-dlp for `job`, through the egress proxy, off the async workers:
/// how it ended, or why it didn't run.
pub async fn download(cfg: &YtDlpConfig, job: &DownloadJob) -> Result<Ran, String> {
    let proxy = egress().await?;
    let args = crate::build_yt_dlp_args(cfg, job, proxy).map_err(|e| format!("yt-dlp not run: {e}"))?;
    let folder = palantarr_downloader::folder(&cfg.download_dir, job);
    let bin = cfg.yt_dlp_bin.clone();
    let res = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&folder).map_err(|e| format!("couldn't create `{}`: {e}", folder.display()))?;
        std::process::Command::new(&bin).args(&args).output().map_err(|e| format!("failed to spawn yt-dlp: {e}"))
    })
    .await;
    match res {
        Ok(Ok(out)) => Ok(Ran::of(&out)),
        Ok(Err(why)) => Err(why),
        Err(e) => Err(format!("yt-dlp task panicked: {e}")),
    }
}

/// `cmd`'s output, or an error once `deadline` passes, `cmd` killed then.
pub async fn output_within(
    cmd: &mut tokio::process::Command,
    deadline: Duration,
) -> Result<std::process::Output, PluginError> {
    let run = cmd.kill_on_drop(true).output();
    match tokio::time::timeout(deadline, run).await {
        Ok(out) => out.map_err(|e| PluginError::Upstream(format!("yt-dlp probe failed: {e}"))),
        Err(_) => Err(PluginError::Upstream(format!("yt-dlp probe timed out after {}s", deadline.as_secs_f32()))),
    }
}

/// What yt-dlp reads `url` as, run here within `deadline`: only a URL on
/// the public internet, every fetch through the egress proxy.
pub async fn probe(cfg: &YtDlpConfig, url: &str, deadline: Duration) -> Result<Ran, PluginError> {
    palantarr_downloader::public(url).await?;
    let proxy = egress().await.map_err(PluginError::Upstream)?;
    let values = [("url".to_owned(), url.to_owned())].into();
    let args = crate::native_args(&crate::probe_template(), &values, proxy).map_err(PluginError::BadRequest)?;
    let mut cmd = tokio::process::Command::new(&cfg.yt_dlp_bin);
    cmd.args(args);
    Ok(Ran::of(&output_within(&mut cmd, deadline).await?))
}

/// Whether yt-dlp runs here: its version.
pub async fn version(cfg: &YtDlpConfig) -> Result<Ran, String> {
    let bin = cfg.yt_dlp_bin.clone();
    match tokio::task::spawn_blocking(move || std::process::Command::new(&bin).arg("--version").output()).await {
        Ok(Ok(out)) => Ok(Ran::of(&out)),
        Ok(Err(e)) => Err(format!("yt-dlp binary {:?} not executable: {e}", cfg.yt_dlp_bin)),
        Err(e) => Err(format!("yt-dlp check task failed: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_probe_past_its_deadline_is_killed() {
        let marker = std::env::temp_dir().join(format!("palantarr-ytdlp-probe-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        #[cfg(windows)]
        let mut cmd = {
            let mut c = tokio::process::Command::new("cmd");
            c.args(["/C", &format!("ping -n 3 127.0.0.1 >NUL & echo late> \"{}\"", marker.display())]);
            c
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = tokio::process::Command::new("sh");
            c.args(["-c", &format!("sleep 2; touch '{}'", marker.display())]);
            c
        };
        let err = output_within(&mut cmd, Duration::from_millis(300)).await.unwrap_err();
        assert!(err.to_string().contains("timed out"), "{err}");
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert!(!marker.exists(), "the probe ran on past its deadline");
    }
}
