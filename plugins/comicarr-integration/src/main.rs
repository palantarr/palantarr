use palantarr_plugin_comicarr_integration::Comicarr;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Comicarr::default()), runtime::Config::from_env()).await?;
    Ok(())
}
