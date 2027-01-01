use palantarr_plugin_paperless_integration::Paperless;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Paperless::default()), runtime::Config::from_env()).await?;
    Ok(())
}
