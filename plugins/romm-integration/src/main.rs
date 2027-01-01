use palantarr_plugin_romm_integration::RomM;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(RomM::default()), runtime::Config::from_env()).await?;
    Ok(())
}
