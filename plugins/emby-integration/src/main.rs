use palantarr_plugin_emby_integration::Emby;
use palantarr_sdk::integration::Integrated;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Integrated(Emby::default()), runtime::Config::from_env()).await?;
    Ok(())
}
