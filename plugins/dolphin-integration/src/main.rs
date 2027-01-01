use palantarr_plugin_dolphin_integration::Dolphin;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Dolphin::default(), runtime::Config::from_env()).await?;
    Ok(())
}
