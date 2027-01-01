use palantarr_plugin_grimmory_integration::Grimmory;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Grimmory::default()), runtime::Config::from_env()).await?;
    Ok(())
}
