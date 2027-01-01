use palantarr_plugin_mylar3_integration::Mylar3;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Mylar3::default()), runtime::Config::from_env()).await?;
    Ok(())
}
