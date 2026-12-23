// SPDX-License-Identifier: Apache-2.0
#![recursion_limit = "512"]
#[path = "../tests/support/specimen.rs"]
mod specimen;
use std::{env, ffi::OsStr, fs, path::Path};

/// The report named by its file name only: its full path would name the folder it was written in.
fn file_name(path: &OsStr) -> String {
    Path::new(path).file_name().unwrap_or(path).to_string_lossy().into_owned()
}

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 2 && args[0] == "--dump-fixture" {
        specimen::dump_fixture(Path::new(&args[1]));
        return;
    }
    if args.len() == 4 && args[0] == "--fence-client" {
        specimen::fence_client(Path::new(&args[1]), Path::new(&args[2]), Path::new(&args[3]));
        return;
    }
    if args.len() == 3 && args[0] == "--bench-30m" {
        let report = specimen::benchmark_30m(Path::new(&args[1]));
        fs::write(&args[2], serde_json::to_vec_pretty(&report).unwrap()).unwrap();
        println!(
            "bench-30m ({} params): {} tok/s; report {:?}",
            report["params"], report["tok_s"], file_name(&args[2])
        );
        return;
    }
    assert_eq!(args.len(), 3, "specimen MODEL|--fixture BINARY REPORT");
    let bin = Path::new(&args[1]);
    let source = (args[0] != "--fixture").then(|| Path::new(&args[0]));
    let mut report = specimen::run(bin, source, true);
    specimen::edge_cases(bin);
    #[cfg(target_os = "linux")]
    {
        report["linux_sealed_memfd_execveat"] = specimen::run_sealed_memfd_execveat(bin, source);
    }
    report["synthetic_extra_checks"] = serde_json::json!([
        "sha256",
        "eos_qualifies",
        "no_eos_text",
        "bad_pins",
        "fd_validation",
        "pages",
        "invalid_output_utf8"
    ]);
    fs::write(&args[2], serde_json::to_vec_pretty(&report).unwrap()).unwrap();
    println!(
        "{}: {} tok/s; report {:?}",
        report["kind"], report["speed"]["tok_s"], file_name(&args[2])
    );
}
