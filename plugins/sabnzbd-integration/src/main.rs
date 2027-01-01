use palantarr_plugin_sabnzbd_integration::Sabnzbd;
use palantarr_sdk::{integration::Integrated, runtime};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Integrated(Sabnzbd::default()), runtime::Config::from_env()).await?;
    Ok(())
}
