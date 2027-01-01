use palantarr_plugin_bazarr_integration::Bazarr;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Bazarr::default()), runtime::Config::from_env()).await?;
    Ok(())
}
