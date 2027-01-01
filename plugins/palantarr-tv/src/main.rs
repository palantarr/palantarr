use palantarr_plugin_palantarr_tv::Tv;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Tv::default(), runtime::Config::from_env()).await?;
    Ok(())
}
