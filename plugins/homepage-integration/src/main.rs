use palantarr_plugin_homepage_integration::Homepage;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Homepage::default(), runtime::Config::from_env()).await?;
    Ok(())
}
