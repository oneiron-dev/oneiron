// SPDX-License-Identifier: Apache-2.0
//! S7 Recipe G smoke supervisor. Run via m4_stage2_g_smoke.sh, not in the worker.
use neon_decode::{client::Client, frame::split_chat_request, sha256};
use serde_json::{json, Value};
use std::{env, fs::{self, File}, io::{BufRead, BufReader, Write}, os::unix::fs::DirBuilderExt,
          path::{Path, PathBuf}, process::{Child, Command, Stdio}, time::Instant};

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;
const SUITE: &str = "6b5c835f3a0886821549f5d1d44a3c18838a3a96b25da0e7d747ca651e04d55c";
const BISECT_LEN: usize = 18; // zero-based position 17, inclusive; supervisor only
const STOCK_P50: f64 = 3103.06; // M4-20261222-0928-01 diagnostic S, not a valid twin control

struct Worker { dir: PathBuf, child: Option<Child> }
impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(c) = &mut self.child { let _ = c.kill(); let _ = c.wait(); }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn pass(client: &Client, manifest: &Value, floor: &Value, out: &Path,
        timed: bool, only: Option<&str>, bisect: bool) -> TestResult<Vec<f64>> {
    let name = if bisect { "prefix" } else if only.is_some() { "diag" } else if timed { "timed" } else { "s4" };
    let mut log = File::create(out.join(format!("{name}.jsonl")))?;
    let mut ms = Vec::new();
    let mut failures = 0;
    let stops = manifest["stop"]["stop_token_ids"].as_array().ok_or("stops")?;
    for (i, case) in manifest["cases"].as_array().ok_or("cases")?.iter().enumerate() {
        let wire = case["request_wire"].as_str().ok_or("wire")?;
        if case["index"] != i || case["request_wire_sha256"] != sha256(wire.as_bytes()) {
            return Err("case drift".into());
        }
        if let Some(target) = only {
            if case["id"].as_str() != Some(target) { continue; }
        }
        let request: Value = serde_json::from_str(wire)?;
        let (chat, mut params) = split_chat_request(&request);
        if bisect { params["max_tokens"] = json!(BISECT_LEN); }
        // No prompt IDs or outputs are accepted as inputs. Every generate
        // creates a fresh cache. Monotonic interval includes UDS + final.
        let start = Instant::now();
        let response = client.generate(&chat, params, None)?;
        let elapsed = start.elapsed().as_secs_f64() * 1000.;
        let got = response["token_ids"].as_array().ok_or("no token IDs")?;
        let want = case["cold_s"]["output_token_ids"].as_array().ok_or("no cold S")?;
        let want = if bisect { want.get(..BISECT_LEN).ok_or("short stock prefix")? } else { want.as_slice() };
        let stop = if got.last().is_some_and(|id| stops.contains(id)) { "eos" } else { "length" };
        let expected_reason = if stop == "eos" { "stop" } else { "length" };
        let prompt_ok = case["prompt_ids_sha256"] == response["prompt_ids_sha256"]
            && case["rendered_token_count"] == response["usage"]["prompt_tokens"];
        let mismatches: Vec<_> = (0..got.len().max(want.len()))
            .filter(|&j| got.get(j) != want.get(j)).collect();
        let first = mismatches.first().copied();
        // Only the first differing ID follows the same generated prefix.
        // Never impute missing width-one probabilities or infer a tie.
        let common = first.filter(|&j| prompt_ok && j < got.len().min(want.len()));
        let stock = &floor["gaps"][case["id"].as_str().ok_or("case id")?];
        let stop_ok = if bisect { stop == "length" } else { case["cold_s"]["stop"] == stop };
        let ok = prompt_ok && first.is_none() && stop_ok
            && response["finish_reason"] == expected_reason && response["usage"]["completion_tokens"] == got.len()
            && response["usage"]["inference_calls"][0]["worker"] == client.hello["worker"]
            && elapsed.is_finite() && elapsed > 0.;
        let mut row = json!({"case":case["id"],"pass":name,"ok":ok,"prompt_ok":prompt_ok,
            "prompt_ids_sha256":response["prompt_ids_sha256"],"stop":stop,"ids":got,
            "mismatch_positions":mismatches,"first_mismatch":first,
            "stock_gap":common.and_then(|j| stock.get(j)),
            "worker_gap":common.and_then(|j| response["top_two_gaps"].get(j)),
            "expected_id":first.and_then(|j| want.get(j)),
            "actual_id":first.and_then(|j| got.get(j)),"gaps":response["top_two_gaps"],
            "prompt_n":response["usage"]["prompt_tokens"],
            "ttft_us":response["usage"]["inference_calls"][0]["ttft_us"],
            "proposed":0,"accepted":0,"ms":elapsed});
        if bisect {
            // Only compare gaps after identical prefixes. This is a
            // diagnostic, never an S4 vote or an input to the sampler.
            let n = if prompt_ok { first.map_or(got.len(), |j| j + 1).min(got.len()).min(want.len()) } else { 0 };
            let prefix: Vec<_> = (0..n).map(|j| json!({
                "pos": j, "expected": want[j], "actual": got[j],
                "stock_gap": stock.get(j), "worker_gap": response["top_two_gaps"].get(j)
            })).collect();
            println!("prefix only: {}", json!(prefix.last()));
            row["common_prefix_comparisons"] = json!(prefix);
        }
        writeln!(log, "{row}")?;
        log.flush()?;
        println!("{name} {} prompt={prompt_ok} n={} stop={stop} exact={ok} first={first:?} sgap={} wgap={} ms={elapsed:.1}",
            case["id"], got.len(), row["stock_gap"], row["worker_gap"]);
        if !ok { failures += 1; }
        ms.push(elapsed);
    }
    let expected_n = if only.is_some() { 1 } else { 20 };
    if failures != 0 || ms.len() != expected_n {
        return Err(format!("{name}: {failures} failures in {} calls; no eligible timing", ms.len()).into());
    }
    Ok(ms)
}

