use palantarr_plugin_jellyfin_integration::Jellyfin;
use palantarr_sdk::integration::Integrated;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Integrated(Jellyfin::default()), runtime::Config::from_env()).await?;
    Ok(())
}
