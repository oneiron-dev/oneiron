//! Compiles the Code Mode component for the machine this host is built for, so that no running host compiles it.

use std::{env, fs, path::Path};
use wasmtime::{Engine, OptLevel};

#[path = "src/fenced_js/engine.rs"]
mod engine;

const COMPONENT: &str = "../../components/code-run-quickjs/artifacts/quickjs-first-party.wasm";

fn main() {
    for read in [COMPONENT, "build.rs", "src/fenced_js/engine.rs"] {
        println!("cargo::rerun-if-changed={read}");
    }
    let component = fs::read(COMPONENT).unwrap();
    let digest = ring::digest::digest(&ring::digest::SHA256, &component);
    let digest: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(digest, engine::SHA256, "wrong QuickJS pin");
    let mut config = engine::config();
    // The target by name: the code asks no more of a processor than its kind has.
    config.target(&env::var("TARGET").unwrap()).unwrap();
    config.cranelift_opt_level(OptLevel::Speed);
    let engine = Engine::new(&config).unwrap();
    let native = engine.precompile_component(&component).unwrap();
    let out = env::var("OUT_DIR").unwrap();
    fs::write(Path::new(&out).join("code-run.cwasm"), native).unwrap();
}
