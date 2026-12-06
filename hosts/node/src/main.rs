//! The program of the base host. Its commands:
//!
//! - `host-node make <data> <keys> [--first-person <name>]`: makes the vault in the empty data folder (its Owner
//!   holds the key on this machine) and prints `made vault <id> on machine <id>, commit N`. With `--joining`, it
//!   makes an empty copy that joins a vault by a pairing (`pair answer`, which names its machine), and prints `made a
//!   copy to join a vault, commit N; ...`.
//! - `host-node run <data> <keys> [--seats <path>] [--peer <machine>=<door>]...`: opens the vault and serves its
//!   door, the socket `<keys>/door`, until `stop`; with `--seats`, also the seats' side of the door at that path,
//!   where a caller is proved by its own key alone. Each `--peer` names another machine of the vault and the socket
//!   its door is reached at on this machine (its own door, or the Owner's ssh forward of it): the path door to door.
//! - `host-node pair answer`: the offer `machine.show_link` gave on a machine of the vault, read from the standard
//!   input (that call's answer as printed, or the offer's JSON, or its hex), is answered by this joining host through
//!   its door; the answer is printed, to be redeemed there with `machine.redeem`.
//! - `host-node [--as <folder>] call <verb> [<arguments as JSON>] [--place <json>] [--stdin <field>] [--args-raw <hex>] [--call <name>]`:
//!   one call through the door; the answer is printed as JSON. With `--as`, the call is proved by the key in that
//!   folder: it signs the Gate's challenge, and each act the Gate asks it to sign first, and the call is told again.
//! - `host-node key new <folder> [--person <id>]`: makes a caller's own key in a sealed keystore in that folder and
//!   prints its public half; with `--person`, the arguments of `people.enrol_key` that bind it to that person in
//!   the vault behind the door (`args_raw`, for `call people.enrol_key --args-raw`).
//! - `host-node status` and `host-node stop`: through the door.
//! - `host-node id`: prints a new world's place as the JSON that `--place` takes.
//! - `host-node <data> <keys> <turns>`: opens the vault, runs that many turns of the loop, and closes.
//!
//! A client finds the door by `ONEIRON_DOOR`. A refusal is printed to the standard error with its word, and the exit
//! code is 1; a command line that does not read gives 2.

use core_gate::tick::TickBudget;
use core_base::fingerprint::Id;
use core_gate::open::Start;
use core_machine::MachineId;
use host_node::door::{self, DOOR_VAR, OwnKey};
use host_node::outside::{DoorPath, SharedPath};
use host_node::{Host, Opening};
use serde_json::{Map, Value, json};
use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

const USAGE: &str = "usage: host-node make <data> <keys> [--first-person <name>] [--joining] | run <data> <keys> [--seats <path>] [--peer <machine>=<door>]... | pair answer < offer | [--as <folder>] call <verb> [<json>] [--place <json>] [--stdin <field>] [--args-raw <hex>] [--call <name>] | key new <folder> [--person <id>] | status | stop | id | <data folder> <keys folder> <turns>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["make", data, keys, rest @ ..] => make(data, keys, rest),
        ["run", data, keys, rest @ ..] => run(data, keys, rest),
        ["pair", "answer"] => pair_answer(),
        ["call", verb, rest @ ..] => call(None, verb, rest),
        ["--as", folder, "call", verb, rest @ ..] => call(Some(folder), verb, rest),
        ["key", "new", folder] => key_new(folder, None),
        ["key", "new", folder, "--person", person] => key_new(folder, Some(person)),
        ["status"] => through_door("status", json!({})),
        ["stop"] => through_door("stop", json!({})),
        ["id"] => {
            println!("{}", door::new_world_place());
            ExitCode::SUCCESS
        }
        [data, keys, turns] if turns.parse::<u32>().is_ok() => turns_of(data, keys, turns.parse().unwrap_or(0)),
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn open(opening: Opening) -> Result<Host, ExitCode> {
    Host::open(opening).map_err(|refusal| {
        eprintln!("{refusal}");
        ExitCode::from(1)
    })
}

