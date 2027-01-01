use palantarr_plugin_archive_org_integration::ArchiveOrg;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(ArchiveOrg::default()), runtime::Config::from_env()).await?;
    Ok(())
}
