use palantarr_plugin_kapowarr_integration::Kapowarr;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Kapowarr::default()), runtime::Config::from_env()).await?;
    Ok(())
}
