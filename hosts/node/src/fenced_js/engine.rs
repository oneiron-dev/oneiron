//! What the build that compiles the component (`build.rs`) and the host that runs it must agree on.

/// The host's pin of the component. The build refuses any other bytes.
#[allow(dead_code, reason = "the build reads it")]
pub const SHA256: &str = "196d4bd23cd1c6e3bb0fb626cd290437e00298274f4ab5c7c9780d5bad6be9ee";

pub fn config() -> wasmtime::Config {
    let mut config = wasmtime::Config::new();
    // Leave room for the JS depth guard to throw, and space on the
    // async stack for host imports even at the Wasm stack limit.
    config
        .consume_fuel(true)
        .wasm_component_model(true)
        .max_wasm_stack(2 << 20)
        .async_stack_size(4 << 20);
    config
}
