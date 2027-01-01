use palantarr_plugin_palantarr_wanted::Wanted;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Wanted::default(), runtime::Config::from_env()).await?;
    Ok(())
}
