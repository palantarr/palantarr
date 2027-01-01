use palantarr_plugin_plex_integration::Plex;
use palantarr_sdk::integration::Integrated;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Integrated(Plex::default()), runtime::Config::from_env()).await?;
    Ok(())
}
