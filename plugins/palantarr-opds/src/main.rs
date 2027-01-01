use palantarr_plugin_palantarr_opds::Opds;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Opds, runtime::Config::from_env()).await?;
    Ok(())
}
