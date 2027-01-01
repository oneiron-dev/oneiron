//! Compare direct ANE execution against Core ML on a compiled `.mlmodelc` model.
//!
//! Run on macOS aarch64 with `--features ane-direct`
//!     cargo run --release --features ane-direct --example compare -- <mlmodelc> [--iters N] [--warm N] [--qos N] [--thread-qos 0x21]
//!
//! Prints one JSON object per function to stdout so outputs and timings can be diffed
//! against a reference file of the same cases.

#[cfg(all(feature = "ane-direct", target_os = "macos", target_arch = "aarch64"))]
fn main() {
    if let Err(msg) = macos::run() {
        eprintln!("compare: {msg}");
        std::process::exit(1);
    }
}

#[cfg(not(all(feature = "ane-direct", target_os = "macos", target_arch = "aarch64")))]
fn main() {
    eprintln!("compare requires macOS aarch64 with `--features ane-direct` enabled");
    std::process::exit(2);
}

#[cfg(all(feature = "ane-direct", target_os = "macos", target_arch = "aarch64"))]
mod support;

#[cfg(all(feature = "ane-direct", target_os = "macos", target_arch = "aarch64"))]
mod macos {
    use super::support::{alloc_outputs, run_once, run_owned, seeded_inputs};
    use std::path::PathBuf;
    use std::time::Instant;

    use fixed_shape_runtime::{
        AneDirectConfig, AneDirectRuntime, CoreMlConfig, CoreMlRuntime, DEFAULT_ANE_QOS,
        FixedShapeRuntime, FunctionSpec, TensorBuf, channel_argmax_agreement, compare_tensors,
    };

    struct Args {
        model_dir: PathBuf,
        iters: usize,
        warm: usize,
        qos: u32,
        thread_qos: u32,
    }

    const USAGE: &str =
        "usage: compare <mlmodelc> [--iters N] [--warm N] [--qos N] [--thread-qos 0x21]";

    fn number<T: std::str::FromStr>(flag: &str, raw: Option<String>) -> Result<T, String> {
        let value = raw.ok_or_else(|| format!("{flag} requires a value"))?;
        value
            .parse()
            .map_err(|_| format!("invalid {flag} value: {value}"))
    }

    fn parse_args() -> Result<Args, String> {
        let mut raw = std::env::args().skip(1);
        let mut model_dir: Option<PathBuf> = None;
        let mut iters: usize = 300;
        let mut warm: usize = 30;
        let mut qos: u32 = DEFAULT_ANE_QOS;
        // Match the original benchmark’s QOS_CLASS_USER_INTERACTIVE. Set 0 to inherit QoS.
        let mut thread_qos: u32 = 0x21;

        while let Some(arg) = raw.next() {
            match arg.as_str() {
                "--iters" => iters = number(&arg, raw.next())?,
                "--warm" => warm = number(&arg, raw.next())?,
                "--qos" => qos = number(&arg, raw.next())?,
                "--thread-qos" => {
                    let v = raw.next().ok_or("--thread-qos requires a value")?;
                    thread_qos = parse_u32_auto(&v)
                        .ok_or_else(|| format!("invalid --thread-qos value: {v}"))?;
                }
                "-h" | "--help" => return Err(USAGE.into()),
                other if other.starts_with('-') => {
                    return Err(format!("unknown flag: {other}"));
                }
                path_str => {
                    if model_dir.is_some() {
                        return Err(format!("unexpected positional argument: {path_str}"));
                    }
                    model_dir = Some(PathBuf::from(path_str));
                }
            }
        }

        let model_dir = model_dir.ok_or(USAGE)?;
        if iters == 0 {
            return Err("--iters must be >= 1".to_owned());
        }
        Ok(Args {
            model_dir,
            iters,
            warm,
            qos,
            thread_qos,
        })
    }

