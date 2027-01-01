use palantarr_plugin_palantarr_videos::Videos;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Videos, runtime::Config::from_env()).await?;
    Ok(())
}
