use palantarr_plugin_kavita_integration::Kavita;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(Kavita::default()), runtime::Config::from_env()).await?;
    Ok(())
}