    fn parse_u32_auto(v: &str) -> Option<u32> {
        match v.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => v.parse().ok(),
        }
    }

    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }

    fn seed_for_function(name: &str) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in name.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    struct TimingStats {
        p50: f64,
        p95: f64,
        p99: f64,
        mean: f64,
        min: f64,
        n: usize,
    }

    impl TimingStats {
        fn json(&self) -> String {
            format!(
                "{{\"p50\": {:.4}, \"p95\": {:.4}, \"p99\": {:.4}, \"mean\": {:.4}, \"min\": {:.4}, \"n\": {}}}",
                self.p50, self.p95, self.p99, self.mean, self.min, self.n
            )
        }
    }

    fn bench(
        rt: &mut dyn FixedShapeRuntime,
        func: &FunctionSpec,
        inputs: &[(String, TensorBuf)],
        warm: usize,
        iters: usize,
    ) -> Result<TimingStats, String> {
        let mut outputs = alloc_outputs(func)?;
        for _ in 0..warm {
            run_once(rt, &func.name, inputs, &mut outputs)?;
        }
        let mut samples = Vec::with_capacity(iters);
        for _ in 0..iters {
            let t0 = Instant::now();
            run_once(rt, &func.name, inputs, &mut outputs)?;
            samples.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        samples.sort_by(f64::total_cmp);
        let sum: f64 = samples.iter().sum();
        Ok(TimingStats {
            p50: percentile(&samples, 50.0),
            p95: percentile(&samples, 95.0),
            p99: percentile(&samples, 99.0),
            mean: sum / (samples.len() as f64),
            min: samples[0],
            n: samples.len(),
        })
    }

    fn percentile(sorted: &[f64], p: f64) -> f64 {
        let rank = (p / 100.0) * ((sorted.len() - 1) as f64);
        let lo = rank.floor() as usize;
        let hi = rank.ceil() as usize;
        let frac = rank - (lo as f64);
        sorted[lo] * (1.0 - frac) + sorted[hi] * frac
    }

    fn json_escape(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for ch in s.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    pub fn run() -> Result<(), String> {
        let args = parse_args()?;
        if args.thread_qos != 0 {
            // SAFETY: libSystem sets QoS on this thread and rejects an invalid class with EINVAL.
            let rc = unsafe { pthread_set_qos_class_self_np(args.thread_qos, 0) };
            if rc != 0 {
                return Err(format!(
                    "pthread_set_qos_class_self_np({:#x}) failed: {rc}",
                    args.thread_qos
                ));
            }
        }
        let ane_cfg = AneDirectConfig {
            qos: args.qos,
            ..AneDirectConfig::default()
        };

        let mut ane = AneDirectRuntime::open(&args.model_dir, &ane_cfg)
            .map_err(|e| format!("AneDirect open failed: {e}"))?;
        let ane_load = ane.load_report();
        eprintln!(
            "ane-direct opened: compile_ms={:.1} load_ms={:.1} cached={:?} functions={}",
            ane_load.compile_ms,
            ane_load.load_ms,
            ane_load.cached,
            ane.functions().len()
        );

        let mut coreml = CoreMlRuntime::open(&args.model_dir, &CoreMlConfig::default())
            .map_err(|e| format!("CoreMl open failed: {e}"))?;
        let cml_load = coreml.load_report();
        eprintln!(
            "coreml opened: load_ms={:.1} functions={}",
            cml_load.load_ms,
            coreml.functions().len()
        );

        let functions = ane.functions().to_vec();
        for func in &functions {
            let inputs = seeded_inputs(func, seed_for_function(&func.name))?;
            let ane_out = run_owned(&mut ane, func, &inputs)?;
            let cml_out = run_owned(&mut coreml, func, &inputs)?;

            let mut outputs_json = Vec::with_capacity(func.outputs.len());
            for (spec, ((_, buf_a), (_, buf_c))) in
                func.outputs.iter().zip(ane_out.iter().zip(cml_out.iter()))
            {
                let diff = compare_tensors(buf_a, buf_c).map_err(|e| e.to_string())?;
                let (same, total) = channel_argmax_agreement(buf_a, buf_c, &spec.shape)
                    .map_err(|e| e.to_string())?;
                let agree = same as f64 / total as f64;
                outputs_json.push(format!(
                    "{}: {{\"max_abs\": {:.6}, \"cosine\": {:.8}, \"argmax_same\": {}, \"argmax_total\": {}, \"argmax_agreement\": {:.6}}}",
                    json_escape(&spec.name),
                    diff.max_abs,
                    diff.cosine,
                    same,
                    total,
                    agree
                ));
            }

            let sa = bench(&mut ane, func, &inputs, args.warm, args.iters)?;
            let sc = bench(&mut coreml, func, &inputs, args.warm, args.iters)?;
            let speedup = |coreml, ane| if ane > 0.0 { coreml / ane } else { 0.0 };
            println!(
                "{{\"function\": {}, \"qos\": {}, \"ane_compile_ms\": {:.2}, \
                   \"ane_load_ms\": {:.2}, \"ane_cached\": {}, \"coreml_load_ms\": {:.2}, \
                   \"outputs\": {{{}}}, \"ane\": {}, \"coreml\": {}, \"speedup_p50\": {:.4}, \
                   \"speedup_p95\": {:.4}, \"speedup_mean\": {:.4}}}",
                json_escape(&func.name),
                args.qos,
                ane_load.compile_ms,
                ane_load.load_ms,
                ane_load.cached.unwrap_or(false),
                cml_load.load_ms,
                outputs_json.join(", "),
                sa.json(),
                sc.json(),
                speedup(sc.p50, sa.p50),
                speedup(sc.p95, sa.p95),
                speedup(sc.mean, sa.mean)
            );
        }

        Ok(())
    }
}
