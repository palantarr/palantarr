use palantarr_plugin_coverartarchive_integration::CoverArtArchive;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(CoverArtArchive::default()), runtime::Config::from_env())
        .await?;
    Ok(())
}
