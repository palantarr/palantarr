use palantarr_plugin_rclone_integration::Rclone;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Rclone::default(), runtime::Config::from_env()).await?;
    Ok(())
}
