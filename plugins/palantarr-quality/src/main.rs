use palantarr_plugin_palantarr_quality::Quality;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Quality, runtime::Config::from_env()).await?;
    Ok(())
}
