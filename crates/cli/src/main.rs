use clap::Parser;
use palantarr_cli::{Cli, run};

#[tokio::main]
async fn main() {
    match run(&Cli::parse()).await {
        Ok(out) => print!("{out}"),
        Err(e) => {
            eprintln!("palantarr: {e}");
            std::process::exit(1);
        }
    }
}
