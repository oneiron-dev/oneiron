//! A named call can lose its reply even after the Owner's door committed it.

use host_door_client::answers::{RawAnswer, raw_call};
use host_door_client::{ask, door_in};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn wait_for<T>(mut ready: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "door timed out");
        thread::sleep(Duration::from_millis(10));
    }
}

fn read_line(stream: &UnixStream) -> Vec<u8> {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut line = Vec::new();
    BufReader::new(stream).read_until(b'\n', &mut line).unwrap();
    assert!(line.ends_with(b"\n"));
    line
}

/// Accept one connection. Drop it as soon as the scripted reply or relay finishes.
fn attempt<T>(
    params: &str,
    serve: impl FnOnce(UnixStream, Vec<u8>) -> T,
) -> (io::Result<RawAnswer>, T) {
    let dir = tempfile::tempdir().unwrap();
    let door = door_in(dir.path());
    let listener = UnixListener::bind(&door).unwrap();
    listener.set_nonblocking(true).unwrap();
    thread::scope(|scope| {
        let client = scope.spawn(|| raw_call(&door, params));
        let (stream, _) = wait_for(|| listener.accept().ok());
        let request = read_line(&stream);
        let observed = serve(stream, request);
        let answer = client.join().unwrap();
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
        (answer, observed)
    })
}

fn scripted(reply: &[u8]) -> io::Result<RawAnswer> {
    let params = "{\"call\":\"a\\u0020name\",\r\n\"as\":{}, \"args\":{\"z\":1e2, \"a\":\"x\\ny\"}}";
    let (answer, sent) = attempt(params, |mut stream, request| {
        stream.write_all(reply).unwrap();
        request
    });
    assert_eq!(
        sent,
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"call\",\"params\":\
          {\"call\":\"a\\u0020name\",  \"as\":{}, \"args\":{\"z\":1e2, \"a\":\"x\\ny\"}}}\n"
    );
    answer
}

fn frame(body: &str) -> String {
    format!("  {{ \"id\" : 1, {body}, \"more\":\"\\u0041\", \"jsonrpc\":\"2.0\" }} \r\n")
}

