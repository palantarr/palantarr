//! Puts EmulatorJS in the plugin's WebAssembly module, which
//! has no image to keep them in: every file under
//! `$PALANTARR_MODULE_FILES/emulatorjs-integration/data`, listed in `FILES`.
//! Without that variable the module has none, and nothing to play with.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

const FROM: &str = "PALANTARR_MODULE_FILES";

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-env-changed={FROM}");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=emulatorjs.sha256");
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("no OUT_DIR"))?);
    let wasm = env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|arch| arch == "wasm32");
    let mut listed = vec![];
    if let Some(from) = env::var_os(FROM).filter(|from| wasm && !from.is_empty()) {
        let data = PathBuf::from(from).join("emulatorjs-integration").join("data");
        println!("cargo::rerun-if-changed={}", data.display());
        // Copied: the compiler goes by its files' times, which an image
        // build's layers don't keep true.
        list(&data, "", &out.join("data"), &mut listed)
            .map_err(|e| io::Error::other(format!("{}: {e}", data.display())))?;
        if listed.is_empty() {
            return Err(io::Error::other(format!("no files in {}", data.display())));
        }
    }
    let files = format!("static FILES: &[(&str, &[u8])] = &[{}];\n", listed.concat());
    fs::write(out.join("files.rs"), files)
}

/// Copies each file under `dir` to `to`, adding its name from there, after
/// `under`, and its bytes to `listed`.
fn list(dir: &Path, under: &str, to: &Path, listed: &mut Vec<String>) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let (path, at) = (format!("{under}{name}"), to.join(&name));
        if entry.file_type()?.is_dir() {
            list(&entry.path(), &format!("{path}/"), &at, listed)?;
        } else {
            fs::write(&at, fs::read(entry.path())?)?;
            listed.push(format!("({path:?}, include_bytes!({at:?})),\n"));
        }
    }
    Ok(())
}
