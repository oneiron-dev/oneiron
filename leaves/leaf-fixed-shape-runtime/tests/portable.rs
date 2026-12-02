//! Portable unit tests that run on every OS (no Apple hardware required).

use std::collections::BTreeMap;
use std::path::Path;

use fixed_shape_runtime::{
    BackendCandidate, BackendKind, CompileBudget, DType, Error, ErrorCode, FixedShapeRuntime,
    FunctionProbe, FunctionSpec, LoadReport, ProbeOptions, ProbeOutcome, ReferenceCheck,
    SurfaceLayout, TensorBuf, TensorMut, TensorSpec, TensorView, Tolerance,
    channel_argmax_agreement, compare_tensors, parse_ane_attributes, parse_mil_function_names,
    probe_candidates, probe_model, rewrite_mil_for_ane, validate_inputs, validate_outputs,
};
use half::f16;

const MIL_EXCERPT: &str = include_str!("fixtures/model-mil-excerpt.txt");
const ANE_ATTRS_PLIST: &[u8] = include_bytes!("fixtures/ane_attributes.plist");

// ---------------------------------------------------------------------------
// 1. MIL interface rewriting tests
// ---------------------------------------------------------------------------

#[test]
fn mil_rewrite_excerpt_accepts_int32_mask_and_preserves_other_bytes() {
    let res = rewrite_mil_for_ane(MIL_EXCERPT).expect("excerpt should rewrite cleanly");

    // Only the single `int32` in `tensor<int32, [1, 128]> attention_mask` changes to `fp32`.
    let expected = MIL_EXCERPT.replacen(
        "tensor<int32, [1, 128]> attention_mask",
        "tensor<fp32, [1, 128]> attention_mask",
        1,
    );
    assert_eq!(res.text, expected);
    assert_ne!(res.text, MIL_EXCERPT);

    // Local int32 constants and the fp32 `x` input remain untouched.
    assert!(res.text.contains("tensor<fp32, [1, 768, 1, 128]> x"));
    assert!(res.text.contains("tensor<int32, [1]> var_54_axes_0 = const()"));

    assert_eq!(res.functions.len(), 1);
    let f = &res.functions[0];
    assert_eq!(f.name, "s128");
    assert_eq!(f.promoted_int32_inputs, vec!["attention_mask"]);
    // Caller-facing logical interface still declares attention_mask as i32.
    assert_eq!(
        f.inputs,
        vec![
            TensorSpec::new("attention_mask", DType::I32, vec![1, 128]),
            TensorSpec::new("x", DType::F32, vec![1, 768, 1, 128]),
        ]
    );
    assert_eq!(
        f.outputs,
        vec![
            TensorSpec::new("logits", DType::F16, vec![1, 53, 1, 128]),
            TensorSpec::new("proj", DType::F16, vec![1, 128, 1, 128]),
            TensorSpec::new("pooled", DType::F16, vec![1, 13, 768]),
        ]
    );
}

#[test]
fn mil_rewrite_small_accepted_int32_mask_and_untouched_fp32_input() {
    let mil = concat!(
        "program(1.3)\n",
        "{\n",
        "    func s32<ios18>(tensor<int32, [1, 32]> mask, tensor<fp32, [1, 4, 1, 32]> x) {\n",
        "        string dt = const()[name = string(\"dt\"), val = string(\"fp16\")];\n",
        "        tensor<fp16, [1, 32]> mask_h = cast(dtype = dt, x = mask)[name = string(\"mask\")];\n",
        "        tensor<fp16, [1, 4, 1, 32]> x_h = cast(dtype = dt, x = x)[name = string(\"c1\")];\n",
        "        tensor<fp16, [1, 4, 1, 32]> out = add(x = x_h, y = mask_h)[name = string(\"a0\")];\n",
        "    } -> (out);\n",
        "}\n",
    );

    let res = rewrite_mil_for_ane(mil).expect("valid int32 cast to fp16 should succeed");
    assert_eq!(
        res.text,
        mil.replacen(
            "tensor<int32, [1, 32]> mask",
            "tensor<fp32, [1, 32]> mask",
            1
        )
    );
    assert_eq!(res.functions[0].promoted_int32_inputs, vec!["mask"]);
}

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
fn mil_rewrite_refuses_int32_used_outside_fp16_cast() {
    let mil = concat!(
        "program(1.3)\n",
        "{\n",
        "    func bad<ios18>(tensor<int32, [1, 16]> ids) {\n",
        "        string dt = const()[name = string(\"dt\"), val = string(\"fp16\")];\n",
        "        tensor<fp16, [1, 16]> a = cast(dtype = dt, x = ids)[name = string(\"c0\")];\n",
        "        tensor<int32, [1, 16]> b = add(x = ids, y = ids)[name = string(\"add0\")];\n",
        "    } -> (a);\n",
        "}\n",
    );

    let err = rewrite_mil_for_ane(mil).expect_err("int32 used in add must be refused");
    assert_eq!(err.code(), ErrorCode::UnsupportedInt32Input);
}

