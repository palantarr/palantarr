use palantarr_plugin_inbox::Inbox;
use palantarr_sdk::runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::serve(Inbox::default(), runtime::Config::from_env()).await?;
    Ok(())
}
