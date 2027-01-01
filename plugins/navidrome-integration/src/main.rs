use palantarr_plugin_navidrome_integration::Navidrome;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Navidrome::default()), runtime::Config::from_env()).await?;
    Ok(())
}
