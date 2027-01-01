//! Hosted plugins' compiled modules, kept between starts: compiling one
//! takes seconds, loading what was compiled before doesn't.
//!
//! A kept compilation is native code wasmtime runs as it finds it, so only
//! the host's own is loaded: each file lies beside its seal, the sha256 of
//! its bytes sealed with the deployment's key (`PALANTARR_SECRET_KEY`, never
//! beside the data). A file whose seal doesn't open, or names other bytes,
//! is compiled again and replaced.

use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use wasmtime::{Engine, component::Component};
use wasmtime_wasi_http::p2::bindings::ProxyPre;

use super::{
    bridge::{GuestState, linked},
    install::sha256_hex,
};
use crate::secrets::Sealer;

/// Where a component came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Compiled {
    /// Compiled now (and kept).
    Now,
    /// The host's own compilation, kept from before.
    Kept,
}

/// The compilations kept in a folder, and those this run has used.
#[derive(Clone)]
pub(super) struct Kept {
    dir: PathBuf,
    sealer: Sealer,
    used: Arc<Mutex<HashSet<String>>>,
}

impl Kept {
    pub(super) fn new(dir: PathBuf, sealer: Sealer) -> Self {
        Kept { dir, sealer, used: Arc::default() }
    }

    /// The module `bytes` (`sha`, its sha256), compiled for `engine`: the
    /// kept compilation, by the module's hash and the engine's, if it's
    /// the host's own; else compiled now and kept.
    pub(super) fn component(
        &self,
        engine: &Engine,
        bytes: &[u8],
        sha: &str,
    ) -> wasmtime::Result<(Component, Compiled)> {
        let name = format!("{sha}-{}", engine_tag(engine));
        if let Ok(mut used) = self.used.lock() {
            used.insert(name.clone());
        }
        if let Some(kept) = self.load(engine, &name) {
            return Ok((kept, Compiled::Kept));
        }
        let component = Component::from_binary(engine, bytes)?;
        if let Err(e) = self.keep(&component, &name) {
            tracing::warn!(error = %e, "couldn't keep a compiled plugin");
        }
        Ok((component, Compiled::Now))
    }

    /// Removes the compilations this run hasn't used: of plugins gone, or
    /// of other modules or engines.
    pub(super) fn prune(&self) {
        let used = self.used.lock().map(|u| u.clone()).unwrap_or_default();
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return };
        for path in entries.flatten().map(|e| e.path()) {
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            if !used.contains(name)
                && let Err(e) = std::fs::remove_file(&path)
            {
                tracing::warn!(file = %path.display(), error = %e, "couldn't remove a compiled plugin");
            }
        }
    }

    /// The compilation kept as `name`, if the host wrote it.
    fn load(&self, engine: &Engine, name: &str) -> Option<Component> {
        let (file, seal) = self.files(name);
        let kept = std::fs::read(&file).and_then(|bytes| Ok((bytes, std::fs::read_to_string(&seal)?)));
        let (bytes, sealed) = match kept {
            Ok(kept) => kept,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(file = %file.display(), error = %e, "a compiled plugin can't be read: compiling it again");
                }
                return None;
            }
        };
        if self.sealer.open(&context(name), sealed.trim()).as_deref() != Some(sha256_hex(&bytes).as_str()) {
            tracing::warn!(file = %file.display(), "a compiled plugin the host didn't write: compiling it again");
            return None;
        }
        // SAFETY: `deserialize` runs its bytes as wasmtime's own compilation.
        // These bytes are the ones read once above, whose sha256 the host
        // sealed with the deployment's key when it serialized them (`keep`):
        // the host's own. wasmtime refuses another version's or engine
        // configuration's itself.
        match unsafe { Component::deserialize(engine, &bytes) } {
            Ok(component) => Some(component),
            Err(e) => {
                tracing::warn!(file = %file.display(), error = %e, "a compiled plugin that doesn't load: compiling it again");
                None
            }
        }
    }

    /// Keeps `component` as `name`, sealed: the file, then its seal, each
    /// written aside and moved into place.
    fn keep(&self, component: &Component, name: &str) -> Result<(), String> {
        let (file, seal) = self.files(name);
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let bytes = component.serialize().map_err(|e| e.to_string())?;
        let sealed = self.sealer.seal(&context(name), &sha256_hex(&bytes));
        write_aside(&file, &bytes)?;
        write_aside(&seal, sealed.as_bytes())
    }

    fn files(&self, name: &str) -> (PathBuf, PathBuf) {
        (self.dir.join(format!("{name}.cwasm")), self.dir.join(format!("{name}.seal")))
    }
}

