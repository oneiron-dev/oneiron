// SPDX-License-Identifier: Apache-2.0
use neon_decode::execution::*;
use serde_json::{json, Value};

const CAPABILITY: &str = "the GPU is not MTLGPUFamilyApple7 or newer";
const PIPELINE: &str = "pipeline q35_fa_tile needs 256 threads a threadgroup, the device allows 128";
const PARITY: &str = "startup parity check failed: max scaled diff 0.31 exceeds the bound 0.02";

fn run(requested: &str, outcome: MetalOutcome<&'static str>) -> (Result<Choice<&'static str>, BackendRefusal>, u32) {
    let mut calls = 0;
    let result = RequestedBackend::parse(requested).and_then(|r| {
        choose(r, || {
            calls += 1;
            outcome
        })
    });
    (result, calls)
}

#[test]
fn every_row_of_the_backend_table() {
    let ready = || MetalOutcome::Ready("device");
    let absent = || MetalOutcome::NotCompiled(METAL_NOT_COMPILED);

    assert_eq!(run("auto", ready()), (Ok(Choice::Metal("device")), 1));
    assert_eq!(run("metal", ready()), (Ok(Choice::Metal("device")), 1));
    for reason in [CAPABILITY, PIPELINE, PARITY] {
        let failed = || MetalOutcome::Failed(reason.to_owned());
        assert_eq!(run("auto", failed()), (Ok(Choice::Cpu { fallback_reason: Some(reason.to_owned()) }), 1));
        assert_eq!(run("metal", failed()), (Err(BackendRefusal::Unsupported(reason.to_owned())), 1));
        assert_eq!(run("cpu", failed()), (Ok(Choice::Cpu { fallback_reason: None }), 0));
    }
    assert_eq!(run("auto", absent()), (Ok(Choice::Cpu { fallback_reason: None }), 1));
    assert_eq!(run("metal", absent()), (Err(BackendRefusal::Unsupported(METAL_NOT_COMPILED.to_owned())), 1));
    assert_eq!(run("cpu", ready()), (Ok(Choice::Cpu { fallback_reason: None }), 0));
    assert_eq!(run("cpu", absent()), (Ok(Choice::Cpu { fallback_reason: None }), 0));

    for outcome in [ready(), absent(), MetalOutcome::Failed(PARITY.to_owned())] {
        assert_eq!(run("cuda", outcome), (Err(BackendRefusal::Unsupported(CUDA_UNSUPPORTED.to_owned())), 0));
    }
    for name in ["", "Metal", "CPU", "gpu", "rocm", "auto "] {
        assert_eq!(run(name, ready()), (Err(BackendRefusal::InvalidName), 0));
    }
}

#[test]
fn refusal_codes_and_details() {
    let unsupported = BackendRefusal::Unsupported(PARITY.to_owned());
    assert_eq!(unsupported.code(), "unsupported_backend");
    assert_eq!(unsupported.detail(), Some(PARITY));
    assert_eq!(BackendRefusal::InvalidName.code(), "invalid_request");
    assert_eq!(BackendRefusal::InvalidName.detail(), None);
}

#[test]
fn execution_objects_have_their_fixed_keys() {
    assert_eq!(Execution::Fixed { backend: "cpu" }.to_json().to_string(),
               r#"{"backend":"cpu","fallback_reason":null}"#);
    let unpacked = Execution::Cpu {
        packed_bytes: 0, packed_bytes_needed: 100, packed_bytes_limit: 99, fallback_reason: Some(PARITY.to_owned()),
    };
    assert_eq!(unpacked.to_json(), json!({"backend":"cpu","cpu_packed":false,"packed_bytes":0,
        "packed_bytes_needed":100,"packed_bytes_limit":99,"fallback_reason":PARITY}));
    let packed = Execution::Cpu { packed_bytes: 100, packed_bytes_needed: 100, packed_bytes_limit: 100, fallback_reason: None };
    assert_eq!(packed.to_json()["cpu_packed"], true);
    let check = StartupCheckReport {
        passed: true, contract: "contract".into(), max_abs_diff: 0.5, max_scaled_diff: 0.25, bound: 0.02,
        max_scaled_diff_quantised_batch: 0.03125, bound_quantised_batch: 0.05,
    };
    let metal = Execution::Metal {
        packed_bytes_needed: 7, packed_bytes_limit: 8, device: "Apple M4 Max".into(), apple_family: 9,
        startup_check: check.clone(),
    };
    let value = metal.to_json();
    assert_eq!(value.to_string(), concat!(
        r#"{"backend":"metal","packed_bytes":0,"packed_bytes_needed":7,"packed_bytes_limit":8,"#,
        r#""fallback_reason":null,"metal_device":"Apple M4 Max","metal_family":"apple9","#,
        r#""startup_check":{"passed":true,"contract":"contract","max_abs_diff":0.5,"max_scaled_diff":0.25,"bound":0.02,"#,
        r#""max_scaled_diff_quantised_batch":0.03125,"bound_quantised_batch":0.05}}"#));
    assert!(value.get("cpu_packed").is_none());
    let none = Execution::Metal {
        packed_bytes_needed: 0, packed_bytes_limit: 0, device: "d".into(), apple_family: 0, startup_check: check,
    };
    assert_eq!(none.to_json()["metal_family"], Value::Null);
}
