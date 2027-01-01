use palantarr_plugin_yt_dlp_integration::YtDlp;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(YtDlp::default(), runtime::Config::from_env()).await?;
    Ok(())
}
