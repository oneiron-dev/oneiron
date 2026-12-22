//! Text forms at the door (run 2, piece 2a): a verb's arguments typed as JSON reach the Gate as the Rust form its
//! declaration names, and the output comes back as that form's JSON. Each step is the real program, typed as a person
//! types it.

use super::{Folders, PROGRAM, json, stop, text};
use core_base::fingerprint::{Id, Purpose};
use core_rows::memory::EntityId;
use host_node::door::ask;
use serde_json::{Value, json as j};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// The commit number the door says.
fn commit(f: &Folders) -> u64 {
    ask(&f.door(), "status", &j!({})).expect("the door answers")["result"]["commit"].as_u64().expect("a commit number")
}

/// The commit number once the host is quiet: the door answers a line between two ticks of the background work (row
/// m3-write-cost-flat-in-a-big-store), so the work a write owes can commit after its answer, later on a loaded machine.
/// Read until the number holds still three times running, 200 ms apart (at most 30 s).
pub(super) fn quiet_commit(f: &Folders) -> u64 {
    let (mut last, mut still) = (commit(f), 0);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while still < 3 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let now = commit(f);
        (last, still) = if now == last { (last, still + 1) } else { (now, 0) };
    }
    last
}

/// A new world's place, drawn by `id` as a person draws it.
fn place() -> String {
    let id = Command::new(PROGRAM).arg("id").output().expect("id runs");
    text(&id.stdout).trim().to_string()
}

/// `call <verb> --place <place> <text>`: done, and its output as the form's JSON.
fn done(f: &Folders, verb: &str, place: &str, args: &str) -> Value {
    let out = f.client(&["call", verb, "--place", place, args]);
    assert!(out.status.success(), "{verb} {args}: {} {}", text(&out.stdout), text(&out.stderr));
    let answer = json(&out);
    assert_eq!(answer["answer"], "done", "{answer}");
    assert!(!answer["output"].is_null() || answer["output_raw"] == "00", "the output is given as the form's JSON: {answer}");
    answer["output"].clone()
}

