//! macOS aarch64 integration tests against a real `.mlmodelc` directory.
//!
//! Run on an Apple Silicon Mac with:
//! `FIXED_SHAPE_TEST_MLMODELC=/path/to/model.mlmodelc cargo test --features ane-direct -- --ignored`

#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::path::PathBuf;

use fixed_shape_runtime::{
    BackendKind, DType, FixedShapeRuntime, FunctionSpec, ProbeOptions, TensorBuf, TensorMut,
    TensorView, probe_model,
};
use half::f16;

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

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_unit_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        ((bits as f64) + 0.5) / ((1u64 << 53) as f64)
    }

    fn next_normal(&mut self, std: f64) -> f32 {
        let u1 = self.next_unit_f64().max(1e-12);
        let u2 = self.next_unit_f64();
        let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
        (z * std) as f32
    }
}

fn seeded_inputs(func: &FunctionSpec, seed: u64) -> Vec<(String, TensorBuf)> {
    let mut rng = SplitMix64(seed);
    func.inputs
        .iter()
        .map(|spec| {
            let count = spec.element_count().expect("valid shape");
            let buf = if spec.name == "attention_mask" {
                let len = *spec.shape.last().unwrap_or(&count);
                let half_len = len / 2;
                match spec.dtype {
                    DType::I32 => TensorBuf::I32(
                        (0..count)
                            .map(|i| if (i % len) < half_len { 1 } else { 0 })
                            .collect(),
                    ),
                    DType::F32 => TensorBuf::F32(
                        (0..count)
                            .map(|i| if (i % len) < half_len { 1.0 } else { 0.0 })
                            .collect(),
                    ),
                    DType::F16 => TensorBuf::F16(
                        (0..count)
                            .map(|i| {
                                if (i % len) < half_len {
                                    f16::ONE
                                } else {
                                    f16::ZERO
                                }
                            })
                            .collect(),
                    ),
                    other => TensorBuf::zeros_with_dtype(other, count),
                }
            } else {
                match spec.dtype {
                    DType::F32 => {
                        TensorBuf::F32((0..count).map(|_| rng.next_normal(0.05)).collect())
                    }
                    DType::F16 => TensorBuf::F16(
                        (0..count)
                            .map(|_| f16::from_f32(rng.next_normal(0.05)))
                            .collect(),
                    ),
                    DType::I32 => {
                        TensorBuf::I32((0..count).map(|_| (rng.next_u64() % 16) as i32).collect())
                    }
                    other => TensorBuf::zeros_with_dtype(other, count),
                }
            };
            (spec.name.clone(), buf)
        })
        .collect()
}

fn run_owned(
    rt: &mut dyn FixedShapeRuntime,
    func: &FunctionSpec,
    inputs: &[(String, TensorBuf)],
) -> Vec<(String, TensorBuf)> {
    let mut outputs: Vec<(String, TensorBuf)> = func
        .outputs
        .iter()
        .map(|spec| (spec.name.clone(), TensorBuf::zeros(spec).expect("alloc out")))
        .collect();
    let in_views: Vec<(&str, TensorView<'_>)> = inputs
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_view()))
        .collect();
    let mut out_muts: Vec<(&str, TensorMut<'_>)> = outputs
        .iter_mut()
        .map(|(n, b)| (n.as_str(), b.as_mut()))
        .collect();
    rt.run(&func.name, &in_views, &mut out_muts)
        .expect("runtime.run failed");
    outputs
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
        let inputs = seeded_inputs(func, 0x1000 + idx as u64);
        let outputs = run_owned(&mut *probed.runtime, func, &inputs);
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
        AneDirectConfig, AneDirectRuntime, CoreMlConfig, CoreMlRuntime, FunctionProbe,
        ReferenceCheck, Tolerance, channel_argmax_agreement, compare_tensors,
    };

    let model_dir = test_model_dir();
    let mut coreml =
        CoreMlRuntime::open(&model_dir, &CoreMlConfig::default()).expect("Core ML open failed");
    let mut ane = AneDirectRuntime::open(&model_dir, &AneDirectConfig::default())
        .expect("AneDirect open failed");

    assert_eq!(ane.functions(), coreml.functions());

    let functions = ane.functions().to_vec();
    let mut probe_opts = ProbeOptions::default();

    for (idx, func) in functions.iter().enumerate() {
        let inputs = seeded_inputs(func, 0x51a7_0000 + idx as u64);
        let ane_out = run_owned(&mut ane, func, &inputs);
        let cml_out = run_owned(&mut coreml, func, &inputs);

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
                diff.cosine >= 0.9999 && diff.max_abs <= 1e-3,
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
                    tolerance: Tolerance {
                        min_cosine: 0.9999,
                        max_abs: 1e-3,
                    },
                }),
            },
        );
    }

    drop(ane);
    drop(coreml);

    // Verify probe selects AneDirect when verified against Core ML references.
    let probed = probe_model(&model_dir, probe_opts).expect("probe with Core ML reference");
    assert_eq!(probed.runtime.backend(), BackendKind::AneDirect);
    assert_eq!(probed.report.attempts.len(), 1);
}
