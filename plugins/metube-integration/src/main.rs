use palantarr_plugin_metube_integration::MeTube;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(MeTube::default()), runtime::Config::from_env()).await?;
    Ok(())
}