#[test]
fn exact_answers_and_only_done_has_bytes() {
    let check = |body: &str, expected| {
        let wire = frame(body);
        let RawAnswer::Reached { line, output } = scripted(wire.as_bytes()).unwrap() else {
            panic!("complete answer lost");
        };
        assert_eq!(line, wire.as_bytes());
        assert_eq!(output, expected);
    };
    check(
        r#""result": {"answer":"done","receipt":{"id":7},"output":null,"output_raw":"00Ff80"}"#,
        Some(vec![0, 255, 128]),
    );
    check(
        r#""result":{"answer":"done","output_raw":"","receipt":{}}"#,
        Some(vec![]),
    );
    check(
        r#""result": {"answer":"held", "held":"wait", "receipt":{"id":8}}"#,
        None,
    );
    check(
        r#""error": {"code":1, "message":"no", "data":{"word":"gate.no","receipt":{"id":9}}}"#,
        None,
    );
    check(r#""error":{"code":-32602,"message":"bad params"}"#, None);
    check(
        r#""error":{"code":1,"message":"sign", "data":{"word":"gate.sign_this_first"}}"#,
        None,
    );
}

#[test]
fn complete_but_invalid_is_not_a_lost_reply() {
    for body in [
        r#""result":{"answer":"done","receipt":{},"output_raw":"0x"}"#,
        r#""result":{"answer":"done","receipt":{},"output_raw":"a"}"#,
        r#""result":{"answer":"done","receipt":{},"output":"ff"}"#,
        r#""result":{"answer":"done","output_raw":"ff"}"#,
        r#""result":{"answer":"held","receipt":{}}"#,
        r#""result":null,"error":{"code":1,"message":"no"}"#,
        r#""error":{"code":1.5,"message":"no"}"#,
        r#""error":{"code":1,"message":false}"#,
    ] {
        let error = scripted(frame(body).as_bytes()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{body}");
    }
    let wrong_id =
        b"{\"jsonrpc\":\"2.0\",\"id\":\"1\",\"error\":{\"code\":1,\"message\":\"no\"}}\n";
    for line in [wrong_id.as_slice(), b"not JSON\n", b"\xff\n"] {
        assert_eq!(scripted(line).unwrap_err().kind(), ErrorKind::InvalidData);
    }
}

#[test]
fn reject_bad_params_before_connecting() {
    let dir = tempfile::tempdir().unwrap();
    let door = door_in(dir.path());
    let listener = UnixListener::bind(&door).unwrap();
    listener.set_nonblocking(true).unwrap();
    for params in [
        r#"{"args":{"call":"nested"}}"#,
        r#"{"call":"x","c\u0061ll":"y"}"#,
        r#"{"call":""}"#,
        r#"{"call":1}"#,
        r#"["name"]"#,
        r#"{"call":"x"} bad"#,
    ] {
        assert_eq!(
            raw_call(&door, params).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
    }
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}

#[test]
fn no_connection_or_no_lf_keeps_the_name() {
    let dir = tempfile::tempdir().unwrap();
    let missing = raw_call(&door_in(dir.path()), r#"{"call":"a name"}"#);
    let cut = frame(r#""error":{"code":1,"message":"no"}"#);
    for answer in [missing, scripted(cut.trim_end().as_bytes())] {
        assert!(matches!(answer.unwrap(), RawAnswer::NotReached { call } if call == "a name"));
    }
}

struct Host(Child);

impl Drop for Host {
    fn drop(&mut self) {
        // Reap even on a failed assertion, including a failure during startup.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn owner(dir: &Path) -> (Host, PathBuf) {
    const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");
    let data = dir.join("vault");
    let keys = dir.join("keys");
    let made = Command::new(PROGRAM)
        .arg("make")
        .arg(&data)
        .arg(&keys)
        .args(["--first-person", "Ann"])
        .output()
        .unwrap();
    assert!(made.status.success());
    let child = Command::new(PROGRAM)
        .arg("run")
        .arg(data)
        .arg(&keys)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let host = Host(child);
    let door = door_in(&keys);
    wait_for(|| UnixStream::connect(&door).ok());
    (host, door)
}

fn reached(door: &Path, params: &Value) -> Value {
    let RawAnswer::Reached { line, .. } = raw_call(door, &params.to_string()).unwrap() else {
        panic!("the Owner's door did not answer");
    };
    serde_json::from_slice(&line).unwrap()
}

#[test]
fn retry_after_the_relay_loses_a_committed_answer() {
    let dir = tempfile::tempdir().unwrap();
    let (mut host, door) = owner(dir.path());
    let place: Value = serde_json::from_str(&host_node::door::new_world_place()).unwrap();
    let mut write = json!({
        "verb":"memory.put_record", "call":"planting", "place":place,
        "args": {"kind":"memory.record", "text":"rhubarb in April", "fields":{},
                 "source":"UserStated", "level":0, "written_from":[], "origin":[]}
    });
    let (lost, discarded) = attempt(&write.to_string(), |_client, request| {
        let mut real = UnixStream::connect(&door).unwrap();
        real.write_all(&request).unwrap();
        read_line(&real)
    });
    let first: Value = serde_json::from_slice(&discarded).unwrap();
    assert_eq!(first["result"]["answer"], "done");
    assert!(first["result"]["receipt"].is_object());
    assert!(matches!(lost.unwrap(), RawAnswer::NotReached { call } if call == "planting"));

    let retry = reached(&door, &write);
    assert_eq!(retry["result"]["answer"], "done");
    assert_eq!(retry["result"]["receipt"], first["result"]["receipt"]);

    // A different origin would add another search hit if the changed request were applied.
    write["args"]["text"] = json!("rhubarb in May");
    write["args"]["origin"] = json!([42]);
    let refused = reached(&door, &write);
    assert_eq!(refused["error"]["data"]["word"], "gate.call_id_reused");
    let query = json!({
        "verb":"memory.search", "place":place,
        "args":{"words":"rhubarb", "vector":null, "tables":[], "limit":10}
    });
    let read = ask(&door, "call", &query).unwrap();
    let hits = read["result"]["output"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["key"], first["result"]["output"]);
    assert_eq!(hits[0]["row"]["body"]["text"], "rhubarb in April");

    let stop = ask(&door, "stop", &json!({})).unwrap();
    assert_eq!(stop["result"]["stopping"], true);
    assert!(wait_for(|| host.0.try_wait().unwrap()).success());
}
