//! What a run of a program takes the host that serves it, all of its call, by the host's own record of its steps. It is
//! written with what every build of the host has, so that two builds are measured by the same file.

use proofs_host::program::Home;
use serde_json::json;

/// The runs that count, and those before them: the first builds the guest.
const RUNS: usize = 100;
const WARM_UP: usize = 20;

#[test]
fn a_hundred_program_runs_p50() {
    let mut home = Home::with_env(&["codemode"], &[("ONEIRON_STEP_PROFILE", "1")]);
    home.never_ask();
    let program = json!({
        "code": "const day = new Date().toISOString().slice(0, 10); finish([day, Math.random()]);",
        "language": "javascript", "input": [], "imports": [], "source": "Vault", "framed": [],
    });
    for _ in 0..WARM_UP + RUNS {
        let run = home.owner("codemode.execute", program.clone());
        assert_eq!(run["state"], "Finished", "{run}");
    }
    home.stop();
    let log = std::fs::read_to_string(home.file("host.log")).expect("what the host said");
    let records = log
        .lines()
        .filter_map(|line| line.strip_prefix("host.steps: codemode.execute whole="));
    let whole = records.map(|record| {
        let us = record.split_whitespace().next().expect("a time");
        us.parse::<f64>().expect("microseconds") / 1_000.0
    });
    let mut took: Vec<f64> = whole.skip(WARM_UP).collect();
    assert_eq!(took.len(), RUNS, "one record of each run");
    took.sort_by(f64::total_cmp);
    println!("program run p50 {:.2} ms", took[RUNS / 2]);
}