fn main() -> TestResult<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let bisect = match args.as_slice() {
        [] => false,
        [arg] if arg == "--bisect-builtin01" => true,
        _ => return Err("usage: s7_g [--bisect-builtin01]".into()),
    };
    // NEON_S7_WORKER names the metal-tuning-env probe build of m4_stage2_g_diag.sh. Only the
    // bisect diagnostic may use it; every strict, timed or qualifying pass runs the default build.
    let bin = match env::var_os("NEON_S7_WORKER") {
        Some(_) if !bisect => return Err("NEON_S7_WORKER is for --bisect-builtin01 diagnostics only".into()),
        Some(worker) => PathBuf::from(worker),
        None => PathBuf::from("target/release/neon-decode"),
    };
    let out = Path::new(if bisect { "target/evidence/bisect" } else { "target/evidence" });
    fs::create_dir_all(out)?;
    let model = PathBuf::from(env::var_os("NEON_QWEN35_GGUF").ok_or("missing model")?);
    let seal: Value = serde_json::from_slice(&fs::read("s7/v1/G/MODEL.json")?)?;
    if seal["bytes"] != model.metadata()?.len() { return Err("model size".into()); }
    let raw = fs::read("s7/v1/G/manifest.json")?;
    if sha256(&raw) != SUITE { return Err("suite hash".into()); }
    let manifest: Value = serde_json::from_slice(&raw)?;
    let floor: Value = serde_json::from_slice(&fs::read("s7/v1/G/width1_gaps.json")?)?;
    if floor["suite_sha256"] != SUITE { return Err("different stock gap suite".into()); }
    let dir = env::temp_dir().join(format!("qg{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let config = dir.join("g");
    let socket = dir.join("s");
    let mut worker = Worker { dir, child: None };
    let mut cfg = json!({"pages":32,"input_encoding":"chat_json","model_fd":0,
                         "renderer":"mini","tokenizer":"lean"});
    fs::write(&config, cfg.to_string())?;
    let observation = Command::new(&bin).arg("observe").arg(&config)
        .stdin(File::open(&model)?).stderr(Stdio::inherit()).output()?;
    if !observation.status.success() { return Err("observe failed".into()); }
    let pins: Value = serde_json::from_slice(&observation.stdout)?;
    if pins["backend"] != "metal" || pins["library_version"] != "qwen35-gguf/1"
        || pins["model"] != format!("sha256:{}", seal["sha256"].as_str().ok_or("hash")?)
        || pins["tokenizer"] != format!("lean:{}", manifest["runtime"]["tokenizer_sha256"].as_str().ok_or("tokenizer")?)
        || pins["template"] != format!("mini:{}:{}", manifest["runtime"]["template_sha256"].as_str().ok_or("template")?, sha256(b"")) {
        return Err("not the pinned Recipe G Metal worker".into());
    }
    let tuning = pins["features"].as_str().ok_or("features")?.split(',').any(|f| f == "metal-tuning-env");
    if tuning && !bisect {
        return Err("a metal-tuning-env worker serves diagnostics only, never a strict or timed pass".into());
    }
    cfg["pins"] = pins;
    fs::write(&config, cfg.to_string())?;
    fs::write(out.join("pins.json"), cfg.to_string())?;
    let child = worker.child.insert(Command::new(&bin).arg("serve").arg(&config).arg(&socket)
        .stdin(File::open(&model)?).stdout(Stdio::piped()).spawn()?);
    let mut line = String::new();
    BufReader::new(child.stdout.take().ok_or("worker stdout")?).read_line(&mut line)?;
    if line.trim() != "ready" { return Err("serve failed".into()); }
    let client = Client::connect(&socket)?;
    let s3 = client.qualify(&cfg["pins"])?;
    fs::write(out.join("s3.json"), s3.to_string())?;
    let only = if bisect { Some(String::from("builtin-01")) }
               else { env::var("NEON_S7_ONLY_CASE").ok().filter(|s| !s.is_empty()) };
    if let Some(ref target) = only {
        let res = pass(&client, &manifest, &floor, out, false, Some(target.as_str()), bisect);
        let _ = client.ask("shutdown", json!({}), None);
        if !worker.child.take().unwrap().wait()?.success() { return Err("worker exit".into()); }
        res?;
        return Ok(());
    }
    pass(&client, &manifest, &floor, out, false, None, false)?; // strict S4; also the discarded warm pass
    let mut ms = pass(&client, &manifest, &floor, out, true, None, false)?;
    client.ask("shutdown", json!({}), None)?;
    if !worker.child.take().unwrap().wait()?.success() { return Err("worker exit".into()); }
    ms.sort_by(f64::total_cmp);
    let report = json!({"suite":SUITE,"recipe":"G","arm":"P","backend":"metal","s4":"exact",
        "draft":null,"cohort":{"cases":20,"max_window_tokens":8192},"mean_ms":ms.iter().sum::<f64>()/20.,
        "p50_ms":ms[9],"p95_ms":ms[18],"diagnostic_stock_p50_ms":STOCK_P50,
        "p50_ratio_diagnostic":ms[9]/STOCK_P50,"preference":"not evaluated: single pass"});
    fs::write(out.join("smoke.json"), report.to_string())?;
    println!("{report}");
    Ok(())
}
