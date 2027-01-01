//! A hosted plugin's time: the engine's epoch ticks on its own thread, and
//! a guest yields to the runtime at every tick until its call's deadline,
//! where it traps. A guest in a loop holds no worker, and a call dropped
//! at its deadline stops at its next tick.

use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

use wasmtime::{Config as WasmConfig, Engine, Store, UpdateDeadline};

/// How often the epoch ticks: how long a guest runs between yields.
const EPOCH_TICK: Duration = Duration::from_millis(100);

/// The engine's epoch ticker: it stops when dropped.
pub(super) struct Ticker(#[expect(dead_code, reason = "held to be dropped: that ends the thread")] mpsc::Sender<()>);

/// The engine hosted plugins run on, and its ticker. The ticker is a
/// thread, not a task: guests busy on every worker can't stop it.
pub(super) fn engine() -> Result<(Engine, Ticker), String> {
    let mut cfg = WasmConfig::new();
    cfg.wasm_component_model(true);
    cfg.epoch_interruption(true);
    let engine = Engine::new(&cfg).map_err(|e| format!("wasmtime engine: {e}"))?;
    let (stop, stopped) = mpsc::channel::<()>();
    let ticking = engine.clone();
    std::thread::Builder::new()
        .name("wasm-epoch".into())
        .spawn(move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) = stopped.recv_timeout(EPOCH_TICK) {
                ticking.increment_epoch();
            }
        })
        .map_err(|e| format!("wasm epoch ticker: {e}"))?;
    Ok((engine, Ticker(stop)))
}

/// Holds a guest to `deadline`: it yields to the runtime at every tick,
/// and traps at the first tick past it.
pub(super) fn keep_to<T>(store: &mut Store<T>, deadline: Instant) {
    store.set_epoch_deadline(1);
    store.epoch_deadline_callback(move |_| {
        if Instant::now() >= deadline {
            Err(wasmtime::format_err!("the plugin ran past its call's deadline"))
        } else {
            Ok(UpdateDeadline::Yield(1))
        }
    });
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    use wasmtime::{Instance, Module};

    use super::*;

    /// `(module (func (export "spin") (loop (br 0))))`
    const SPIN: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // magic, version
        0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type: () -> ()
        0x03, 0x02, 0x01, 0x00, // function 0 of type 0
        0x07, 0x08, 0x01, 0x04, b's', b'p', b'i', b'n', 0x00, 0x00, // export "spin"
        0x0a, 0x09, 0x01, 0x07, 0x00, 0x03, 0x40, 0x0c, 0x00, 0x0b, 0x0b, // loop { br 0 }
    ];

    #[tokio::test(flavor = "current_thread")]
    async fn a_spinning_guest_lets_the_runtime_work_and_traps_at_its_deadline() {
        let (engine, _ticker) = engine().expect("the engine builds");
        let module = Module::new(&engine, SPIN).expect("the module compiles");
        let mut store = Store::new(&engine, ());
        let started = Instant::now();
        keep_to(&mut store, started + Duration::from_millis(500));
        let instance = Instance::new_async(&mut store, &module, &[]).await.expect("it instantiates");
        let spin = instance.get_typed_func::<(), ()>(&mut store, "spin").expect("it exports spin");

        // On this one thread, another task runs only if the guest yields.
        let ran = Arc::new(AtomicBool::new(false));
        let other = ran.clone();
        tokio::spawn(async move { other.store(true, Ordering::SeqCst) });

        let ended = spin.call_async(&mut store, ()).await;
        assert!(ended.is_err(), "a guest in a loop traps");
        assert!(ran.load(Ordering::SeqCst), "the runtime ran another task meanwhile");
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(500), "it ran to its deadline: {took:?}");
        assert!(took < Duration::from_secs(60), "and stopped there: {took:?}");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_dropped_call_stops_its_guest() {
        let (engine, _ticker) = engine().expect("the engine builds");
        let module = Module::new(&engine, SPIN).expect("the module compiles");
        let mut store = Store::new(&engine, ());
        keep_to(&mut store, Instant::now() + Duration::from_secs(600));
        let instance = Instance::new_async(&mut store, &module, &[]).await.expect("it instantiates");
        let spin = instance.get_typed_func::<(), ()>(&mut store, "spin").expect("it exports spin");

        let started = Instant::now();
        let call = spin.call_async(&mut store, ());
        let timed_out = tokio::time::timeout(Duration::from_millis(300), call).await;
        assert!(timed_out.is_err(), "the call is dropped at its timeout");
        assert!(started.elapsed() < Duration::from_secs(60), "long before the guest's own deadline");
    }
}
