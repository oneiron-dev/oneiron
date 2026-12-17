use host_door_client::{answers, arrivals, connection, keys};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::Command;

#[test]
fn normal_dependencies_stay_light() {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--offline", "--format-version", "1", "--locked"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    let packages = metadata["packages"].as_array().unwrap();
    let names: HashMap<_, _> = packages
        .iter()
        .map(|p| (p["id"].as_str().unwrap(), p["name"].as_str().unwrap()))
        .collect();
    let nodes: HashMap<_, _> = metadata["resolve"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| {
            (
                node["id"].as_str().unwrap(),
                node["deps"].as_array().unwrap(),
            )
        })
        .collect();
    let root = packages
        .iter()
        .find(|p| p["name"] == "host-door-client")
        .unwrap();
    let mut todo = vec![root["id"].as_str().unwrap()];
    let mut seen = HashSet::new();
    while let Some(id) = todo.pop() {
        if !seen.insert(id) {
            continue;
        }
        let name = names[id];
        assert!(
            !matches!(
                name,
                "core-store" | "core-gate" | "core-gate-read" | "core-gate-bodies" | "host-node"
            ) && !name.starts_with("pack-"),
            "heavy normal dependency: {name}"
        );
        for dep in nodes[id] {
            // Cargo reports a normal edge as null, even when the same crate is also a dev dep.
            let kinds = dep["dep_kinds"].as_array().unwrap();
            if kinds.iter().any(|k| k["kind"].is_null()) {
                todo.push(dep["pkg"].as_str().unwrap());
            }
        }
    }
}

fn respond(listener: &UnixListener, reply: Value) -> Vec<u8> {
    let (mut stream, _) = listener.accept().unwrap();
    let mut request = Vec::new();
    BufReader::new(&stream)
        .read_until(b'\n', &mut request)
        .unwrap();
    writeln!(stream, "{reply}").unwrap();
    request
}

fn exchange<T>(reply: Value, send: impl FnOnce(&Path) -> T) -> (Vec<u8>, T) {
    let dir = tempfile::tempdir().unwrap();
    let door = connection::door_in(dir.path());
    let listener = UnixListener::bind(&door).unwrap();
    let server = std::thread::spawn(move || {
        let beat = respond(
            &listener,
            json!({"jsonrpc":"2.0","id":0,"result":{"beat":true}}),
        );
        assert_eq!(
            beat,
            b"{\"id\":0,\"jsonrpc\":\"2.0\",\"method\":\"beat\"}\n"
        );
        respond(&listener, reply)
    });
    let answer = send(&door);
    (server.join().unwrap(), answer)
}

#[test]
fn call_frames_and_answers_match_the_door() {
    let result = json!({"jsonrpc":"2.0","id":1,"result":{"output":{"ok":true}}});
    let (bytes, answer) = exchange(result.clone(), |door| {
        host_door_client::ask(door, "call", &json!({"verb":"people.read"})).unwrap()
    });
    assert_eq!(
        bytes,
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"call\",\
        \"params\":{\"verb\":\"people.read\"}}\n"
    );
    assert_eq!(answer, result);

    let error = json!({"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"refused"}});
    let (bytes, answer) = exchange(error.clone(), |door| {
        let raw = "{\"verb\":\"people.read\",\n\"args\":{\"z\":1,\"a\":2}}";
        host_door_client::ask_raw(door, "call", raw).unwrap()
    });
    assert_eq!(
        bytes,
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"call\",\
        \"params\":{\"verb\":\"people.read\", \"args\":{\"z\":1,\"a\":2}}}\n"
    );
    assert_eq!(answer, error);
}

#[test]
fn client_modules_work_together() {
    let dir = tempfile::tempdir().unwrap();
    let key = keys::OwnKey::make(dir.path()).unwrap();
    let (_, proofs) = exchange(json!({"result":{"challenges":[]}}), |door| {
        answers::proofs_as(door, &key, &["first".into()])
    });
    assert_eq!(proofs.unwrap_err().kind(), ErrorKind::InvalidData);

    let params = json!({"room":"room-id","after":12});
    let (request, answer) = exchange(json!({"result":{"commit":13}}), |door| {
        arrivals::arrived(door, &params).unwrap()
    });
    let frame: Value = serde_json::from_slice(&request).unwrap();
    assert_eq!(frame["method"], "arrived");
    assert_eq!(frame["params"], params);
    assert_eq!(answer["result"]["commit"], 13);
}

#[test]
fn own_key_reopens_with_the_same_public_key() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("seat");
    let public = host_door_client::OwnKey::make(&folder).unwrap().public();
    let reopened = host_door_client::OwnKey::open(&folder).unwrap();
    assert_eq!(reopened.public(), public);
}
