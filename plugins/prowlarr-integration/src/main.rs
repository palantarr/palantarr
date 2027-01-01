use palantarr_plugin_prowlarr_integration::Prowlarr;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Prowlarr::default()), runtime::Config::from_env()).await?;
    Ok(())
}
