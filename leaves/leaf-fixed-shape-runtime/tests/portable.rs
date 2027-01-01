use std::{io::Cursor, path::Path};

use fixed_shape_runtime::{
    BackendCandidate,
    BackendKind::{self, AneDirect, CoreMl, Native},
    CompileBudget,
    DType::*,
    Error,
    ErrorCode::*,
    FixedShapeRuntime, FunctionSpec, LoadReport, ProbeOptions,
    ProbeOutcome::{Failed, Selected},
    SurfaceLayout, TensorBuf, TensorMut, TensorSpec, TensorView, channel_argmax_agreement,
    compare_tensors, parse_ane_attributes, parse_mil_function_names, probe_candidates, probe_model,
    rewrite_mil_for_ane, validate_inputs, validate_outputs,
};
use half::f16;
use plist::Value;

const ATTRS: &[u8] = include_bytes!("fixtures/ane_attributes.plist");

#[test]
fn only_cast_inputs_change_in_mil() {
    let mil = r#"program(1.3)
{
    func main<ios18>(tensor<int32, [1, 8]> x, tensor<fp16, [1, 8]> y) {
        string dt = const()[name = string("a\"//{x,]"), val = string("fp16")];
        tensor<fp16, [1, 8]> x_h = cast(dtype = dt, x = x)[name = string("c0")];
        tensor<fp16, [1, 8]> out = add(x = x_h, y = y)[name = string("a0")]; // x
    } -> (out);
}
"#
    .replace('\n', "\r\n");
    let fp32 = mil.replacen("int32", "fp32", 1);
    let result = rewrite_mil_for_ane(&mil).unwrap();
    assert_eq!(result.text, fp32);
    assert_eq!(result.functions[0].promoted_int32_inputs, ["x"]);
    assert_eq!(result.functions[0].inputs[0].dtype, I32);

    let plain = "func main<ios18>(tensor<fp32, [1, 64]> x) {\r\n\
                 tensor<fp32, [1, 64]> y = relu(x = x)[name = string(\"r0\")];\r\n\
                 } -> (y);\r\n";
    let unchanged = rewrite_mil_for_ane(plain).unwrap();
    assert_eq!(unchanged.text, plain);
    assert!(unchanged.functions[0].promoted_int32_inputs.is_empty());
    assert_eq!(parse_mil_function_names(plain).unwrap(), ["main"]);

    for bad in [
        mil.replace("x = x_h", "x = x"),
        mil.replace("\"fp16\"", "\"fp32\""),
        mil.replace("-> (out)", "-> (x)"),
    ] {
        let error = rewrite_mil_for_ane(&bad).unwrap_err();
        assert_eq!(error.code(), UnsupportedInt32Input, "{error}");
    }
}

#[test]
fn repeated_ane_symbols_use_procedure_local_indices() {
    let attrs = parse_ane_attributes(ATTRS).unwrap();
    let names = ["s128", "s160", "s256", "s32", "s384", "s512", "s64", "s96"];
    assert_eq!(attrs.procedures.len(), names.len());
    for (id, proc) in attrs.procedures.iter().enumerate() {
        assert_eq!(proc.name, names[id]);
        assert_eq!(proc.procedure_id as usize, id);
        for (ports, names) in [
            (&proc.inputs, &["attention_mask", "x"][..]),
            (&proc.outputs, &["logits", "pooled", "proj"][..]),
        ] {
            assert_eq!(ports.len(), names.len());
            for (index, port) in ports.iter().enumerate() {
                assert_eq!(port.logical_name, names[index]);
                assert_eq!(port.symbol_index as usize, id * names.len() + index);
            }
        }
    }
    let logits = &attrs.procedure("s32").unwrap().outputs[0];
    let pooled = &attrs.procedure("s128").unwrap().outputs[1];
    assert_eq!(logits.symbol, "logits@output");
    assert_eq!(pooled.symbol, "pooled@output");
    for (layout, dimensions, strides) in [
        (&logits.layout, [53, 1, 32], [64, 64, 3392]),
        (&pooled.layout, [1, 13, 768], [1536, 19968, 19968]),
    ] {
        assert_eq!(layout.dtype, F16);
        assert_eq!([layout.channels, layout.height, layout.width], dimensions);
        assert_eq!(
            [layout.row_stride, layout.plane_stride, layout.total_bytes],
            strides
        );
    }
    assert!(logits.layout.matches_logical_shape(&[1, 53, 1, 32]));
    assert!(pooled.layout.matches_logical_shape(&[1, 13, 768]));
    assert!(!pooled.layout.matches_logical_shape(&[1, 768, 13]));
}

