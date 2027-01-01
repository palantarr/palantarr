use palantarr_plugin_palantarr_comics::Comics;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Comics::default(), runtime::Config::from_env()).await?;
    Ok(())
}
