//! code-run-snapshot <component> <out>: boots the Code Mode guest once (its `wizer-initialize`) and writes the component
//! again with the memory that boot left, so that no run boots it. The boot asks the host two things, and gets the answers
//! `hosts/node/src/fenced_js.rs` gives every run: the fixed clock and the names of the loader's verbs. Any other import traps.

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};
use wasmtime::component::Linker;
use wasmtime::{Config, Engine, Result, Store};
use wasmtime_wizer::Wizer;

const CLOCK_MS: u64 = 1_700_000_000_000;
const VERBS: &str = include_str!("../../loader-verbs.txt");

fn main() -> Result<()> {
    let mut paths = std::env::args().skip(1);
    let (Some(from), Some(to)) = (paths.next(), paths.next()) else {
        wasmtime::bail!("usage: code-run-snapshot <component> <out>");
    };
    let engine = Engine::new(Config::new().wasm_component_model(true))?;
    let mut store = Store::new(&engine, ());
    let mut wizer = Wizer::new();
    // The component still names the export, so the module keeps it. The host never calls it.
    wizer.init_func("wizer-initialize").keep_init_func(true);
    let wasm = std::fs::read(from)?;
    let run = pin!(
        wizer.run_component(&mut store, &wasm, async |store, component| {
            let mut linker = Linker::new(&engine);
            linker.define_unknown_imports_as_traps(component)?;
            linker.allow_shadowing(true);
            let mut root = linker.root();
            root.func_wrap("clock-now-unix-ms", |_, (): ()| Ok((CLOCK_MS,)))?;
            root.func_wrap("verb-names", |_, (): ()| {
                Ok((Ok::<_, String>(
                    VERBS.lines().map(String::from).collect::<Vec<_>>(),
                ),))
            })?;
            linker.instantiate_async(store, component).await
        })
    );
    // Nothing in the boot waits on anything outside the guest.
    let Poll::Ready(booted) = run.poll(&mut Context::from_waker(Waker::noop())) else {
        wasmtime::bail!("the boot waited");
    };
    Ok(std::fs::write(to, booted?.0)?)
}
