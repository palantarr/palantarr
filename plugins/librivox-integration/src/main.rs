use palantarr_plugin_librivox_integration::LibriVox;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(LibriVox::default()), runtime::Config::from_env()).await?;
    Ok(())
}