fn make(data: &str, keys: &str, rest: &[&str]) -> ExitCode {
    let (mut first_person, mut start) = (String::new(), Start::OwnersKey);
    let mut words = rest.iter();
    while let Some(word) = words.next() {
        match (*word, words.clone().next()) {
            ("--first-person", Some(name)) => {
                first_person = (*name).to_string();
                words.next();
            }
            ("--joining", _) => start = Start::Joining,
            _ => return usage(),
        }
    }
    let joining = matches!(start, Start::Joining);
    let full = std::fs::read_dir(data).map(|mut entries| entries.next().is_some()).unwrap_or(false);
    if full {
        eprintln!("host.not_empty: the folder {data} already holds a vault; `host-node run {data} {keys}` opens it");
        return ExitCode::from(1);
    }
    let host = match open(Opening { first_person, start, ..Opening::on_this_machine(data.into(), keys.into()) }) {
        Ok(host) => host,
        Err(code) => return code,
    };
    if joining {
        // The machine's own key, and so its id, is made when it answers a pairing: `pair answer` names it.
        println!("made a copy to join a vault, commit {}; its machine is named by `pair answer`", host.gate().seq());
        host.close();
        return ExitCode::SUCCESS;
    }
    let vault = host.gate().open_report().ok().and_then(|report| report.vault).map_or_else(|| "-".to_string(), |v| v.0.to_hex());
    println!("made vault {vault} on machine {}, commit {}", host.gate().machine().to_hex(), host.gate().seq());
    host.close();
    ExitCode::SUCCESS
}

/// A machine as its id is printed (66 hex characters).
fn machine_of(text: &str) -> Option<MachineId> {
    core_base::hex::decode_vec_any_case(text).and_then(|bytes| Id::from_stored(&bytes)).map(MachineId)
}

fn run(data: &str, keys: &str, rest: &[&str]) -> ExitCode {
    let path = DoorPath::new();
    let mut peers = Vec::new();
    let mut seats = None;
    for pair in rest.chunks(2) {
        match pair {
            ["--seats", at] => seats = Some(*at),
            ["--peer", peer] => {
                let Some((machine, at)) = peer.split_once('=') else { return bad(&format!("--peer takes <machine>=<door>: {peer}")) };
                let Some(machine) = machine_of(machine) else { return bad(&format!("--peer names no machine id: {machine}")) };
                path.peer(machine, at);
                peers.push(machine);
            }
            _ => return usage(),
        }
    }
    let opening = Opening { path: SharedPath::new(path.clone()), ..Opening::on_this_machine(data.into(), keys.into()) };
    let mut host = match open(opening) {
        Ok(host) => host,
        Err(code) => return code,
    };
    host.hear_at_door(path.given());
    for machine in peers {
        host.meet(machine);
    }
    let at = door::door_in(&PathBuf::from(keys));
    println!("serving at {} (export {DOOR_VAR}={})", at.display(), at.display());
    if let Some(seats) = seats {
        println!("the seats' side at {seats}");
    }
    if let Err(e) = host.serve_with_seats(&at, seats.map(std::path::Path::new)) {
        eprintln!("host.door: {e}");
        return ExitCode::from(1);
    }
    println!("closed at commit {}", host.gate().seq());
    host.close();
    ExitCode::SUCCESS
}

fn key_new(folder: &str, person: Option<&str>) -> ExitCode {
    let key = match OwnKey::make(std::path::Path::new(folder)) {
        Ok(key) => key,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    let mut made = json!({"key": key.public(), "folder": folder});
    if let Some(person) = person {
        let Ok(person) = serde_json::from_value::<core_people::PersonId>(json!(person)) else { return bad(&format!("the person is no id: {person}")) };
        let Some(at) = door::found_door() else {
            eprintln!("host.no_door: the vault's id is read at the door; set {DOOR_VAR} to it");
            return ExitCode::from(2);
        };
        let vault = match door::ask(&at, "status", &json!({})) {
            Ok(answer) => answer.pointer("/result/vault").cloned().unwrap_or(Value::Null),
            Err(e) => {
                eprintln!("host.door: {e}");
                return ExitCode::from(4);
            }
        };
        let vault = match serde_json::from_value::<Option<core_vault::VaultId>>(vault) {
            Ok(vault) => vault,
            Err(e) => return bad(&format!("the door's vault does not read: {e}")),
        };
        let args = key.enrol_args(vault, person);
        made["enrol_key"] = serde_json::to_value(&args).unwrap_or(Value::Null);
        made["args_raw"] = json!(core_base::hex::encode(&postcard::to_allocvec(&args).expect("plain data")));
    }
    println!("{made}");
    ExitCode::SUCCESS
}

fn pair_answer() -> ExitCode {
    let mut text = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut text) {
        return bad(&format!("the standard input does not read: {e}"));
    }
    let text = text.trim();
    let params = match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(answer)) if answer.contains_key("output_raw") => json!({"offer_raw": answer["output_raw"]}),
        Ok(Value::Object(answer)) if answer.contains_key("output") => json!({"offer": answer["output"]}),
        Ok(Value::String(hex)) => json!({"offer_raw": hex}),
        Ok(offer) => json!({"offer": offer}),
        Err(_) => json!({"offer_raw": text}),
    };
    through_door("answer_pairing", params)
}

