use palantarr_plugin_github_integration::GitHub;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(GitHub::default(), runtime::Config::from_env()).await?;
    Ok(())
}