#[test]
fn mil_rewrite_refuses_int32_cast_to_non_fp16() {
    let mil = concat!(
        "program(1.3)\n",
        "{\n",
        "    func bad_cast<ios18>(tensor<int32, [1, 16]> mask) {\n",
        "        string dt = const()[name = string(\"dt\"), val = string(\"fp32\")];\n",
        "        tensor<fp32, [1, 16]> out = cast(dtype = dt, x = mask)[name = string(\"c0\")];\n",
        "    } -> (out);\n",
        "}\n",
    );

    let err = rewrite_mil_for_ane(mil).expect_err("cast to fp32 must be refused");
    assert_eq!(err.code(), ErrorCode::UnsupportedInt32Input);
}

#[test]
fn mil_rewrite_refuses_int32_returned_directly_or_unused() {
    let returned = concat!(
        "program(1.3)\n",
        "{\n",
        "    func ret<ios18>(tensor<int32, [1, 4]> mask) {\n",
        "        string dt = const()[name = string(\"dt\"), val = string(\"fp16\")];\n",
        "        tensor<fp16, [1, 4]> h = cast(dtype = dt, x = mask)[name = string(\"c0\")];\n",
        "    } -> (mask);\n",
        "}\n",
    );
    assert_eq!(
        rewrite_mil_for_ane(returned).unwrap_err().code(),
        ErrorCode::UnsupportedInt32Input
    );

    let unused = concat!(
        "program(1.3)\n",
        "{\n",
        "    func unused<ios18>(tensor<int32, [1, 4]> mask, tensor<fp32, [1, 4]> x) {\n",
        "        tensor<fp32, [1, 4]> y = add(x = x, y = x)[name = string(\"a0\")];\n",
        "    } -> (y);\n",
        "}\n",
    );
    assert_eq!(
        rewrite_mil_for_ane(unused).unwrap_err().code(),
        ErrorCode::UnsupportedInt32Input
    );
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
fn strided_copy_padded_f16_rows_and_exact_64_byte_row() {
    // Case A: Width=20 f16 (40 bytes per row) padded to 64-byte RowStride, 3 channels, 2 rows.
    let layout_padded = SurfaceLayout::from_ane_fields(
        "padded@output",
        DType::F16,
        1,
        3,
        2,
        20,
        1,
        1,
        3 * 128,
        128,
        64,
    )
    .expect("valid padded layout");
    assert!(!layout_padded.is_dense());
    assert_eq!(layout_padded.row_bytes(), 40);
    assert_eq!(layout_padded.total_bytes, 384);

    let dense_in: Vec<u8> = (0..layout_padded.dense_bytes())
        .map(|i| ((i * 37 + 11) % 251) as u8)
        .collect();
    // Fill surface with sentinel 0xA5 to verify padding gaps are untouched on write and ignored on read.
    let mut surface = vec![0xA5u8; layout_padded.total_bytes];
    layout_padded
        .write_dense_to_surface(&dense_in, &mut surface)
        .expect("strided write");

    for c in 0..3 {
        for h in 0..2 {
            let surf_row = c * 128 + h * 64;
            let dense_row = (c * 2 + h) * 40;
            assert_eq!(&surface[surf_row..surf_row + 40], &dense_in[dense_row..dense_row + 40]);
            // Padding bytes [40..64] must still hold sentinel 0xA5.
            assert!(surface[surf_row + 40..surf_row + 64].iter().all(|&b| b == 0xA5));
        }
    }

    let mut dense_out = vec![0u8; layout_padded.dense_bytes()];
    layout_padded
        .read_surface_to_dense(&surface, &mut dense_out)
        .expect("strided read");
    assert_eq!(dense_out, dense_in);

    // Case B: Width=32 f16 (64-byte row) with RowStride=128 (larger than the 64-byte row),
    // and with RowStride=64 (exact s32 logits layout).
    let layout_w32_wide = SurfaceLayout::from_ane_fields(
        "w32_wide",
        DType::F16,
        1,
        4,
        1,
        32,
        1,
        1,
        4 * 128,
        128,
        128,
    )
    .expect("valid w32 wider-stride layout");
    assert!(!layout_w32_wide.is_dense());
    let src_w32: Vec<u8> = (0..layout_w32_wide.dense_bytes())
        .map(|i| (i % 256) as u8)
        .collect();
    let mut surf_w32 = vec![0xEEu8; layout_w32_wide.total_bytes];
    layout_w32_wide
        .write_dense_to_surface(&src_w32, &mut surf_w32)
        .unwrap();
    for c in 0..4 {
        assert_eq!(&surf_w32[c * 128..c * 128 + 64], &src_w32[c * 64..c * 64 + 64]);
        assert!(surf_w32[c * 128 + 64..c * 128 + 128].iter().all(|&b| b == 0xEE));
    }
    let mut dst_w32 = vec![0u8; layout_w32_wide.dense_bytes()];
    layout_w32_wide
        .read_surface_to_dense(&surf_w32, &mut dst_w32)
        .unwrap();
    assert_eq!(dst_w32, src_w32);
}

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
fn probe_fallback_order_first_fails_open_second_fails_reference_third_wins() {
    let ref_logits = TensorBuf::F16(vec![
        f16::from_f32(1.0),
        f16::from_f32(1.25),
        f16::from_f32(1.5),
        f16::from_f32(1.75),
    ]);
    let mut probes = BTreeMap::new();
    probes.insert(
        "s4".to_owned(),
        FunctionProbe {
            inputs: Some(vec![
                ("x".to_owned(), TensorBuf::F32(vec![0.1, 0.2, 0.3, 0.4])),
                ("attention_mask".to_owned(), TensorBuf::I32(vec![1, 1, 0, 0])),
            ]),
            reference: Some(ReferenceCheck {
                outputs: vec![("logits".to_owned(), ref_logits)],
                tolerance: Tolerance {
                    min_cosine: 0.999,
                    max_abs: 0.05,
                },
            }),
        },
    );

    let candidates = vec![
        BackendCandidate::new(BackendKind::AneDirect, || {
            Err(Error::new(
                ErrorCode::FrameworkUnavailable,
                "simulated missing framework",
            ))
        }),
        BackendCandidate::new(BackendKind::CoreMl, || {
            // Returns shifted/wrong values (10.0 vs expected 1.0) -> fails reference check.
            Ok(Box::new(FakeRuntime::single_fn(BackendKind::CoreMl, 10.0)))
        }),
        BackendCandidate::new(BackendKind::Native, || {
            Ok(Box::new(FakeRuntime::single_fn(BackendKind::Native, 1.0)))
        }),
    ];

    let probed = probe_candidates(candidates, &probes).expect("third backend should win");
    assert_eq!(probed.runtime.backend(), BackendKind::Native);
    assert_eq!(probed.report.attempts.len(), 3);

    assert_eq!(probed.report.attempts[0].backend, BackendKind::AneDirect);
    assert_eq!(
        probed.report.attempts[0].outcome,
        ProbeOutcome::Failed {
            error: ErrorCode::FrameworkUnavailable,
            detail: "simulated missing framework".to_owned(),
        }
    );
    assert!(probed.report.attempts[0].load_report.is_none());

    assert_eq!(probed.report.attempts[1].backend, BackendKind::CoreMl);
    match &probed.report.attempts[1].outcome {
        ProbeOutcome::Failed { error, detail } => {
            assert_eq!(*error, ErrorCode::ReferenceMismatch);
            assert!(detail.contains("logits"));
        }
        other => panic!("expected ReferenceMismatch, got {other:?}"),
    }
    assert!(probed.report.attempts[1].load_report.is_some());

    assert_eq!(probed.report.attempts[2].backend, BackendKind::Native);
    assert_eq!(probed.report.attempts[2].outcome, ProbeOutcome::Selected);
    assert!(probed.report.attempts[2].load_report.is_some());
}

#[test]
fn probe_rejects_non_finite_and_catches_panics_without_panicking() {
    let candidates = vec![
        BackendCandidate::new(BackendKind::AneDirect, || {
            Ok(Box::new(FakeRuntime::single_fn(
                BackendKind::AneDirect,
                f32::NAN,
            )))
        }),
        BackendCandidate::new(BackendKind::CoreMl, || {
            let mut rt = FakeRuntime::single_fn(BackendKind::CoreMl, 1.0);
            rt.panic_on_run = true;
            Ok(Box::new(rt))
        }),
        BackendCandidate::new(BackendKind::Native, || {
            Ok(Box::new(FakeRuntime::single_fn(BackendKind::Native, 0.5)))
        }),
    ];

    // No probes provided -> probe feeds zeros and checks outputs are finite.
    let probed = probe_candidates(candidates, &BTreeMap::new()).expect("native should win");
    assert_eq!(probed.runtime.backend(), BackendKind::Native);
    assert_eq!(probed.report.attempts.len(), 3);
    assert!(matches!(
        probed.report.attempts[0].outcome,
        ProbeOutcome::Failed {
            error: ErrorCode::NonFiniteOutput,
            ..
        }
    ));
    assert!(matches!(
        probed.report.attempts[1].outcome,
        ProbeOutcome::Failed {
            error: ErrorCode::Panic,
            ..
        }
    ));
    assert_eq!(probed.report.attempts[2].outcome, ProbeOutcome::Selected);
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
