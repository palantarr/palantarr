use palantarr_plugin_kubernetes_integration::Kubernetes;
use palantarr_sdk::runtime::{Config, serve};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    serve(Kubernetes::new(), Config::from_env()).await?;
    Ok(())
}
