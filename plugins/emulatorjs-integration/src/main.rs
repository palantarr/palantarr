use palantarr_plugin_emulatorjs_integration::EmulatorJs;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(EmulatorJs, runtime::Config::from_env()).await?;
    Ok(())
}
