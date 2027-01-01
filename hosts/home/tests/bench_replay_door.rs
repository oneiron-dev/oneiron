//! Run the BEAM smoke fixture at the real Owner door.

use host_node::door::DOOR_VAR;
use proofs_host::kit::list;
use proofs_host::output_of;
use proofs_host::program::{Home, said, text};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn files() -> [PathBuf; 2] {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    [
        ("BENCH_RUN_JSON", "beam_128k_smoke.run.json"),
        ("BENCH_FIXTURE_JSON", "beam_128k_smoke.fixture.json"),
    ]
    .map(|(var, copy)| std::env::var_os(var).map_or(root.join(copy), PathBuf::from))
}

fn replay(home: &Home, inputs: &[PathBuf; 2]) -> Command {
    let mut run = Command::new(env!("CARGO_BIN_EXE_bench_replay"));
    run.env(DOOR_VAR, &home.door)
        .args(inputs)
        .arg(home.file("packs.jsonl"));
    run
}

fn records(home: &Home) -> Vec<String> {
    let window = json!({"from_ms": null, "until_ms": null, "clock": "Learned"});
    let every = json!({"question": "", "kinds": ["memory.record"], "seeds": [], "window": window});
    let answer = home.owner("recall.ask", every);
    let mut words: Vec<_> = list(&answer["rows"])
        .iter()
        .map(|row| text(&row["text"]).to_owned())
        .collect();
    words.sort();
    words
}

#[test]
fn a_replay_writes_the_sessions_and_a_line_of_served_rows_for_each_query() {
    let home = Home::with(&["recall"]);
    said(output_of(&mut replay(&home, &files())));
    let [run, fixture] =
        files().map(|file| serde_json::from_slice::<Value>(&fs::read(file).unwrap()).unwrap());
    let mut written: Vec<_> = list(&fixture["records"])
        .iter()
        .map(|session| text(&session["fields"]["txt"]))
        .collect();
    let first = written[0];
    written.sort();
    assert_eq!(records(&home), written);

    let packs = fs::read_to_string(home.file("packs.jsonl")).unwrap();
    let lines: Vec<Value> = packs
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let asked: Vec<_> = lines.iter().map(|line| &line["query_id"]).collect();
    assert_eq!(json!(asked), run["caseIds"]);
    assert_eq!(lines[0]["served"][0]["text"], first);
    for line in lines {
        let case = list(&fixture["cases"])
            .iter()
            .find(|case| case["caseId"] == line["query_id"])
            .unwrap();
        let answer = home.owner(
            "recall.ask",
            json!({"question": case["query"], "kinds": [], "seeds": [], "rows": case["limit"],
                "reader_tokens": case["tokenBudget"]}),
        );
        let served: Vec<_> = list(&answer["rows"])
            .iter()
            .map(|row| json!({"key": row["key"], "version": row["version"], "text": row["text"]}))
            .collect();
        assert!(served.len() as u64 >= case["expectedMinResults"].as_u64().unwrap());
        assert_eq!(line["served"], json!(served));
        assert_eq!(line["mark"], answer["mark"]);
        assert_eq!(line["timing"], "measured");
        assert!(line["elapsed_ms"].as_f64().unwrap() > 0.0);
    }
}

#[test]
fn the_same_queries_after_a_stop_and_a_start_give_the_same_packs_byte_for_byte() {
    let mut home = Home::with(&["recall"]);
    let [mut run, mut fixture] =
        files().map(|file| serde_json::from_slice::<Value>(&fs::read(file).unwrap()).unwrap());
    let records = list(&fixture["records"]);
    let count = records.len();
    let session_vectors = records
        .iter()
        .filter(|row| !row["embedding"].is_null())
        .count();
    let ids = run["caseIds"].as_array_mut().unwrap();
    ids.push(ids[0].clone());
    let queries = ids.len();
    // Choosing the later duplicate would change the omitted-vector count.
    let cases = fixture["cases"].as_array_mut().unwrap();
    let first = |id: &Value| cases.iter().find(|case| case["caseId"] == *id).unwrap();
    let omitted = session_vectors
        + ids
            .iter()
            .filter(|id| !first(id)["queryEmbedding"].is_null())
            .count();
    let mut duplicate = first(&ids[0]).clone();
    duplicate["queryEmbedding"] = if duplicate["queryEmbedding"].is_null() {
        json!([42])
    } else {
        Value::Null
    };
    cases.push(duplicate);
    let inputs = ["run.json", "fixture.json"].map(|name| home.file(name));
    let write_run = |run: &Value| fs::write(&inputs[0], run.to_string()).unwrap();
    fs::write(&inputs[1], fixture.to_string()).unwrap();
    let expected =
        json!({"sessions":count,"queries":queries,"vectors_left_out":omitted,"run":run["runId"]});
    write_run(&run);
    let summary = said(output_of(replay(&home, &inputs).arg("--fixed-timing")));
    assert_eq!(serde_json::from_str::<Value>(&summary).unwrap(), expected);
    let packs = home.file("packs.jsonl");
    let first = fs::read_to_string(&packs).unwrap();
    let rows: Vec<_> = first.lines().collect();
    let line: Value = serde_json::from_str(rows[0]).unwrap();
    assert!(!line["served"].as_array().unwrap().is_empty());
    assert_eq!(line["timing"], "fixed");
    assert_eq!(rows.len(), queries);
    assert_eq!(rows[0], *rows.last().unwrap());
    home.restart();
    let repeat = || output_of(replay(&home, &inputs).args(["--queries-only", "--fixed-timing"]));
    fs::remove_file(&packs).unwrap();
    let mut expected = expected;
    expected["sessions"] = json!(0);
    assert_eq!(
        serde_json::from_str::<Value>(&said(repeat())).unwrap(),
        expected
    );
    assert_eq!(first, fs::read_to_string(&packs).unwrap());
    run["caseIds"] = json!(["missing"]);
    write_run(&run);
    let refused = repeat();
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(refused.stderr).unwrap().trim(),
        r#"bench_replay: the fixture has no case "missing""#
    );
    assert_eq!(first, fs::read_to_string(&packs).unwrap());
}

#[test]
fn a_vault_that_is_not_empty_is_refused_and_left_as_it_is() {
    let home = Home::with(&["recall"]);
    let own = "the Owner's own words";
    home.owner(
        "memory.put_record",
        json!({"kind": "memory.record", "text": own, "fields": {}, "source": "Imported",
            "level": 1, "written_from": [], "origin": []}),
    );
    let refused = output_of(&mut replay(&home, &files()));
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(records(&home), [own]);
    assert!(!home.file("packs.jsonl").exists());
}
