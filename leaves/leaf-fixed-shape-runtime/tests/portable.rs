//! Portable unit tests that run on every OS (no Apple hardware required).

use std::path::Path;

use fixed_shape_runtime::{
    BackendKind, CompileBudget, DType, Error, ErrorCode, FixedShapeRuntime, FunctionSpec, LoadReport, ProbeOptions, ProbeOutcome,
    SurfaceLayout, TensorBuf, TensorMut, TensorSpec, TensorView,
    channel_argmax_agreement, compare_tensors, parse_ane_attributes, parse_mil_function_names, probe_model, rewrite_mil_for_ane, validate_inputs, validate_outputs,
};
use half::f16;

const ANE_ATTRS_PLIST: &[u8] = include_bytes!("fixtures/ane_attributes.plist");

// ---------------------------------------------------------------------------
// 1. MIL interface rewriting tests
// ---------------------------------------------------------------------------

#[test]
fn mil_rewrite_does_not_confuse_keyword_arg_name_with_int32_input_named_x() {
    let mil = concat!(
        "program(1.3)\n",
        "{\n",
        "    func main<ios18>(tensor<int32, [1, 8]> x, tensor<fp16, [1, 8]> y) {\n",
        "        string dt = const()[name = string(\"dt\"), val = string(\"fp16\")];\n",
        "        tensor<fp16, [1, 8]> x_h = cast(dtype = dt, x = x)[name = string(\"c0\")];\n",
        "        tensor<fp16, [1, 8]> out = add(x = x_h, y = y)[name = string(\"a0\")];\n",
        "    } -> (out);\n",
        "}\n",
    );

    let res = rewrite_mil_for_ane(mil).expect("keyword `x = x_h` is not a use of input `x`");
    assert!(res.text.contains("tensor<fp32, [1, 8]> x"));
    assert_eq!(res.functions[0].promoted_int32_inputs, vec!["x"]);
}

#[test]
fn mil_rewrite_leaves_fp32_only_program_byte_identical() {
    let mil = concat!(
        "program(1.3)\r\n",
        "{\r\n",
        "    func main<ios18>(tensor<fp32, [1, 64]> x) {\r\n",
        "        tensor<fp32, [1, 64]> y = relu(x = x)[name = string(\"r0\")];\r\n",
        "    } -> (y);\r\n",
        "}\r\n",
    );
    let res = rewrite_mil_for_ane(mil).expect("fp32-only program should pass untouched");
    assert_eq!(res.text, mil);
    assert!(res.functions[0].promoted_int32_inputs.is_empty());

    let names = parse_mil_function_names(mil).expect("function name discovery should succeed");
    assert_eq!(names, vec!["main"]);
}

// ---------------------------------------------------------------------------
// 2. ANE modelAttributes parsing and per-procedure symbol index tests
// ---------------------------------------------------------------------------

#[test]
fn ane_attributes_parses_all_8_functions_and_procedure_local_symbol_indices() {
    let attrs = parse_ane_attributes(ANE_ATTRS_PLIST).expect("real 8-function plist should parse");
    assert_eq!(attrs.procedures.len(), 8);

    let expected_order = [
        ("s128", 0u32, [0u32, 1], [0u32, 1, 2]),
        ("s160", 1, [2, 3], [3, 4, 5]),
        ("s256", 2, [4, 5], [6, 7, 8]),
        ("s32", 3, [6, 7], [9, 10, 11]),
        ("s384", 4, [8, 9], [12, 13, 14]),
        ("s512", 5, [10, 11], [15, 16, 17]),
        ("s64", 6, [12, 13], [18, 19, 20]),
        ("s96", 7, [14, 15], [21, 22, 23]),
    ];

    for (proc, (name, proc_id, in_idx, out_idx)) in
        attrs.procedures.iter().zip(expected_order.iter())
    {
        assert_eq!(proc.name, *name);
        assert_eq!(proc.procedure_id, *proc_id);

        // Symbol names repeat across all 8 procedures; each procedure must get its own indices.
        let got_in_indices: Vec<u32> = proc.inputs.iter().map(|p| p.symbol_index).collect();
        let got_out_indices: Vec<u32> = proc.outputs.iter().map(|p| p.symbol_index).collect();
        assert_eq!(got_in_indices, in_idx);
        assert_eq!(got_out_indices, out_idx);

        let got_in_names: Vec<&str> = proc.inputs.iter().map(|p| p.logical_name.as_str()).collect();
        let got_out_names: Vec<&str> = proc
            .outputs
            .iter()
            .map(|p| p.logical_name.as_str())
            .collect();
        assert_eq!(got_in_names, vec!["attention_mask", "x"]);
        assert_eq!(got_out_names, vec!["logits", "pooled", "proj"]);
    }

    // Spot-check s32 logits (Width=32 Float16, RowStride=64) and s128 pooled (Height=13, Width=768).
    let s32 = attrs.procedure("s32").expect("s32 present");
    let s32_logits = s32
        .outputs
        .iter()
        .find(|p| p.logical_name == "logits")
        .expect("s32 logits");
    assert_eq!(s32_logits.symbol, "logits@output");
    assert_eq!(s32_logits.symbol_index, 9);
    assert_eq!(s32_logits.layout.dtype, DType::F16);
    assert_eq!(s32_logits.layout.channels, 53);
    assert_eq!(s32_logits.layout.height, 1);
    assert_eq!(s32_logits.layout.width, 32);
    assert_eq!(s32_logits.layout.row_stride, 64);
    assert_eq!(s32_logits.layout.plane_stride, 64);
    assert_eq!(s32_logits.layout.total_bytes, 3392);
    assert!(s32_logits.layout.matches_logical_shape(&[1, 53, 1, 32]));

    let s128 = attrs.procedure("s128").expect("s128 present");
    let pooled = s128
        .outputs
        .iter()
        .find(|p| p.logical_name == "pooled")
        .expect("s128 pooled");
    assert_eq!(pooled.symbol, "pooled@output");
    assert_eq!(pooled.layout.dtype, DType::F16);
    assert_eq!(pooled.layout.channels, 1);
    assert_eq!(pooled.layout.height, 13);
    assert_eq!(pooled.layout.width, 768);
    assert_eq!(pooled.layout.row_stride, 1536);
    assert_eq!(pooled.layout.plane_stride, 19968);
    assert_eq!(pooled.layout.total_bytes, 19968);
    assert!(pooled.layout.matches_logical_shape(&[1, 13, 768]));
    assert!(!pooled.layout.matches_logical_shape(&[1, 768, 13]));
}

