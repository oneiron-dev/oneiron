//! macOS aarch64 integration tests against a real `.mlmodelc` directory.
//!
//! Run on an Apple Silicon Mac with
//! `FIXED_SHAPE_TEST_MLMODELC=/path/to/model.mlmodelc cargo test --features ane-direct -- --ignored`

#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::path::PathBuf;

#[path = "../examples/support/mod.rs"]
mod support;

use fixed_shape_runtime::{BackendKind, ProbeOptions, probe_model};
use support::{run_owned, seeded_inputs};

fn test_model_dir() -> PathBuf {
    let raw = std::env::var("FIXED_SHAPE_TEST_MLMODELC")
        .expect("set FIXED_SHAPE_TEST_MLMODELC to a compiled .mlmodelc directory");
    let path = PathBuf::from(raw);
    assert!(
        path.is_dir(),
        "FIXED_SHAPE_TEST_MLMODELC is not a directory: {}",
        path.display()
    );
    path
}

#[test]
#[ignore = "requires macOS aarch64 and FIXED_SHAPE_TEST_MLMODELC"]
fn probe_opens_model_and_runs_all_functions() {
    let model_dir = test_model_dir();
    let mut probed =
        probe_model(&model_dir, ProbeOptions::default()).expect("probe_model should succeed");

    if cfg!(feature = "ane-direct") {
        assert_eq!(probed.runtime.backend(), BackendKind::AneDirect);
    } else {
        assert_eq!(probed.runtime.backend(), BackendKind::CoreMl);
    }

    let functions = probed.runtime.functions().to_vec();
    assert!(!functions.is_empty());
    for (idx, func) in functions.iter().enumerate() {
        let inputs = seeded_inputs(func, 0x1000 + idx as u64).unwrap();
        let outputs = run_owned(&mut *probed.runtime, func, &inputs).unwrap();
        for (name, buf) in &outputs {
            assert!(
                buf.all_finite(),
                "non-finite output {name:?} for function {:?}",
                func.name
            );
        }
    }
}

#[cfg(feature = "ane-direct")]
#[test]
#[ignore = "requires macOS aarch64, --features ane-direct, and FIXED_SHAPE_TEST_MLMODELC"]
fn ane_direct_matches_coreml_elementwise() {
    use fixed_shape_runtime::{
        AneDirectConfig, AneDirectRuntime, CoreMlConfig, CoreMlRuntime, FixedShapeRuntime,
        FunctionProbe, ReferenceCheck, Tolerance, channel_argmax_agreement, compare_tensors,
    };

    let model_dir = test_model_dir();
    let mut coreml =
        CoreMlRuntime::open(&model_dir, &CoreMlConfig::default()).expect("Core ML open failed");
    let mut ane = AneDirectRuntime::open(&model_dir, &AneDirectConfig::default())
        .expect("AneDirect open failed");

    assert_eq!(ane.functions(), coreml.functions());

    let functions = ane.functions().to_vec();
    let mut probe_opts = ProbeOptions::default();
    let tolerance = Tolerance {
        min_cosine: 0.9999,
        max_abs: 1e-3,
    };

    for (idx, func) in functions.iter().enumerate() {
        let inputs = seeded_inputs(func, 0x51a7_0000 + idx as u64).unwrap();
        let ane_out = run_owned(&mut ane, func, &inputs).unwrap();
        let cml_out = run_owned(&mut coreml, func, &inputs).unwrap();

        for (out_spec, ((name_a, buf_a), (name_c, buf_c))) in
            func.outputs.iter().zip(ane_out.iter().zip(cml_out.iter()))
        {
            assert_eq!(name_a, name_c);
            assert!(buf_a.all_finite(), "ANE output {name_a} not finite");
            assert!(buf_c.all_finite(), "Core ML output {name_c} not finite");

            let diff = compare_tensors(buf_a, buf_c).expect("compare_tensors");
            let (same, total) =
                channel_argmax_agreement(buf_a, buf_c, &out_spec.shape).expect("argmax");
            assert!(
                diff.cosine >= tolerance.min_cosine && diff.max_abs <= tolerance.max_abs,
                "function {} output {}: cosine={} max_abs={} argmax={}/{}",
                func.name,
                name_a,
                diff.cosine,
                diff.max_abs,
                same,
                total
            );
        }

        probe_opts = probe_opts.with_function_probe(
            func.name.clone(),
            FunctionProbe {
                inputs: Some(inputs),
                reference: Some(ReferenceCheck {
                    outputs: cml_out,
                    tolerance,
                }),
            },
        );
    }

    drop(ane);
    drop(coreml);

    let probed = probe_model(&model_dir, probe_opts).expect("probe with Core ML reference");
    assert_eq!(probed.runtime.backend(), BackendKind::AneDirect);
    assert_eq!(probed.report.attempts.len(), 1);
}
