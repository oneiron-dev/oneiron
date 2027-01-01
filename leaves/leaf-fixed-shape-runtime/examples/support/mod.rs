//! The hardware integration tests and comparison example use the same tensor distribution.

use fixed_shape_runtime::{DType, FixedShapeRuntime, FunctionSpec, TensorBuf};
use half::f16;

type Buffers = Vec<(String, TensorBuf)>;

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

    fn next_normal(&mut self) -> f32 {
        let u1 = self.next_unit_f64().max(1e-12);
        let u2 = self.next_unit_f64();
        let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
        (z * 0.05) as f32
    }
}

pub(super) fn seeded_inputs(func: &FunctionSpec, seed: u64) -> Result<Buffers, String> {
    let mut rng = SplitMix64(seed);
    let mut inputs = Vec::with_capacity(func.inputs.len());
    for spec in &func.inputs {
        let count = spec
            .element_count()
            .ok_or_else(|| format!("invalid shape {:?}", spec.shape))?;
        let width = spec.shape[spec.shape.len() - 1];
        let mask = (0..count).map(|i| u8::from(i % width < width / 2));
        let buffer = match (spec.name.as_str(), spec.dtype) {
            ("attention_mask", DType::I32) => TensorBuf::I32(mask.map(i32::from).collect()),
            ("attention_mask", DType::F32) => TensorBuf::F32(mask.map(f32::from).collect()),
            ("attention_mask", DType::F16) => {
                TensorBuf::F16(mask.map(|bit| f16::from_f32(bit.into())).collect())
            }
            (_, DType::I32) => {
                TensorBuf::I32((0..count).map(|_| (rng.next_u64() % 16) as i32).collect())
            }
            (_, DType::F32) => TensorBuf::F32((0..count).map(|_| rng.next_normal()).collect()),
            (_, DType::F16) => TensorBuf::F16(
                (0..count)
                    .map(|_| f16::from_f32(rng.next_normal()))
                    .collect(),
            ),
            (_, dtype) => TensorBuf::zeros_with_dtype(dtype, count),
        };
        inputs.push((spec.name.clone(), buffer));
    }
    Ok(inputs)
}

pub(super) fn alloc_outputs(func: &FunctionSpec) -> Result<Buffers, String> {
    func.outputs
        .iter()
        .map(|spec| {
            TensorBuf::zeros(spec)
                .map(|b| (spec.name.clone(), b))
                .map_err(|e| e.to_string())
        })
        .collect()
}

pub(super) fn run_once(
    rt: &mut dyn FixedShapeRuntime,
    func_name: &str,
    inputs: &[(String, TensorBuf)],
    outputs: &mut [(String, TensorBuf)],
) -> Result<(), String> {
    let in_views: Vec<_> = inputs
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_view()))
        .collect();
    let mut out_muts: Vec<_> = outputs
        .iter_mut()
        .map(|(n, b)| (n.as_str(), b.as_mut()))
        .collect();
    rt.run(func_name, &in_views, &mut out_muts)
        .map_err(|e| e.to_string())
}

pub(super) fn run_owned(
    runtime: &mut dyn FixedShapeRuntime,
    func: &FunctionSpec,
    inputs: &[(String, TensorBuf)],
) -> Result<Buffers, String> {
    let mut outputs = alloc_outputs(func)?;
    run_once(runtime, &func.name, inputs, &mut outputs)?;
    Ok(outputs)
}