#[test]
fn ane_attributes_rejects_unsupported_depth_interleave_and_dtype() {
    let xml = std::str::from_utf8(ANE_ATTRS_PLIST).expect("UTF-8 XML plist");

    let bad_depth = xml.replacen(
        "<key>Depth</key>\n\t\t\t\t\t<integer>1</integer>",
        "<key>Depth</key>\n\t\t\t\t\t<integer>2</integer>",
        1,
    );
    assert_eq!(
        parse_ane_attributes(bad_depth.as_bytes())
            .unwrap_err()
            .code(),
        ErrorCode::UnsupportedLayout
    );

    let bad_interleave = xml.replacen(
        "<key>Interleave</key>\n\t\t\t\t\t<integer>1</integer>",
        "<key>Interleave</key>\n\t\t\t\t\t<integer>4</integer>",
        1,
    );
    assert_eq!(
        parse_ane_attributes(bad_interleave.as_bytes())
            .unwrap_err()
            .code(),
        ErrorCode::UnsupportedLayout
    );

    let bad_dtype = xml.replacen(
        "<key>Type</key>\n\t\t\t\t\t<string>Float32</string>",
        "<key>Type</key>\n\t\t\t\t\t<string>BFloat16</string>",
        1,
    );
    assert_eq!(
        parse_ane_attributes(bad_dtype.as_bytes())
            .unwrap_err()
            .code(),
        ErrorCode::UnsupportedLayout
    );
}

// ---------------------------------------------------------------------------
// 3. Strided copy in and out tests
// ---------------------------------------------------------------------------

#[test]
fn strided_copy_pooled_1_13_768_height_13_and_i32_to_f32_promotion() {
    // Real pooled shape [1, 13, 768] f16 mapped as (B=1, C=1, H=13, W=768) with padded row stride 1600.
    let pooled = SurfaceLayout::from_ane_fields(
        "pooled@output",
        DType::F16,
        1,
        1,
        13,
        768,
        1,
        1,
        13 * 1600,
        13 * 1600,
        1600,
    )
    .expect("valid pooled layout");
    assert!(!pooled.is_dense());
    assert!(pooled.matches_logical_shape(&[1, 13, 768]));

    let mut surface = vec![0x5Au8; pooled.total_bytes];
    let mut expected_f16 = Vec::with_capacity(13 * 768);
    for h in 0..13 {
        for w in 0..768 {
            let v = f16::from_f32((h as f32) * 0.25 + (w as f32) * 1e-3);
            expected_f16.push(v);
            let off = h * 1600 + w * 2;
            surface[off..off + 2].copy_from_slice(&v.to_ne_bytes());
        }
    }

    let mut out_buf = TensorBuf::zeros_with_dtype(DType::F16, 13 * 768);
    pooled
        .read_surface_to_dense(&surface, out_buf.as_mut().as_bytes_mut())
        .expect("read pooled");
    assert_eq!(out_buf, TensorBuf::F16(expected_f16));

    // Promoted int32 -> f32 strided write test.
    let mask_layout = SurfaceLayout::from_ane_fields(
        "attention_mask",
        DType::F32,
        1,
        2,
        2,
        3,
        1,
        1,
        2 * 128,
        128,
        64,
    )
    .expect("valid mask layout");
    let mask_i32: Vec<i32> = (0..12).collect();
    let mut mask_surface = vec![0u8; mask_layout.total_bytes];
    mask_layout
        .write_i32_as_f32_to_surface(&mask_i32, &mut mask_surface)
        .expect("i32->f32 strided write");

    let mut readback = vec![0f32; 12];
    let mut readback_view = TensorMut::F32(&mut readback);
    mask_layout
        .read_surface_to_dense(&mask_surface, readback_view.as_bytes_mut())
        .expect("readback f32");
    let expected_f32: Vec<f32> = mask_i32.iter().map(|&v| v as f32).collect();
    assert_eq!(readback, expected_f32);
}

