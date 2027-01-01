use palantarr_plugin_gutenberg_integration::Gutenberg;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Gutenberg::default()), runtime::Config::from_env()).await?;
    Ok(())
}