#[test]
fn unsupported_ane_layouts_are_refused() {
    for (key, value) in [
        ("Depth", Value::from(2u64)),
        ("Interleave", Value::from(4u64)),
        ("Type", Value::from("BFloat16")),
    ] {
        let mut root = Value::from_reader(Cursor::new(ATTRS)).unwrap();
        let nets = &mut root.as_dictionary_mut().unwrap()["NetworkStatusList"];
        let network = nets.as_array_mut().unwrap()[0].as_dictionary_mut().unwrap();
        let inputs = network["LiveInputList"].as_array_mut().unwrap();
        inputs[0].as_dictionary_mut().unwrap()[key] = value;
        let mut data = Vec::new();
        root.to_writer_binary(&mut data).unwrap();
        assert_eq!(
            parse_ane_attributes(&data).unwrap_err().code(),
            UnsupportedLayout,
            "{key}"
        );
    }
}

#[test]
fn pooled_half_rows_and_promoted_masks_leave_padding_untouched() {
    let pooled =
        SurfaceLayout::from_ane_fields("pooled", F16, 1, 1, 13, 768, 1, 1, 20800, 20800, 1600)
            .unwrap();
    assert!(!pooled.is_dense());
    assert!(pooled.matches_logical_shape(&[1, 13, 768]));
    let values = TensorBuf::F16((0..13 * 768).map(f16::from_bits).collect());
    let mut surface = vec![0x5a; pooled.total_bytes];
    let bytes = values.as_view().as_bytes();
    pooled.write_dense_to_surface(bytes, &mut surface).unwrap();
    for (row, stored) in bytes.chunks_exact(1536).zip(surface.chunks_exact(1600)) {
        assert_eq!(&stored[..1536], row);
        assert_eq!(&stored[1536..], &[0x5a; 64]);
    }
    let mut output = TensorBuf::zeros_with_dtype(F16, 13 * 768);
    pooled
        .read_surface_to_dense(&surface, output.as_mut().as_bytes_mut())
        .unwrap();
    assert_eq!(output, values);

    let mask =
        SurfaceLayout::from_ane_fields("attention_mask", F32, 1, 2, 2, 3, 1, 1, 256, 128, 64)
            .unwrap();
    let input: Vec<i32> = (0..12).collect();
    let mut surface = [0x5a; 256];
    mask.write_i32_as_f32_to_surface(&input, &mut surface)
        .unwrap();
    for row in surface.chunks_exact(64) {
        assert_eq!(&row[12..], &[0x5a; 52]);
    }
    let mut output = TensorBuf::zeros_with_dtype(F32, 12);
    mask.read_surface_to_dense(&surface, output.as_mut().as_bytes_mut())
        .unwrap();
    assert_eq!(
        output.to_f64_vec(),
        input.into_iter().map(f64::from).collect::<Vec<_>>()
    );
}

#[test]
fn plane_and_batch_extents_exclude_final_padding_and_distinguish_overflows() {
    let port = |height, channels, row, plane, batch| {
        SurfaceLayout::from_ane_fields("x", U8, 1, channels, height, 3, 1, 1, batch, plane, row)
    };
    // Two rows of 3 bytes at stride 8 occupy 11 bytes. Two such planes at stride 16 occupy 27.
    assert_eq!(port(2, 2, 8, 16, 27).unwrap().total_bytes, 27);
    let max = usize::MAX;
    for (result, reason) in [
        (port(3, 1, max, max, max), "height * RowStride"),
        (port(2, 1, max, max, max), "plane span"),
        (port(1, 3, 3, max, max), "channels * PlaneStride"),
        (port(1, 2, 3, max, max), "batch span"),
    ] {
        let detail = format!("port \"x\" {reason} overflows");
        assert_eq!(result.unwrap_err(), Error::new(UnsupportedLayout, detail));
    }
}

#[test]
fn compile_budget_stops_at_the_cap() {
    for cap in 0..=4 {
        let budget = CompileBudget::new();
        assert_eq!(budget.count(), 0);
        for count in 1..=cap {
            assert_eq!(budget.try_acquire(cap), Ok(count));
        }
        assert_eq!(
            budget.try_acquire(cap).unwrap_err().code(),
            CompileLimitReached
        );
        assert_eq!(budget.count(), cap);
    }
}

