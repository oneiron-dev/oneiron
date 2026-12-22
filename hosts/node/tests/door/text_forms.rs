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
