use palantarr_plugin_komga_integration::Komga;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Komga::default()), runtime::Config::from_env()).await?;
    Ok(())
}
