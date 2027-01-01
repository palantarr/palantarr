use palantarr_plugin_youtube_integration::YouTube;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(YouTube::default(), runtime::Config::from_env()).await?;
    Ok(())
}
