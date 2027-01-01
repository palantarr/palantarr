use palantarr_plugin_qbittorrent_integration::QBittorrent;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(palantarr_sdk::integration::Integrated(QBittorrent::default()), runtime::Config::from_env()).await?;
    Ok(())
}
