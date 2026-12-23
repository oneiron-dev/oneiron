// SPDX-License-Identifier: Apache-2.0
//! Optional *external* reference programs, never linked to the worker.
use super::{Model, TRAINING, SUFFIX, IDS};
use serde_json::{json,Value};
use std::{env,fs,path::{Path,PathBuf},process::Command};

fn tool(name: &str) -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(root) = env::var_os("LLAMA_CPP").map(PathBuf::from) {
        dirs.extend([root.join("build/bin"),root.join("bin"),root]);
    }
    if let Some(path) = env::var_os("PATH") { dirs.extend(env::split_paths(&path)); }
    dirs.iter().map(|p| p.join(name)).find(|p| p.is_file())
}

fn stdout(cmd: &mut Command) -> Vec<u8> {
    let o = cmd.output().unwrap();
    assert!(o.status.success(),"{cmd:?}: {}",String::from_utf8_lossy(&o.stderr));
    o.stdout
}

pub fn compare(dir: &Path, supplied: Option<&Path>, bytes: &[u8], model: &Model, samples: &[Value]) -> Value {
    let tokenize = tool("llama-tokenize");
    // The b6800 program is llama-cli. Newer releases split raw completion
    // out of the chat-only CLI; never send a keepsake through a template.
    let cli = tool("llama-completion").or_else(|| tool("llama-cli"));
    let logits = env::var_os("NEON_LLAMA_LOGITS");
    let mut report = json!({"tokenizer":"not installed","greedy":"not installed",
                            "logits":"no external libllama probe"});
    if tokenize.is_none() && cli.is_none() && logits.is_none() { return report; }
    // Only the public synthetic case goes on an oracle command line.
    let fixture = dir.join("synthetic.gguf");
    let path = supplied.unwrap_or_else(|| { fs::write(&fixture,bytes).unwrap(); &fixture });
    if let Some(exe) = tokenize {
        for prompt in [TRAINING," <s>  月\n","moon"] {
            let raw = stdout(Command::new(&exe).arg("-m").arg(path)
                .args(["--ids","--no-escape","--no-parse-special","--log-disable","-p",prompt]));
            let ids: Vec<u32> = serde_json::from_slice(&raw).unwrap();
            assert_eq!(ids,model.encode(prompt).unwrap());
        }
        report["tokenizer"] = json!("three exact id arrays");
    }
    if let Some(exe) = cli {
        let completion = |args: &[&str]| {
            let raw = stdout(Command::new(&exe).arg("-m").arg(path)
                .args(["--offline","-ngl","0","-t","1","--no-conversation","--no-escape",
                       "--no-display-prompt","--no-warmup","-c","512","-p","moon",
                       "--flash-attn","off","--cache-type-k","f32","--cache-type-v","f32"])
                .args(args));
            String::from_utf8(raw).unwrap()
        };
        let text = completion(&["-s","35","-n","32","--temp","0"]);
        // CLI versions add banners and different EOS markers.
        assert!(text.contains(SUFFIX),"llama.cpp greedy mismatch: {text:?}");
        report["greedy"] = json!({"program":exe.file_name().unwrap().to_string_lossy(),"suffix_match":true});
        // Record sampling drift separately: very small logit shifts can
        // reorder the four near-tied runners-up of the ridge-fit models.
        let mut checks = Vec::new();
        for sample in samples {
            let seed = sample["params"]["seed"].to_string();
            let text = completion(&["-s",&seed,"-n","12","--temp","2","--top-k","5","--top-p","1","--min-p","0"]);
            let expected = sample["answer"]["message"]["content"].as_str().unwrap();
            checks.push(json!({"seed":sample["params"]["seed"],"stdout":text,
                               "suffix_found":!expected.is_empty() && text.contains(expected)}));
        }
        report["seeded_f32"] = json!(checks);
    }
    if let Some(exe) = logits {
        let mut cmd = Command::new(exe);
        cmd.arg(path);
        for id in &IDS[..IDS.len()-1] { cmd.arg(id.to_string()); }
        let raw = stdout(&mut cmd);
        let mut decoder = model.decoder();
        let mut offset = 0;
        let mut max_diff = 0f32;
        for pair in IDS.windows(2) {
            let row = decoder.step(pair[0]).unwrap();
            let reference: Vec<_> = raw[offset..offset+4*row.len()].chunks_exact(4)
                .map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
            offset += 4*row.len();
            assert_eq!(neon_decode::backend::greedy(&reference).unwrap().id,pair[1]);
            assert_eq!(neon_decode::backend::greedy(row).unwrap().id,pair[1]);
            for (&a,&b) in row.iter().zip(&reference) {
                let diff = (a-b).abs();
                assert!(diff <= 0.0005 * (1.+b.abs()),"libllama logits: {a} != {b}");
                max_diff = max_diff.max(diff);
            }
        }
        assert_eq!(offset,raw.len());
        report["logits"] = json!({"rows":IDS.len()-1,"max_abs_diff":max_diff,"exact_argmax":true});
    }
    eprintln!("llama.cpp oracle: {report}");
    report
}