// ---------------------------------------------------------------------------
// 4. Process compile budget tests
// ---------------------------------------------------------------------------

#[test]
fn compile_budget_enforces_cap() {
    let budget = CompileBudget::new();
    assert_eq!(budget.count(), 0);
    assert_eq!(budget.try_acquire(3).unwrap(), 1);
    assert_eq!(budget.try_acquire(3).unwrap(), 2);
    assert_eq!(budget.try_acquire(3).unwrap(), 3);
    let err = budget.try_acquire(3).unwrap_err();
    assert_eq!(err.code(), ErrorCode::CompileLimitReached);
    assert_eq!(budget.count(), 3);
}

// ---------------------------------------------------------------------------
// 5. Probe fallback order and verification tests with fake backends
// ---------------------------------------------------------------------------

struct FakeRuntime {
    backend: BackendKind,
    load_report: LoadReport,
    functions: Vec<FunctionSpec>,
    output_value: f32,
    panic_on_run: bool,
}

impl FakeRuntime {
    fn single_fn(backend: BackendKind, output_value: f32) -> Self {
        Self {
            backend,
            load_report: LoadReport {
                compile_ms: 1.5,
                load_ms: 2.5,
                cached: Some(true),
            },
            functions: vec![FunctionSpec {
                name: "s4".to_owned(),
                inputs: vec![
                    TensorSpec::new("x", DType::F32, vec![1, 4]),
                    TensorSpec::new("attention_mask", DType::I32, vec![1, 4]),
                ],
                outputs: vec![TensorSpec::new("logits", DType::F16, vec![1, 2, 1, 2])],
            }],
            output_value,
            panic_on_run: false,
        }
    }
}

impl FixedShapeRuntime for FakeRuntime {
    fn backend(&self) -> BackendKind {
        self.backend
    }

    fn load_report(&self) -> LoadReport {
        self.load_report
    }

    fn functions(&self) -> &[FunctionSpec] {
        &self.functions
    }

    fn run(
        &mut self,
        function: &str,
        inputs: &[(&str, TensorView<'_>)],
        outputs: &mut [(&str, TensorMut<'_>)],
    ) -> Result<(), Error> {
        if self.panic_on_run {
            panic!("simulated backend panic");
        }
        let spec = self
            .functions
            .iter()
            .find(|f| f.name == function)
            .ok_or_else(|| Error::new(ErrorCode::UnknownFunction, function))?;
        let _ = validate_inputs(spec, inputs)?;
        let _ = validate_outputs(spec, outputs)?;

        for (_, out) in outputs.iter_mut() {
            if let TensorMut::F16(slice) = out {
                for (i, slot) in slice.iter_mut().enumerate() {
                    *slot = f16::from_f32(self.output_value + (i as f32) * 0.25);
                }
            }
        }
        Ok(())
    }
}

#[test]
fn probe_metrics_cosine_and_channel_argmax() {
    let a = TensorBuf::F32(vec![
        0.1, 0.9, // channel 0 at w=0, w=1
        0.8, 0.2, // channel 1 at w=0, w=1
    ]);
    let b = TensorBuf::F32(vec![0.1, 0.9, 0.8, 0.2]);
    let diff = compare_tensors(&a, &b).unwrap();
    assert_eq!(diff.max_abs, 0.0);
    assert!((diff.cosine - 1.0).abs() < 1e-12);

    let (same, total) = channel_argmax_agreement(&a, &b, &[1, 2, 1, 2]).unwrap();
    assert_eq!((same, total), (2, 2));

    let zeros = TensorBuf::F32(vec![0.0; 4]);
    let zero_diff = compare_tensors(&zeros, &zeros).unwrap();
    assert_eq!(zero_diff.max_abs, 0.0);
    assert_eq!(zero_diff.cosine, 1.0);
}

#[test]
fn probe_model_falls_back_to_caller_native_on_missing_model_dir() {
    let opts = ProbeOptions::default()
        .with_native(Box::new(FakeRuntime::single_fn(BackendKind::Native, 1.0)));
    let probed = probe_model(Path::new("/nonexistent/fixed-shape-model.mlmodelc"), opts)
        .expect("caller native fallback should win");
    assert_eq!(probed.runtime.backend(), BackendKind::Native);
    assert_eq!(probed.report.attempts.len(), 3);
    assert_eq!(probed.report.attempts[0].backend, BackendKind::AneDirect);
    assert!(matches!(
        probed.report.attempts[0].outcome,
        ProbeOutcome::Failed { .. }
    ));
    assert_eq!(probed.report.attempts[1].backend, BackendKind::CoreMl);
    assert!(matches!(
        probed.report.attempts[1].outcome,
        ProbeOutcome::Failed { .. }
    ));
    assert_eq!(probed.report.attempts[2].backend, BackendKind::Native);
    assert_eq!(probed.report.attempts[2].outcome, ProbeOutcome::Selected);
}