/// The claim of step 3 of the milestone's test, as a person types it, about `subject`.
fn claim_text(subject: &str) -> String {
    format!(r#"{{"kind":"memory.claim","subject":"{subject}","predicate":"garden.grows","value":"rhubarb","holds":{{"from":null,"until":null}},"source":"UserStated","stake":"Ordinary","level":0,"written_from":[],"origin":[]}}"#)
}

/// The subject of the claim: an entity typed as text (`memory.put_entity`, a contact of the core), its id made by
/// Memory's rule from its kind and its origin.
fn subject(f: &Folders, place: &str) -> String {
    let put = r#"{"kind":"memory.contact","origin":[103,97,114,100,101,110],"label":"the garden","fields":{},"level":0,"written_from":[]}"#;
    let key = done(f, "memory.put_entity", place, put);
    assert_eq!(key["table"], "memory.entity", "the entity's row key: {key}");
    EntityId::of(&[b"memory.contact", b"garden"]).0.to_hex()
}

/// A claim typed as text is stated; its key, as the output's JSON, reads the row back (by key), and a search for its
/// word finds it (by search).
#[test]
fn a_claim_typed_as_text_is_stated_and_found_by_key_and_by_search() {
    let f = Folders::new();
    f.make();
    let host = f.run();
    let place = place();
    let subject = subject(&f, &place);
    let key = done(&f, "memory.state_claim", &place, &claim_text(&subject));
    assert_eq!(key["table"], "memory.claim", "the claim's row key: {key}");

    let seen = done(&f, "memory.read_row", &place, &key.to_string());
    assert_eq!(seen["key"], key, "the row by its key: {seen}");
    assert_eq!(seen["row"]["kind"], "memory.claim", "{seen}");

    let hits = done(&f, "memory.search", &place, r#"{"words":"rhubarb","vector":null,"tables":[],"limit":0}"#);
    let found: Vec<&Value> = hits.as_array().expect("a list of hits").iter().map(|hit| &hit["key"]).collect();
    assert!(found.contains(&&key), "the search for the claim's word finds it: {hits}");
    stop(&f, host);
}

/// A claim whose value is rhubarb is stated; the text answers of `memory.read_row` (by key) and of `memory.search` (by
/// search) give the row's body in its kind's open form, so the word is read in both, as the claim's value.
#[test]
fn a_claims_value_is_read_as_text_by_key_and_by_search() {
    let f = Folders::new();
    f.make();
    let host = f.run();
    let place = place();
    let subject = subject(&f, &place);
    let key = done(&f, "memory.state_claim", &place, &claim_text(&subject)).to_string();

    let by_key = f.client(&["call", "memory.read_row", "--place", &place, &key]);
    assert!(by_key.status.success(), "memory.read_row: {}", text(&by_key.stderr));
    assert!(text(&by_key.stdout).contains("rhubarb"), "the text answer by key holds the claim's word: {}", text(&by_key.stdout));
    let body = &json(&by_key)["output"]["row"]["body"];
    assert_eq!(body["value"], "rhubarb", "the body in its kind's open form: {body}");
    assert_eq!(body["predicate"], "garden.grows", "{body}");
    assert_eq!(body["subject"], subject.as_str(), "{body}");

    let by_search = f.client(&["call", "memory.search", "--place", &place, r#"{"words":"rhubarb","vector":null,"tables":[],"limit":0}"#]);
    assert!(by_search.status.success(), "memory.search: {}", text(&by_search.stderr));
    assert!(text(&by_search.stdout).contains("rhubarb"), "the text answer by search holds the claim's word: {}", text(&by_search.stdout));
    let hits = json(&by_search)["output"].clone();
    let key: Value = serde_json::from_str(&key).expect("the key is JSON");
    let hit = hits.as_array().expect("a list of hits").iter().find(|hit| hit["key"] == key).unwrap_or_else(|| panic!("the search finds the claim: {hits}"));
    assert_eq!(hit["row"]["body"]["value"], "rhubarb", "the hit's body in its kind's open form: {hit}");
    assert_eq!(hit["row"]["kind"], "memory.claim", "{hit}");
    stop(&f, host);
}

/// Text that is not the verb's form is refused at the door, with the form's name and serde's sentence: the commit
/// number does not move, and the same call's name, told again with the form, is a new call that is done.
#[test]
fn text_that_is_not_the_form_is_refused_with_the_forms_name_and_never_reaches_the_gate() {
    let f = Folders::new();
    f.make();
    let host = f.run();
    let place = place();
    let subject = subject(&f, &place);
    let before = quiet_commit(&f);
    let wrong = f.client(&["call", "memory.state_claim", "--call", "the-claim", "--place", &place, r#"{"kind":"memory.claim","subject":7}"#]);
    assert_eq!(wrong.status.code(), Some(1), "refused: {}", text(&wrong.stdout));
    let error = json(&wrong);
    assert_eq!(error["data"]["word"], "host.door_frame", "{error}");
    assert_eq!(error["data"]["form"], "memory.new_claim", "the form's name: {error}");
    let said = text(&wrong.stderr);
    assert!(said.contains("host.door_frame") && said.contains("memory.new_claim") && said.contains("invalid type"), "the word, the form's name and serde's sentence: {said}");
    assert!(error["data"].get("receipt").is_none(), "no receipt: the Gate never saw it: {error}");

    let missing = f.client(&["call", "memory.search", "--place", &place, r#"{"words":"rhubarb"}"#]);
    assert_eq!(json(&missing)["data"]["form"], "memory.search_query", "{}", text(&missing.stdout));
    assert!(text(&missing.stderr).contains("missing field"), "{}", text(&missing.stderr));
    assert_eq!(commit(&f), before, "nothing reached the Gate");

    let right = f.client(&["call", "memory.state_claim", "--call", "the-claim", "--place", &place, &claim_text(&subject)]);
    assert!(right.status.success(), "the same call, now in its form, is done: {} {}", text(&right.stdout), text(&right.stderr));
    assert_eq!(json(&right)["answer"], "done");
    assert!(commit(&f) > before, "the claim is written");
    stop(&f, host);
}

/// Every file under `folder`, read whole.
fn files(folder: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).expect("the folder reads").flatten() {
        let path = entry.path();
        if path.is_dir() {
            all.extend(files(&path));
        } else if let Ok(bytes) = std::fs::read(&path) {
            all.push((path, bytes));
        }
    }
    all
}

fn holds(bytes: &[u8], value: &[u8]) -> bool {
    bytes.windows(value.len()).any(|w| w == value)
}

/// A login's value put with `--stdin value` is kept (`secret.put` is done), and its bytes are in no file of the data
/// folder and in no line the host wrote.
#[test]
fn a_value_put_from_standard_input_is_in_no_stored_row_and_no_line_the_host_wrote() {
    const VALUE: &str = "made-up-login-value-7c41e9d2";
    let f = Folders::new();
    f.make();
    let host = f.run();
    let account = Id::of(Purpose::new("host.door.test"), &[b"an account"]).to_hex();
    let put = format!(r#"{{"bindings":[{{"account":"{account}","destination":{{"host":"mail.example","subdomains":false}},"purpose":"secret.use"}}],"placement":"BearerHeader","paid":false}}"#);
    let mut client = Command::new(PROGRAM)
        .args(["call", "secret.put", &put, "--stdin", "value"])
        .env("ONEIRON_DOOR", f.door())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the client starts");
    client.stdin.take().expect("its input").write_all(VALUE.as_bytes()).expect("written");
    let out: Output = client.wait_with_output().expect("the client ends");
    assert!(out.status.success(), "secret.put: {} {}", text(&out.stdout), text(&out.stderr));
    let answer = json(&out);
    assert!(answer["output"]["secret"].is_string() && answer["output"]["handle"].is_string(), "the put's answer as its form: {answer}");
    assert!(!holds(&out.stdout, VALUE.as_bytes()), "the answer does not give the value back");

    let ended = stop(&f, host);
    let lines = [ended.stdout, ended.stderr].concat();
    assert!(!holds(&lines, VALUE.as_bytes()), "a line the host wrote holds the value: {}", text(&lines));
    let stored = files(&f.data());
    assert!(!stored.is_empty(), "the vault is on disk");
    let holding: Vec<_> = stored.iter().filter(|(_, bytes)| holds(bytes, VALUE.as_bytes())).map(|(path, _)| path.display().to_string()).collect();
    assert!(holding.is_empty(), "files of the data folder hold the value: {holding:?}");
}
