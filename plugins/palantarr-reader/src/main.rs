use palantarr_plugin_palantarr_reader::PalantarrReader;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(PalantarrReader, runtime::Config::from_env()).await?;
    Ok(())
}
