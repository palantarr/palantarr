use palantarr_plugin_palantarr_nfo::SidecarMetadata;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(SidecarMetadata::default(), runtime::Config::from_env()).await?;
    Ok(())
}
