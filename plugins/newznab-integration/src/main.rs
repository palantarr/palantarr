use palantarr_plugin_newznab_integration::Newznab;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Newznab::default(), runtime::Config::from_env()).await?;
    Ok(())
}