/// The module `bytes` (`sha`, its sha256) ready to run: compiled, or with
/// `kept` its kept compilation loaded; then linked.
pub(super) fn ready(
    engine: &Engine,
    bytes: &[u8],
    sha: &str,
    kept: Option<&Kept>,
) -> wasmtime::Result<ProxyPre<GuestState>> {
    let component = match kept {
        Some(kept) => kept.component(engine, bytes, sha)?.0,
        None => Component::from_binary(engine, bytes)?,
    };
    linked(engine, &component)
}

/// What a compilation's seal is sealed for: it, by name.
fn context(name: &str) -> String {
    format!("compiled plugin {name}")
}

/// What an engine's compilations are kept under: its version and
/// configuration, as wasmtime tells them apart.
fn engine_tag(engine: &Engine) -> String {
    let mut hash = DefaultHasher::new();
    engine.precompile_compatibility_hash().hash(&mut hash);
    format!("{:016x}", hash.finish())
}

/// `bytes` at `path`, written beside it first and moved there whole.
fn write_aside(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let aside =
        path.with_extension(path.extension().map_or_else(|| "part".into(), |e| format!("{}.part", e.display())));
    std::fs::write(&aside, bytes)
        .and_then(|()| std::fs::rename(&aside, path))
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The smallest component: its header alone.
    const EMPTY: &[u8] = b"\0asm\x0d\x00\x01\x00";

    fn engine(epochs: bool) -> Engine {
        let mut cfg = wasmtime::Config::new();
        cfg.wasm_component_model(true);
        cfg.epoch_interruption(epochs);
        Engine::new(&cfg).expect("an engine")
    }

    fn sealer(key: char) -> Sealer {
        Sealer::from_key(&key.to_string().repeat(64)).expect("a key")
    }

    fn got(kept: &Kept, engine: &Engine) -> Compiled {
        kept.component(engine, EMPTY, &sha256_hex(EMPTY)).expect("compiled").1
    }

    #[test]
    fn a_module_is_compiled_once_and_its_kept_compilation_loaded_after() {
        let tmp = palantarr_sdk::testing::TempDir::new("compiled-kept");
        let e = engine(true);
        let kept = Kept::new(tmp.path().join("compiled"), sealer('a'));
        assert_eq!(got(&kept, &e), Compiled::Now);
        assert_eq!(got(&kept, &e), Compiled::Kept);
        // Another run, another engine of the same configuration.
        assert_eq!(got(&Kept::new(tmp.path().join("compiled"), sealer('a')), &engine(true)), Compiled::Kept);
    }

    #[test]
    fn another_engine_configuration_compiles_again() {
        let tmp = palantarr_sdk::testing::TempDir::new("compiled-engine");
        let kept = Kept::new(tmp.path().to_path_buf(), sealer('a'));
        assert_eq!(got(&kept, &engine(true)), Compiled::Now);
        assert_eq!(got(&kept, &engine(false)), Compiled::Now);
        assert_eq!(got(&kept, &engine(true)), Compiled::Kept);
    }

    /// Only the host's own: a file changed, one sealed with another key,
    /// or one with no seal is compiled again, and replaced.
    #[test]
    fn a_compilation_the_host_didnt_write_is_never_loaded() {
        let tmp = palantarr_sdk::testing::TempDir::new("compiled-foreign");
        let (dir, e) = (tmp.path().to_path_buf(), engine(true));
        let kept = Kept::new(dir.clone(), sealer('a'));
        assert_eq!(got(&kept, &e), Compiled::Now);
        let name = format!("{}-{}", sha256_hex(EMPTY), engine_tag(&e));
        let (file, seal) = kept.files(&name);

        let mut changed = std::fs::read(&file).unwrap();
        changed.push(0);
        std::fs::write(&file, &changed).unwrap();
        assert_eq!(got(&kept, &e), Compiled::Now, "changed");
        assert_eq!(got(&kept, &e), Compiled::Kept, "replaced");

        assert_eq!(got(&Kept::new(dir, sealer('b')), &e), Compiled::Now, "another key's");
        std::fs::remove_file(&seal).unwrap();
        assert_eq!(got(&kept, &e), Compiled::Now, "no seal");
    }

    #[test]
    fn what_a_run_didnt_use_is_pruned() {
        let tmp = palantarr_sdk::testing::TempDir::new("compiled-prune");
        let dir = tmp.path().to_path_buf();
        let e = engine(true);
        assert_eq!(got(&Kept::new(dir.clone(), sealer('a')), &engine(false)), Compiled::Now);
        let kept = Kept::new(dir.clone(), sealer('a'));
        assert_eq!(got(&kept, &e), Compiled::Now);
        kept.prune();
        let left: HashSet<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name()).collect();
        let name = format!("{}-{}", sha256_hex(EMPTY), engine_tag(&e));
        assert_eq!(left, [format!("{name}.cwasm"), format!("{name}.seal")].into_iter().map(Into::into).collect());
    }
}
