//! `bench_replay` at the Owner's door of the program itself: the smoke run of BEAM written into a
//! new vault, its queries asked, and the packs file they leave.

use host_node::door::DOOR_VAR;
use proofs_host::output_of;
use proofs_host::program::{Home, said, text};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A file of the run: the one `var` names, else the copy beside this test.
fn given(var: &str, copy: &str) -> PathBuf {
    let copies = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::env::var_os(var).map_or(copies.join(copy), PathBuf::from)
}

/// The run file and its fixture file.
fn run_and_fixture() -> [PathBuf; 2] {
    [
        given("BENCH_RUN_JSON", "beam_128k_smoke.run.json"),
        given("BENCH_FIXTURE_JSON", "beam_128k_smoke.fixture.json"),
    ]
}

/// The run replayed at the home's door, its packs file of this name in the home's folder.
fn replay(home: &Home, packs: &str, flags: &[&str]) -> Output {
    output_of(
        Command::new(env!("CARGO_BIN_EXE_bench_replay"))
            .env(DOOR_VAR, &home.door)
            .args(run_and_fixture())
            .arg(home.file(packs))
            .args(flags),
    )
}

fn packs_file(home: &Home, packs: &str) -> String {
    std::fs::read_to_string(home.file(packs)).expect("the packs file")
}

fn list(value: &Value) -> &Vec<Value> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list: {value}"))
}

/// The words of every record in the vault, whatever world it is in, as its Owner is served them.
fn records(home: &Home) -> Vec<String> {
    let window = json!({"from_ms": null, "until_ms": null, "clock": "Learned"});
    let every = json!({"question": "", "kinds": ["memory.record"], "seeds": [], "window": window});
    let answer = home.owner("recall.ask", every);
    let mut words: Vec<String> = list(&answer["rows"])
        .iter()
        .map(|row| text(&row["text"]).to_owned())
        .collect();
    words.sort();
    words
}

/// The sessions stand in the vault, and the packs file holds for each query of the run, in its
/// order, the rows and the mark the door itself answers that query with, and a measured time.
#[test]
fn a_replay_writes_the_sessions_and_a_line_of_served_rows_for_each_query() {
    let home = Home::with(&["recall"]);
    said(replay(&home, "packs.jsonl", &[]));

    let [run, fixture] = run_and_fixture().map(|file| {
        let bytes = std::fs::read(file).expect("the run's file");
        serde_json::from_slice::<Value>(&bytes).expect("JSON")
    });
    let sessions: Vec<&str> = list(&fixture["records"])
        .iter()
        .map(|session| text(&session["fields"]["txt"]))
        .collect();
    let mut written = sessions.clone();
    written.sort();
    assert_eq!(records(&home), written);

    let packs = packs_file(&home, "packs.jsonl");
    let lines: Vec<Value> = packs
        .lines()
        .map(|line| serde_json::from_str(line).expect("a line of JSON"))
        .collect();
    let asked: Vec<&Value> = lines.iter().map(|line| &line["query_id"]).collect();
    assert_eq!(asked, list(&run["caseIds"]).iter().collect::<Vec<_>>());
    assert_eq!(lines[0]["served"][0]["text"], sessions[0]);
    for line in &lines {
        let case = list(&fixture["cases"])
            .iter()
            .find(|case| case["caseId"] == line["query_id"])
            .expect("the query's case");
        let answer = home.owner(
            "recall.ask",
            json!({"question": case["query"], "kinds": [], "seeds": [], "rows": case["limit"],
                "reader_tokens": case["tokenBudget"]}),
        );
        let served: Vec<Value> = list(&answer["rows"])
            .iter()
            .map(|row| json!({"key": row["key"], "version": row["version"], "text": row["text"]}))
            .collect();
        assert_eq!(list(&line["served"]), &served);
        assert_eq!(line["mark"], answer["mark"]);
        assert!(served.len() as u64 >= case["expectedMinResults"].as_u64().expect("a number"));
        assert_eq!(line["timing"], "measured");
        assert!(line["elapsed_ms"].as_f64().is_some_and(|ms| ms > 0.0));
    }
}

/// The vault is stopped, started again on the same folder, and asked the same queries.
#[test]
fn the_same_queries_after_a_stop_and_a_start_give_the_same_packs_byte_for_byte() {
    let mut home = Home::with(&["recall"]);
    said(replay(&home, "packs_1.jsonl", &["--fixed-timing"]));
    home.restart();
    said(replay(
        &home,
        "packs_2.jsonl",
        &["--queries-only", "--fixed-timing"],
    ));

    let packs_run_1 = packs_file(&home, "packs_1.jsonl");
    let first: Value =
        serde_json::from_str(packs_run_1.lines().next().expect("a line")).expect("a line of JSON");
    assert!(!list(&first["served"]).is_empty() && first["timing"] == "fixed");
    assert_eq!(packs_run_1, packs_file(&home, "packs_2.jsonl"));
}

/// A vault with a row of its Owner's own gets no session beside it and gives no packs file.
#[test]
fn a_vault_that_is_not_empty_is_refused_and_left_as_it_is() {
    let home = Home::with(&["recall"]);
    let own = "the Owner's own words";
    home.owner(
        "memory.put_record",
        json!({"kind": "memory.record", "text": own, "fields": {}, "source": "Imported",
            "level": 1, "written_from": [], "origin": []}),
    );
    let refused = replay(&home, "packs.jsonl", &[]);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(records(&home), [own]);
    assert!(!home.file("packs.jsonl").exists());
}
