// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "keepsake")]
#![recursion_limit = "512"]
#[path = "support/specimen.rs"]
mod specimen;
use std::path::Path;
const BIN: &str = env!("CARGO_BIN_EXE_neon-decode");

#[test]
fn moon_wire_qualify_sampling_stream_refusals_and_pins() {
    let report = specimen::run(Path::new(BIN),None,false);
    println!("{report}");
}

#[test]
#[ignore = "requires the official moon GGUF in SPECIMEN_GGUF"]
fn official_moon_wire() {
    let file = std::env::var_os("SPECIMEN_GGUF").expect("SPECIMEN_GGUF");
    let report = specimen::run(Path::new(BIN),Some(Path::new(&file)),false);
    assert_eq!(report["official_sample"],true);
    println!("{report}");
}

#[test]
fn eos_only_sha256_output_utf8_budget_and_fd_checks() {
    specimen::edge_cases(Path::new(BIN));
}

#[test]
fn qualify_zero_tokens_or_changed_worker_fails_but_eos_passes() {
    specimen::qualification_contract();
}

#[test]
fn launch_rejects_unknown_encoding_and_sidecars() {
    use neon_decode::prompt::Config;
    use serde_json::json;
    for cfg in [json!({"pages":2,"input_encoding":"raw"}),
                json!({"pages":2,"input_encoding":null}),json!({"pages":2,"model_fd":0}),
                json!({"pages":2,"input_encoding":"text_json"}),
                json!({"pages":2,"input_encoding":"text_json","model_fd":4}),
                json!({"pages":2,"input_encoding":"text_json","model_fd":0,"renderer":"mini"}),
                json!({"pages":2,"input_encoding":"text_json","model_fd":0,"tokenizer_file":"other"})] {
        if let Ok(c) = serde_json::from_value::<Config>(cfg) { assert!(c.encoding().is_err()); }
    }
}

#[test]
fn refuse_text_on_chat() {
    specimen::chat_cross_encoding(Path::new(BIN));
}

#[cfg(target_os = "linux")]
#[test]
fn sealed_memfd_execveat_observe_and_serve() {
    let report = specimen::run_sealed_memfd_execveat(Path::new(BIN), None);
    assert_eq!(report["ok"], true);
    println!("{report}");
}
