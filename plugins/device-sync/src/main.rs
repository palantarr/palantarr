use palantarr_plugin_device_sync::DeviceSync;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(DeviceSync, runtime::Config::from_env()).await?;
    Ok(())
}
