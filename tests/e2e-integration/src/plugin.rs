//! A plugin as the stack runs it: its own process, from its built binary,
//! registering with the server over HTTP. Any folder under `plugins/` is
//! one, by its name: nothing here lists them.

use std::{
    fs::File,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

use palantarr_sdk::Manifest;
use palantarr_stack_tests::components::repo;

/// Builds `plugins/<name>` (its binary, `palantarr-plugin-<name>`) into the
/// target directory and profile this test was built in; the binary.
pub fn build(name: &str) -> PathBuf {
    assert!(
        repo().join("plugins").join(name).join("Cargo.toml").is_file(),
        "no plugins/{name} in {}: build it beside this repository (tools/beside.mjs)",
        repo().display()
    );
    // This test runs as `<target>/<profile>/deps/<test>`.
    let exe = std::env::current_exe().unwrap();
    let profile_dir = exe.parent().and_then(Path::parent).expect("a test binary in <target>/<profile>/deps");
    let target_dir = profile_dir.parent().unwrap();
    let profile = match profile_dir.file_name().and_then(|n| n.to_str()) {
        Some("debug") => "dev".to_owned(),
        Some(p) => p.to_owned(),
        None => panic!("no profile in {}", profile_dir.display()),
    };
    let bin = format!("palantarr-plugin-{name}");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let status = Command::new(cargo)
        .args(["build", "--quiet", "--profile", &profile, "--package", &bin, "--bin", &bin, "--target-dir"])
        .arg(target_dir)
        .current_dir(repo())
        .status()
        .expect("running cargo");
    assert!(status.success(), "building {bin}: {status}");
    profile_dir.join(format!("{bin}{}", std::env::consts::EXE_SUFFIX))
}

/// What `binary` says it is (`--manifest`).
pub fn manifest(binary: &Path) -> Manifest {
    let out = Command::new(binary).arg("--manifest").env_remove("PALANTARR_PLUGIN_ID").output().unwrap();
    assert!(out.status.success(), "{} --manifest: {}", binary.display(), String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{} --manifest: {e}", binary.display()))
}

/// A plugin's process, stopped on `Drop`.
pub struct Process {
    /// Where it's reached.
    pub url: String,
    /// Its output, kept if the test fails.
    pub log: PathBuf,
    command: Command,
    child: Child,
}

impl Process {
    /// Starts `binary` on a free port, registering with the plugins' API at
    /// `server`, as its deployment configures it; its output to a file.
    pub fn start(binary: &Path, id: &str, server: &str) -> Self {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{port}");
        let log = std::env::temp_dir().join(format!("palantarr-e2e-{}-{id}-{port}.log", std::process::id()));
        let out = File::create(&log).unwrap();
        let mut cmd = Command::new(binary);
        for unset in [
            "PALANTARR_PLUGIN_ID",
            "PALANTARR_PLUGIN_NAME",
            "PALANTARR_PLUGIN_TOKEN",
            "PALANTARR_PLUGIN_TOKEN_FILE",
            "PALANTARR_INSTALL_SOURCE",
        ] {
            cmd.env_remove(unset);
        }
        cmd.env("PORT", port.to_string())
            .env("PALANTARR_SERVER_URL", server)
            .env("PALANTARR_PLUGIN_URL", &url)
            .stdin(Stdio::null())
            .stdout(out.try_clone().unwrap())
            .stderr(out);
        let child = cmd.spawn().unwrap_or_else(|e| panic!("starting {}: {e}", binary.display()));
        Self { url, log, command: cmd, child }
    }

    /// Kills it, whatever it's doing, and starts it again where it was.
    pub fn restart(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.child = self.command.spawn().expect("started before");
    }

    /// The end of its output.
    pub fn logs(&self) -> String {
        let all = std::fs::read_to_string(&self.log).unwrap_or_default();
        let lines: Vec<&str> = all.lines().collect();
        lines[lines.len().saturating_sub(100)..].join("\n")
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Kept when a test fails, to read.
        if !std::thread::panicking() {
            let _ = std::fs::remove_file(&self.log);
        }
    }
}
