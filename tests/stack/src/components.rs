//! Plugins as WebAssembly components, built from this checkout for the tests
//! that run them in a plugin host (here, and the desktop app's).

use std::path::{Path, PathBuf};
use std::process::Command;

/// The root of the repository whose test this is, this one or one lifted out
/// of it: the nearest folder over the test's own that holds plugins.
pub fn repo() -> PathBuf {
    let here = std::env::current_dir().expect("a test's folder");
    here.ancestors().find(|d| d.join("plugins").is_dir()).expect("a folder of plugins over the test's").to_owned()
}

/// Cargo, for a component. In a run being `measured`, without cargo-llvm-cov's
/// wrapper of rustc: a component has no profiler to link.
fn cargo(measured: bool) -> Command {
    let mut cargo = Command::new(env!("CARGO"));
    if measured {
        cargo.env_remove("RUSTC_WRAPPER");
    }
    cargo
}

/// Builds `plugins` (their ids) for `wasm32-wasip2` in one cargo run; the
/// folder their components are in. A caller builds once per test run, so a
/// test never loads a missing or stale one.
pub fn build(plugins: &[&str]) -> Result<PathBuf, String> {
    let root = repo();
    let mut cargo = cargo(std::env::var_os("CARGO_LLVM_COV").is_some());
    cargo.current_dir(&root).args(["build", "--locked", "--target", "wasm32-wasip2", "--lib"]);
    for p in plugins {
        cargo.args(["-p", &format!("palantarr-plugin-{p}")]);
    }
    // The test package's own stand-ins for the files a module carries that
    // aren't in the repository.
    if let Ok(files) = Path::new("module-files").canonicalize() {
        cargo.env("PALANTARR_MODULE_FILES", files);
    }
    let out = cargo.output().map_err(|e| format!("running cargo: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "building the test components failed (is `rustup target add wasm32-wasip2` done?):\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), Into::into);
    Ok(target.join("wasm32-wasip2").join("debug"))
}

/// `plugin`'s component in `dir`, a folder [`build`] returned.
pub fn path(dir: &Path, plugin: &str) -> PathBuf {
    dir.join(format!("palantarr_plugin_{}.wasm", plugin.replace('-', "_")))
}

/// A `file://` URL for `path`, as an install request names a module.
pub fn file_url(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') { format!("file://{s}") } else { format!("file:///{s}") }
}

/// `plugin`'s component, of `all` those its test binary runs, which are
/// built once per run: a test never loads a missing or stale one.
#[cfg(feature = "plugin-host")]
pub fn component(all: &[&str], plugin: &str) -> PathBuf {
    static BUILT: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();
    assert!(all.contains(&plugin), "{plugin} isn't in COMPONENTS");
    match BUILT.get_or_init(|| build(all)) {
        Ok(dir) => path(dir, plugin),
        Err(e) => panic!("{e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_component_is_never_built_for_coverage() {
        let wrapper = |measured| cargo(measured).get_envs().any(|(k, v)| k == "RUSTC_WRAPPER" && v.is_none());
        assert!(wrapper(true));
        assert!(!wrapper(false), "a wrapper of the machine's own stays");
    }
}
