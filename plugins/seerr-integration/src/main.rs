use palantarr_plugin_seerr_integration::Seerr;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Seerr::default()), runtime::Config::from_env()).await?;
    Ok(())
}
