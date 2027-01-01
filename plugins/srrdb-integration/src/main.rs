use palantarr_plugin_srrdb_integration::Srrdb;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(
        palantarr_sdk::integration::Integrated(palantarr_identify_hints::Hints(Srrdb::default())),
        runtime::Config::from_env(),
    )
    .await?;
    Ok(())
}