#[test]
fn probe_metrics_include_zero_norms_and_per_position_argmax() {
    let scores = TensorBuf::F32(vec![0.1, 0.9, 0.8, 0.2]);
    let zeros = TensorBuf::F32(vec![0.0; 4]);
    for v in [&scores, &zeros] {
        let diff = compare_tensors(v, v).unwrap();
        assert_eq!(diff.max_abs, 0.0);
        assert!((diff.cosine - 1.0).abs() < 1e-12);
    }
    let argmax = |v| channel_argmax_agreement(&scores, v, &[1, 2, 1, 2]).unwrap();
    assert_eq!(argmax(&scores), (2, 2));
    assert_eq!(argmax(&zeros), (1, 2));
    assert_eq!(compare_tensors(&scores, &zeros).unwrap().cosine, 0.0);
    let classes = TensorBuf::I32(vec![1, 4, 3, 2]);
    assert_eq!(argmax(&classes), (2, 2));
    let invalid = TensorBuf::F16(vec![f16::NAN; 4]);
    let error = compare_tensors(&scores, &invalid).unwrap_err();
    assert_eq!(error.code(), NonFiniteOutput);
}

struct Model(FunctionSpec);

const LOAD: LoadReport = LoadReport {
    compile_ms: 1.5,
    load_ms: 2.5,
    cached: Some(true),
};

impl FixedShapeRuntime for Model {
    fn backend(&self) -> BackendKind {
        Native
    }
    fn load_report(&self) -> LoadReport {
        LOAD
    }
    fn functions(&self) -> &[FunctionSpec] {
        std::slice::from_ref(&self.0)
    }

    fn run(
        &mut self,
        name: &str,
        inputs: &[(&str, TensorView<'_>)],
        outputs: &mut [(&str, TensorMut<'_>)],
    ) -> Result<(), Error> {
        assert_eq!(name, self.0.name);
        validate_inputs(&self.0, inputs)?;
        validate_outputs(&self.0, outputs)?;
        let TensorMut::F16(scores) = &mut outputs[0].1 else {
            panic!()
        };
        scores.fill(f16::ONE);
        Ok(())
    }
}

#[test]
fn a_missing_model_uses_the_callers_native_fallback() {
    let spec = FunctionSpec {
        name: "s4".into(),
        inputs: vec![
            TensorSpec::new("x", F32, vec![1, 4]),
            TensorSpec::new("attention_mask", I32, vec![1, 4]),
        ],
        outputs: vec![TensorSpec::new("logits", F16, vec![1, 2, 1, 2])],
    };
    let x = ("x", TensorView::F32(&[0.0; 4]));
    let mask = ("attention_mask", TensorView::I32(&[1; 4]));
    assert_eq!(validate_inputs(&spec, &[mask, x]).unwrap(), [1, 0]);
    for bad in [&[x][..], &[x, x], &[x, ("attention_mask", x.1)]] {
        assert_eq!(
            validate_inputs(&spec, bad).unwrap_err().code(),
            InvalidInput
        );
    }
    assert!(validate_outputs(&spec, &[]).unwrap().is_empty());

    let opts = ProbeOptions::default().with_native(Box::new(Model(spec)));
    let missing = Path::new("/nonexistent/fixed-shape-model.mlmodelc");
    let probed = probe_model(missing, opts).unwrap();
    assert_eq!(probed.runtime.backend(), Native);
    let attempts = &probed.report.attempts;
    assert_eq!(attempts.len(), 3);
    for (attempt, kind) in attempts.iter().zip([AneDirect, CoreMl]) {
        assert_eq!(attempt.backend, kind);
        assert!(matches!(attempt.outcome, Failed { .. }));
    }
    assert_eq!(attempts[2].backend, Native);
    assert_eq!(attempts[2].outcome, Selected);
    assert_eq!(attempts[2].load_report, Some(LOAD));
}

#[test]
fn startup_panics_appear_as_failures_in_the_probe_report() {
    let fail = BackendCandidate::new(Native, || panic!("startup"));
    let err = probe_candidates(vec![fail], &Default::default())
        .err()
        .unwrap();
    let attempt = &err.report.attempts[0];
    assert_eq!(attempt.load_report, None);
    assert_eq!(
        attempt.outcome,
        Failed {
            error: Panic,
            detail: "startup".into()
        }
    );
}
