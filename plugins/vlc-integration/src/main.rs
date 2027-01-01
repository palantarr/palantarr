use palantarr_plugin_vlc_integration::Vlc;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Vlc::default(), runtime::Config::from_env()).await?;
    Ok(())
}
