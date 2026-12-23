// SPDX-License-Identifier: Apache-2.0
//! M4-only evidence producer. No CPU timings, projections or persisted model.
#![forbid(unsafe_code)]
use neon_metal_3abc::{
    metal_live,
    parity::{self, Board, Vectors},
    proof, startup_check, DecodeSdpaSession, Neon3abcContext,
};
use std::{env, fs, path::PathBuf, time::Instant};

const FULL: usize = 131072;
const WARMUPS: usize = 3;
// Four-round crossover. Every slot visits each position once, including
// each of the two independent A observations used for the A/A gate.
const ORDER: [[&str; 4]; 4] = [
    ["A0", "B0", "B1", "A1"],
    ["B1", "A1", "A0", "B0"],
    ["A1", "B1", "B0", "A0"],
    ["B0", "A0", "A1", "B1"],
];

type Result<T> = std::result::Result<T, String>;
fn setup<T>(r: Result<T>) -> T {
    r.unwrap_or_else(|e| {
        eprintln!("setup/runtime: {e}");
        std::process::exit(1)
    })
}
fn save(out: &std::path::Path, file: &str, text: &str) {
    let temp = out.join(format!("{file}.partial"));
    setup(
        fs::write(&temp, text)
            .and_then(|_| fs::rename(temp, out.join(file)))
            .map_err(|e| e.to_string()),
    );
}
struct Sample {
    gpu: f64,
    wall: f64,
    bits: Vec<u32>,
}
fn decode(d: &mut DecodeSdpaSession, v: &Vectors, w: u32, a: bool) -> Result<Sample> {
    let x = v.input(FULL as u32, w, true);
    let t = Instant::now();
    let y = d.dispatch(&x, a, 0, 6, false)?;
    let wall = t.elapsed().as_secs_f64() * 1000.;
    if y.values.iter().any(|x| !x.is_finite()) {
        return Err("nonfinite decode".into());
    }
    Ok(Sample {
        gpu: y.gpu_ms / 6.,
        wall: wall / 6.,
        bits: y.values.iter().map(|x| x.to_bits()).collect(),
    })
}
fn score(ctx: &mut Neon3abcContext, b: &Board, k: usize, a: bool) -> Result<Sample> {
    ctx.take_gpu_ms();
    let t = Instant::now();
    let result = b.run(ctx, k, a)?;
    let wall = t.elapsed().as_secs_f64() * 1000.;
    let gpu = ctx.take_gpu_ms();
    let bits = b.bits(&result, k, a)?;
    Ok(Sample { gpu, wall, bits })
}
fn valid(s: &Sample) {
    if !(s.gpu > 0. && s.wall > 0. && s.gpu.is_finite() && s.wall.is_finite()) {
        setup::<()>(Err("invalid timestamps".into()));
    }
}
fn prewarm(mut run: impl FnMut(bool) -> Result<Sample>) -> Result<f64> {
    let mut ms = 0.;
    while ms < 1500. {
        for a in [true, false] {
            let s = run(a)?;
            valid(&s);
            ms += s.gpu;
        }
    }
    Ok(ms)
}
fn series(
    suite: usize,
    depth: usize,
    width: usize,
    mut run: impl FnMut(bool) -> Result<Sample>,
) -> Result<(String, Vec<u32>)> {
    let (rounds, iters) = if suite == 1 { (24, 6) } else { (16, 1) };
    eprintln!("suite {suite} depth {depth} width {width} rounds {rounds}");
    let mut samples = Vec::new();
    let mut anchor = [Vec::new(), Vec::new()];
    for i in 0..WARMUPS + rounds {
        let r = if i < WARMUPS { i } else { i - WARMUPS };
        for slot in ORDER[r % 4] {
            let a = slot.starts_with('A');
            let s = run(a)?;
            valid(&s);
            let reference = &mut anchor[a as usize];
            if reference.is_empty() {
                *reference = s.bits;
            } else if *reference != s.bits {
                return Err(format!("unstable result suite={suite} depth={depth} width={width} slot={slot} round={r}"));
            }
            if i >= WARMUPS {
                samples.push(format!(r#"[{r},"{slot}",{},{}]"#, s.gpu, s.wall));
            }
        }
    }
    let tail = if suite == 2 {
        anchor[0][..3].to_vec()
    } else {
        vec![]
    };
    let data = samples.join(",\n");
    Ok((
        format!(
            r#"{{"suite":{suite},"depth":{depth},"width":{width},"iters":{iters},"rounds":{rounds},"tail0":{tail:?},"samples":[{data}]}}"#
        ),
        tail,
    ))
}
fn diagnostic(ctx: &mut Neon3abcContext, b: &Board) -> String {
    let unavailable = r#"{"diagnostic_only":true,"supported":false}"#;
    if !ctx.set_residency_hint(true) {
        return unavailable.into();
    }
    let mut samples = Vec::new();
    let pairs = [
        [false, true, true, false],
        [true, false, false, true],
        [false, true, true, false],
        [true, false, false, true],
    ];
    for seq in pairs {
        for enabled in seq {
            if !ctx.set_residency_hint(enabled) {
                ctx.set_residency_hint(false);
                return unavailable.into();
            }
            match score(ctx, b, 8, false) {
                Ok(s) if s.gpu > 0. && s.gpu.is_finite() && s.wall > 0. => {
                    samples.push(format!("[{enabled},{},{}]", s.gpu, s.wall))
                }
                _ => {
                    ctx.set_residency_hint(false);
                    return unavailable.into();
                }
            }
        }
    }
    ctx.set_residency_hint(false);
    format!(
        r#"{{"diagnostic_only":true,"supported":true,"depth":131072,"K":8,"samples":[{}]}}"#,
        samples.join(",")
    )
}
fn run(out: PathBuf) -> Result<()> {
    // The measured device, not an assumed one: any chip that passed the startup check.
    let device = startup_check()?.device;
    let (mut decode_err, edges) = parity::decode_edges()?;
    let mut tiny = setup(Neon3abcContext::small());
    let (matrix_err, matrix) = parity::matrix(&mut tiny)?;
    proof::answer4(&mut tiny)?;
    tiny.check_inputs()?;
    drop(tiny);
    let v = Vectors::fixture();
    let mut d = setup(DecodeSdpaSession::long());
    let mut spots = Vec::new();
    for w in [1, 8] {
        let y = d.dispatch(&v.input(FULL as u32, w, true), false, 0, 1, true)?;
        decode_err = decode_err.max(y.max_error);
        spots.push(w);
    }
    let mut ctx = setup(Neon3abcContext::full());
    setup(ctx.freeze_inputs());
    let b = setup(Board::new(FULL, 262144));
    let mut full = Vec::new();
    for k in [1, 8, 32] {
        let y = b.run(&mut ctx, k, false)?;
        let bits = b.bits(&y, k, false)?;
        full.push(bits[..3].to_vec());
        if full[0] != full.last().unwrap()[..] {
            return Err(format!("128K parity K={k}"));
        }
        ctx.check_inputs()?;
    }
    save(
        &out,
        "gpu_parity.json",
        &format!(
            r#"{{"device":{device:?},"metal_live":true,
        "layers":36,"decode_edges":{edges:?},"decode_spots":{spots:?},"decode_max_abs":{decode_err},
        "matrix":{matrix:?},"matrix_max_abs":{matrix_err},"inv_diffs":0,"oracle_diffs":0,
        "answer4":{{"no_trace":true,"nan":true,"inf":true,"cancel":true,"labels":true,"snapshot":true}},
        "full_k":[1,8,32],"full_tail0":{full:?},"readonly_diffs":0}}"#
        ),
    );
    eprintln!("parity passed, starting timings");
    let mut configs = Vec::new();
    let warm1 = prewarm(|a| decode(&mut d, &v, 8, a))?;
    for w in [1, 8] {
        configs.push(series(1, FULL, w, |a| decode(&mut d, &v, w as u32, a))?.0);
    }
    drop(d);
    let warm2 = prewarm(|a| score(&mut ctx, &b, 8, a))?;
    for depth in [8192, 32768, FULL] {
        let board = setup(Board::new(depth, 262144));
        let mut first = Vec::new();
        for k in [1, 8, 32] {
            let (data, bits) = series(2, depth, k, |a| score(&mut ctx, &board, k, a))?;
            if k == 1 {
                first = bits.clone();
            }
            if bits != first || (depth == FULL && bits != full[0]) {
                return Err(format!("tail 0 changed at depth={depth} K={k}"));
            }
            configs.push(data);
        }
    }
    ctx.check_inputs()?;
    let diag = diagnostic(&mut ctx, &b);
    save(
        &out,
        "bench.json",
        &format!(
            r#"{{"device":{device:?},"warmups":{WARMUPS},"prewarm_gpu_ms":[{warm1},{warm2}],
        "kv":"q8_0","heads":[32,8,128],"layers":36,"banks":2,"bytes_per_bank":285212672,
        "head":[262144,4096],"weight_bytes":1140850688,"labels":3,"score_arms":["legacy_serial","neon_3abc"],
        "decode_arms":["v21","v24_w1_regpage","v23_coop_bf_8k"],"readonly_diffs":0,
        "configs":[{}],"residency":{diag}}}"#,
            configs.join(",\n")
        ),
    );
    Ok(())
}
fn main() {
    let args: Vec<_> = env::args_os().collect();
    if !metal_live()
        || args.len() != 3
        || args[1] != "--out-dir"
        || !PathBuf::from(&args[2]).is_dir()
    {
        eprintln!("requires live Metal: neon-decode-3abc-bench --out-dir DIR");
        std::process::exit(1);
    }
    if let Err(e) = run(PathBuf::from(&args[2])) {
        eprintln!("parity/data failure: {e}");
        std::process::exit(2);
    }
}
