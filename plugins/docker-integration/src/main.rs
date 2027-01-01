use palantarr_plugin_docker_integration::Docker;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Docker::default(), runtime::Config::from_env()).await?;
    Ok(())
}
