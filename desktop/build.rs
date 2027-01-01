//! Bundles the docs with the web app before Tauri embeds it, so the desktop
//! app's documentation matches its build, as the web image's does.
//!
//! Two lessons: copy the docs tree whole (a flat copy loses the
//! subfolders, and their pages 404), and watch the whole web folder, or an
//! edit to the app alone leaves Tauri embedding the old one.

use std::{fs, io, path::Path};

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let docs = root.join("docs");
    let bundled = root.join("web/assets/docs");
    println!("cargo:rerun-if-changed={}", docs.display());
    println!("cargo:rerun-if-changed={}", root.join("web").display());
    // Replace, not merge: a deleted doc must not linger in the app.
    let _ = fs::remove_dir_all(&bundled);
    copy_tree(&docs, &bundled).expect("copying docs/ into web/assets/docs");
    tauri_build::build()
}
