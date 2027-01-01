use palantarr_plugin_suwayomi_integration::Suwayomi;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Suwayomi::default()), runtime::Config::from_env()).await?;
    Ok(())
}
