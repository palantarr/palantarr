//! `palantarr-conformance <url> [--key <key> | --server <addr>] [--writes]`:
//! checks the plugin at `url` against the contract, and exits non-zero if
//! it doesn't conform.
//!
//! `palantarr-conformance --manifests <file>`: checks plugins' manifests (a
//! JSON array, `-` for standard input) agree with each other.

use clap::Parser;
use palantarr_conformance::Writes;

/// Checks a palantarr plugin, written in any language, against the contract.
#[derive(Parser)]
#[command(name = "palantarr-conformance", version)]
struct Args {
    /// Where the plugin answers, e.g. http://localhost:8080.
    #[arg(required_unless_present = "manifests")]
    url: Option<String>,
    /// Instead, check these plugins' manifests agree with each other: a JSON
    /// array of them, in a file or (`-`) on standard input.
    #[arg(long, conflicts_with_all = ["url", "key", "server", "writes"])]
    manifests: Option<String>,
    /// The key its server gave it, when it's registered: calls without it
    /// must be refused.
    #[arg(long, conflicts_with = "server")]
    key: Option<String>,
    /// Stand in for its server at this address (e.g. 127.0.0.1:8090, where
    /// its server URL points): it registers, and is checked with the key
    /// it's given.
    #[arg(long)]
    server: Option<String>,
    /// Also send what could act: a request for an unknown item, and an
    /// event of each kind it subscribes to. Only for a plugin with nothing
    /// real behind it, never a live deployment's.
    #[arg(long)]
    writes: bool,
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let Some(url) = args.url.as_deref().map(|u| u.trim_end_matches('/')) else {
        let manifests = manifests(args.manifests.as_deref().unwrap_or("-"));
        let mut findings = palantarr_conformance::fields_agree(&manifests);
        findings.extend(palantarr_conformance::libraries_browsed(&manifests));
        findings.extend(palantarr_conformance::files_rated(&manifests));
        findings.extend(palantarr_conformance::requests_described(&manifests));
        findings.extend(palantarr_conformance::fills_placed(&manifests));
        finish(&findings);
    };
    let writes = if args.writes { Writes::Send } else { Writes::Skip };
    let findings = match &args.server {
        Some(addr) => match palantarr_conformance::StandIn::start(addr, Default::default()).await {
            Ok(server) => server.check(url, std::time::Duration::from_secs(30), writes).await,
            Err(e) => {
                eprintln!("can't listen on {addr}: {e}");
                std::process::exit(2);
            }
        },
        None => palantarr_conformance::check(url, args.key.as_deref(), writes).await,
    };
    finish(&findings);
}

/// The manifests in `path` (`-`: standard input), or the reason it exits.
fn manifests(path: &str) -> Vec<palantarr_sdk::Manifest> {
    let read = if path == "-" { std::io::read_to_string(std::io::stdin()) } else { std::fs::read_to_string(path) };
    match read.map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())) {
        Ok(manifests) => manifests,
        Err(e) => {
            eprintln!("can't read manifests from {path}: {e}");
            std::process::exit(2);
        }
    }
}

/// Reports `findings`, and exits non-zero if any has a problem.
fn finish(findings: &[palantarr_conformance::Finding]) -> ! {
    print!("{}", palantarr_conformance::report(findings));
    std::process::exit(if findings.iter().any(|f| f.problem.is_some()) { 1 } else { 0 });
}
