use palantarr_plugin_palantarr_fingerprinter::Fingerprinter;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Fingerprinter, runtime::Config::from_env()).await?;
    Ok(())
}