fn call(as_folder: Option<&str>, verb: &str, rest: &[&str]) -> ExitCode {
    let mut params = Map::new();
    params.insert("verb".into(), json!(verb));
    let mut args: Option<String> = None;
    let mut stdin_field: Option<&str> = None;
    let mut i = 0;
    while i < rest.len() {
        match (rest[i], rest.get(i + 1)) {
            ("--place", Some(place)) => match serde_json::from_str::<Value>(place) {
                Ok(place) => drop(params.insert("place".into(), place)),
                Err(e) => return bad(&format!("the place is no JSON: {e}")),
            },
            ("--stdin", Some(field)) => stdin_field = Some(field),
            ("--args-raw" | "--raw", Some(hex)) => drop(params.insert("args_raw".into(), json!(hex))),
            ("--call", Some(name)) => drop(params.insert("call".into(), json!(name))),
            (text, _) if args.is_none() && !text.starts_with("--") => {
                if let Err(e) = serde_json::from_str::<&serde_json::value::RawValue>(text) {
                    return bad(&format!("the arguments are no JSON: {e}"));
                }
                args = Some(text.to_string());
                i += 1;
                continue;
            }
            _ => return usage(),
        }
        i += 2;
    }
    if let Some(field) = stdin_field {
        let mut text = String::new();
        if let Err(e) = std::io::stdin().read_to_string(&mut text) {
            return bad(&format!("the standard input does not read: {e}"));
        }
        args = Some(with_field(args.as_deref(), field, &text));
        params.insert("stdin".into(), json!(field));
    }
    // The arguments travel as the text they were written in, so the order of their fields is kept.
    let mut request = Value::Object(params).to_string();
    if let Some(args) = args {
        request.pop();
        request.push_str(",\"args\":");
        request.push_str(&args);
        request.push('}');
    }
    match as_folder {
        None => through_door_raw("call", &request),
        Some(folder) => {
            let key = match OwnKey::open(std::path::Path::new(folder)) {
                Ok(key) => key,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(1);
                }
            };
            let Some(at) = door::found_door() else {
                eprintln!("host.no_door: set {DOOR_VAR} to the socket of the door");
                return ExitCode::from(2);
            };
            match door::call_as(&at, &key, &request) {
                Ok((answer, signed)) => {
                    if signed > 0 {
                        eprintln!("host.door: signed {signed} act(s) the Gate asked of this key first, and told the call again");
                    }
                    printed(&answer)
                }
                Err(e) => {
                    eprintln!("host.door: {e}");
                    ExitCode::from(1)
                }
            }
        }
    }
}

/// The arguments with one more text field, set to `text`, written last.
fn with_field(args: Option<&str>, field: &str, text: &str) -> String {
    let added = format!("{}:{}", json!(field), json!(text));
    match args.map(str::trim) {
        None | Some("{}") | Some("") => format!("{{{added}}}"),
        Some(object) => {
            let body = object.trim_end().trim_end_matches('}');
            format!("{body},{added}}}")
        }
    }
}

fn bad(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(2)
}

fn through_door(method: &str, params: Value) -> ExitCode {
    through_door_raw(method, &params.to_string())
}

fn through_door_raw(method: &str, params_text: &str) -> ExitCode {
    let Some(at) = door::found_door() else {
        eprintln!("host.no_door: set {DOOR_VAR} to the socket `host-node run <data> <keys>` serves (<keys>/door)");
        return ExitCode::from(2);
    };
    match door::ask_raw(&at, method, params_text) {
        Ok(answer) => printed(&answer),
        Err(e) => {
            eprintln!("host.door: {e}");
            ExitCode::from(1)
        }
    }
}

/// Prints the door's answer: its result on the standard output, or its error there and its message on the standard
/// error, with exit code 1.
fn printed(answer: &Value) -> ExitCode {
    if let Some(result) = answer.get("result") {
        println!("{result}");
        ExitCode::SUCCESS
    } else {
        let error = answer.get("error").cloned().unwrap_or(Value::Null);
        println!("{error}");
        let word = error.pointer("/data/word").and_then(Value::as_str);
        let message = error.get("message").and_then(Value::as_str).unwrap_or("the door gave no answer");
        match word {
            Some(_) => eprintln!("{message}"),
            None => eprintln!("host.door: {message}"),
        }
        ExitCode::from(1)
    }
}

fn turns_of(data: &str, keys: &str, turns: u32) -> ExitCode {
    let mut host = match open(Opening::on_this_machine(data.into(), keys.into())) {
        Ok(host) => host,
        Err(code) => return code,
    };
    let mut left = turns;
    if turns > 0 {
        host.run(TickBudget::default(), Duration::from_millis(50), |_| {
            left -= 1;
            left > 0
        });
    }
    println!("closed at commit {} after {turns} turns", host.gate().seq());
    host.close();
    ExitCode::SUCCESS
}
