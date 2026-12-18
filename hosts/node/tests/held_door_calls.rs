//! Many JSON-RPC 2.0 calls over one held `host_door_client::connection::Connection`.

use host_door_client::connection::Connection;
use host_door_client::door_in;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");
const HOST_WAIT: Duration = Duration::from_secs(30);
const LOCAL_WAIT: Duration = Duration::from_secs(5);

fn assert_send_sync<T: Send + Sync>() {}

fn wait_for<T>(limit: Duration, what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(start.elapsed() < limit, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn recv_bounded<T>(rx: &mpsc::Receiver<T>, what: &str) -> T {
    rx.recv_timeout(LOCAL_WAIT)
        .unwrap_or_else(|e| panic!("timed out waiting for {what}: {e}"))
}

fn bind_local() -> (tempfile::TempDir, PathBuf, UnixListener) {
    let dir = tempfile::tempdir().expect("temporary folder");
    let door = door_in(dir.path());
    let listener = UnixListener::bind(&door).expect("bind local door");
    listener.set_nonblocking(true).expect("nonblocking accept");
    (dir, door, listener)
}

fn accept_one(listener: &UnixListener) -> UnixStream {
    let (stream, _) = wait_for(LOCAL_WAIT, "client connection", || listener.accept().ok());
    stream.set_nonblocking(false).expect("blocking stream");
    stream
        .set_read_timeout(Some(LOCAL_WAIT))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(LOCAL_WAIT))
        .expect("write timeout");
    stream
}

fn assert_no_more_connections(listener: &UnixListener) {
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        ErrorKind::WouldBlock,
        "unexpected extra connection to local listener"
    );
}

fn read_frame(reader: &mut BufReader<UnixStream>) -> Vec<u8> {
    let mut line = Vec::new();
    let n = reader.read_until(b'\n', &mut line).expect("read request");
    assert!(
        n > 0 && line.ends_with(b"\n"),
        "expected LF-terminated line"
    );
    line
}

fn spawn_ask(
    conn: &Arc<Connection>,
    method: &'static str,
    params: &'static str,
) -> (thread::JoinHandle<()>, mpsc::Receiver<io::Result<Value>>) {
    let conn = Arc::clone(conn);
    let (tx, rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        let _ = tx.send(conn.ask(method, params));
    });
    (handle, rx)
}

struct Host(Option<Child>);

impl Host {
    fn start(data: &Path, keys: &Path) -> Self {
        let made = Command::new(PROGRAM)
            .arg("make")
            .arg(data)
            .arg(keys)
            .args(["--first-person", "Ann"])
            .output()
            .expect("host-node make");
        assert!(
            made.status.success(),
            "make failed: {}",
            String::from_utf8_lossy(&made.stderr)
        );
        let child = Command::new(PROGRAM)
            .arg("run")
            .arg(data)
            .arg(keys)
            .env_remove("ONEIRON_TURN_TRACE")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("host-node run");
        Self(Some(child))
    }

    fn stop_and_reap(mut self, door: &Path) -> Output {
        let stop_conn = Connection::connect(door).expect("connect for stop");
        let stopped = stop_conn.ask("stop", "{}").expect("stop answer");
        assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
        drop(stop_conn);
        let mut child = self.0.take().expect("child present");
        wait_for(HOST_WAIT, "host-node exit", || {
            child.try_wait().expect("try_wait")
        });
        child.wait_with_output().expect("host-node output")
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
fn real_host_node_many_calls_on_one_connection() {
    assert_send_sync::<Connection>();

    let dir = tempfile::tempdir().expect("temporary folder");
    let data = dir.path().join("vault");
    let keys = dir.path().join("keys");
    let door = door_in(&keys);
    let host = Host::start(&data, &keys);

    let conn = Arc::new(wait_for(HOST_WAIT, "host-node door", || {
        Connection::connect(&door).ok()
    }));

    // 1. status
    let status = conn.ask("status", "{}").expect("status");
    assert_eq!(status["jsonrpc"], "2.0");
    assert!(status["result"]["vault"].is_string(), "{status}");
    assert!(status["result"]["commit"].is_u64(), "{status}");

    // 2. people.read
    let read1 = conn
        .ask("call", r#"{"verb":"people.read","args":null}"#)
        .expect("people.read #1");
    assert_eq!(read1["jsonrpc"], "2.0");
    assert_eq!(read1["result"]["answer"], "done", "{read1}");
    let expected_hex = read1["result"]["output_raw"]
        .as_str()
        .expect("output_raw hex");
    assert!(
        !expected_hex.is_empty() && expected_hex.bytes().all(|b| b.is_ascii_hexdigit()),
        "{read1}"
    );

    // Invalid params produce InvalidInput without harming the held stream.
    for bad in ["not json", "[1,2]", "null"] {
        assert_eq!(
            conn.ask("call", bad).unwrap_err().kind(),
            ErrorKind::InvalidInput,
            "expected InvalidInput for {bad}"
        );
    }

    // 3 & 4. Overlapping refusal + people.read with explicit call name and CR/LF whitespace.
    let (h_refuse, rx_refuse) = spawn_ask(&conn, "call", r#"{"verb":"no.such.verb","args":null}"#);
    let (h_read2, rx_read2) = spawn_ask(
        &conn,
        "call",
        "{\r\n\"verb\":\"people.read\",\n\"call\":\"held-read-call\",\n\"args\":null}",
    );
    let refused = recv_bounded(&rx_refuse, "refusal answer").expect("refusal is Ok(Value)");
    let read2 = recv_bounded(&rx_read2, "people.read #2").expect("people.read #2");
    h_refuse.join().unwrap();
    h_read2.join().unwrap();

    assert_eq!(refused["jsonrpc"], "2.0");
    assert!(refused.get("result").is_none(), "{refused}");
    assert_eq!(refused["error"]["code"], 1, "{refused}");
    assert!(refused["error"]["message"].is_string(), "{refused}");

    assert_eq!(read2["jsonrpc"], "2.0");
    assert_eq!(read2["result"]["answer"], "done", "{read2}");
    assert_eq!(read2["result"]["output_raw"], expected_hex, "{read2}");

    // 5. Follow-up people.read after refusal still succeeds on the same connection.
    let read3 = conn
        .ask("call", r#"{"verb":"people.read","args_raw":""}"#)
        .expect("people.read #3");
    assert_eq!(read3["jsonrpc"], "2.0");
    assert_eq!(read3["result"]["answer"], "done", "{read3}");
    assert_eq!(read3["result"]["output_raw"], expected_hex, "{read3}");

    // All five calls received distinct positive u64 ids.
    let answers = [&status, &read1, &refused, &read2, &read3];
    let ids: HashSet<u64> = answers
        .iter()
        .map(|a| a["id"].as_u64().expect("positive u64 id"))
        .collect();
    assert_eq!(ids.len(), 5, "distinct ids: {ids:?}");
    assert!(ids.iter().all(|&id| id > 0), "positive ids: {ids:?}");

    drop(conn);
    let ended = host.stop_and_reap(&door);
    assert!(
        ended.status.success(),
        "host exit failed: {}",
        String::from_utf8_lossy(&ended.stderr)
    );
    assert!(
        String::from_utf8_lossy(&ended.stdout).contains("closed at commit"),
        "{}",
        String::from_utf8_lossy(&ended.stdout)
    );

    let log = String::from_utf8_lossy(&ended.stderr);
    let non_stop_calls: Vec<&str> = log
        .lines()
        .filter(|line| line.starts_with("door.call: ") && !line.ends_with(" stop - -"))
        .collect();
    assert_eq!(
        non_stop_calls.len(),
        5,
        "expected 5 logged calls on held connection: {log}"
    );
    let conn_numbers: HashSet<&str> = non_stop_calls
        .iter()
        .map(|line| line.split_whitespace().nth(2).expect("connection number"))
        .collect();
    assert_eq!(
        conn_numbers.len(),
        1,
        "all held calls must share one connection number: {log}"
    );
    let held_num = *conn_numbers.iter().next().unwrap();
    let people_reads = non_stop_calls
        .iter()
        .filter(|line| line.contains(" call people.read "))
        .count();
    let refusals = non_stop_calls
        .iter()
        .filter(|line| line.contains(" call no.such.verb "))
        .count();
    assert_eq!(people_reads, 3, "{log}");
    assert_eq!(refusals, 1, "{log}");

    let open_matches: Vec<&str> = log
        .lines()
        .filter(|line| {
            line.starts_with("door.open: ") && line.split_whitespace().nth(2) == Some(held_num)
        })
        .collect();
    assert_eq!(open_matches.len(), 1, "one door.open for {held_num}: {log}");
}

#[test]
fn overlapping_out_of_order_framing_and_error_isolation() {
    let (_dir, door, listener) = bind_local();
    let conn = Arc::new(Connection::connect(&door).expect("connect"));
    let peer = accept_one(&listener);
    assert_no_more_connections(&listener);

    let mut writer = peer.try_clone().expect("clone peer");
    let mut reader = BufReader::new(peer);

    // Invalid JSON and non-object params fail locally with InvalidInput and leave the stream live.
    for bad in [
        "",
        "   ",
        "{bad",
        "{} extra",
        "null",
        "[]",
        "[1,2]",
        "42",
        "true",
        "\"{}\"",
        "{\"a\":\"raw\nnewline\"}",
    ] {
        assert_eq!(
            conn.ask("call", bad).unwrap_err().kind(),
            ErrorKind::InvalidInput,
            "bad params: {bad:?}"
        );
    }

    // Two overlapping requests: read BOTH before replying, then answer the second first.
    let params_a = "{\"verb\":\"one\",\r\n\"call\":\"keep-call-a\",\"args\":{\"z\":1,\"a\":2}}";
    let params_b =
        "{\"verb\":\"two\",\n\"call\":\"keep-call-b\",\"args\":{\"y\":\"x\\ny\",\"b\":3}}";
    let (ha, rxa) = spawn_ask(&conn, "call", params_a);
    let (hb, rxb) = spawn_ask(&conn, "call", params_b);

    let raw1 = read_frame(&mut reader);
    let raw2 = read_frame(&mut reader);
    let line1 = std::str::from_utf8(&raw1).expect("utf8 req 1");
    let line2 = std::str::from_utf8(&raw2).expect("utf8 req 2");
    assert!(!line1[..line1.len() - 1].contains(['\r', '\n']));
    assert!(!line2[..line2.len() - 1].contains(['\r', '\n']));

    let v1: Value = serde_json::from_str(line1).expect("json req 1");
    let v2: Value = serde_json::from_str(line2).expect("json req 2");
    let id1 = v1["id"].as_u64().expect("id 1");
    let id2 = v2["id"].as_u64().expect("id 2");
    assert!(id1 > 0 && id2 > 0 && id1 != id2);
    assert_eq!(v1["jsonrpc"], "2.0");
    assert_eq!(v2["jsonrpc"], "2.0");

    let expected_a = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"call\",\
         \"params\":{{\"verb\":\"one\",  \"call\":\"keep-call-a\",\
         \"args\":{{\"z\":1,\"a\":2}}}}}}\n",
        if v1["params"]["verb"] == "one" {
            id1
        } else {
            id2
        }
    );
    let expected_b = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"call\",\
         \"params\":{{\"verb\":\"two\", \"call\":\"keep-call-b\",\
         \"args\":{{\"y\":\"x\\ny\",\"b\":3}}}}}}\n",
        if v1["params"]["verb"] == "two" {
            id1
        } else {
            id2
        }
    );
    let (id_a, id_b) = if v1["params"]["verb"] == "one" {
        assert_eq!(line1, expected_a);
        assert_eq!(line2, expected_b);
        (id1, id2)
    } else {
        assert_eq!(line1, expected_b);
        assert_eq!(line2, expected_a);
        (id2, id1)
    };

    // Reply to the SECOND request on the wire FIRST, then the FIRST request.
    let reply_second = json!({"jsonrpc": "2.0", "id": id2, "result": {"which": "second"}});
    let reply_first = json!({"jsonrpc": "2.0", "id": id1, "result": {"which": "first"}});
    writeln!(writer, "{reply_second}").unwrap();
    writer.flush().unwrap();
    writeln!(writer, "{reply_first}").unwrap();
    writer.flush().unwrap();

    let got_a = recv_bounded(&rxa, "caller A").expect("caller A ok");
    let got_b = recv_bounded(&rxb, "caller B").expect("caller B ok");
    ha.join().unwrap();
    hb.join().unwrap();

    assert_eq!(got_a["id"].as_u64(), Some(id_a));
    assert_eq!(got_b["id"].as_u64(), Some(id_b));
    assert_eq!(
        got_a,
        if id_a == id1 {
            reply_first
        } else {
            reply_second
        }
    );
    assert_eq!(
        got_b,
        if id_b == id1 {
            json!({"jsonrpc": "2.0", "id": id1, "result": {"which": "first"}})
        } else {
            json!({"jsonrpc": "2.0", "id": id2, "result": {"which": "second"}})
        }
    );

    // Identical method and params: routed by id alone; valid RPC error stays isolated to its caller
    // and null result is accepted.
    let (hc, rxc) = spawn_ask(&conn, "call", r#"{"verb":"same","call":"same-name"}"#);
    let (hd, rxd) = spawn_ask(&conn, "call", r#"{"verb":"same","call":"same-name"}"#);
    let req3: Value = serde_json::from_slice(&read_frame(&mut reader)).unwrap();
    let req4: Value = serde_json::from_slice(&read_frame(&mut reader)).unwrap();
    let id3 = req3["id"].as_u64().unwrap();
    let id4 = req4["id"].as_u64().unwrap();
    assert!(id3 != id4 && id3 != id1 && id3 != id2 && id4 != id1 && id4 != id2);

    let err_env = json!({
        "jsonrpc": "2.0",
        "id": id4,
        "error": {"code": 1, "message": "refused", "data": {"word": "gate.no"}}
    });
    let null_res = json!({"jsonrpc": "2.0", "id": id3, "result": null});
    writeln!(writer, "{err_env}").unwrap();
    writer.flush().unwrap();
    writeln!(writer, "{null_res}").unwrap();
    writer.flush().unwrap();

    let got_c = recv_bounded(&rxc, "caller C").expect("caller C ok");
    let got_d = recv_bounded(&rxd, "caller D").expect("caller D ok");
    hc.join().unwrap();
    hd.join().unwrap();

    let got_pair = [got_c, got_d];
    assert!(got_pair.contains(&err_env), "{got_pair:?}");
    assert!(got_pair.contains(&null_res), "{got_pair:?}");

    // Follow-up ask still works on the same connection.
    let (he, rxe) = spawn_ask(&conn, "status", "{}");
    let req5: Value = serde_json::from_slice(&read_frame(&mut reader)).unwrap();
    let id5 = req5["id"].as_u64().unwrap();
    let ok5 = json!({"jsonrpc": "2.0", "id": id5, "result": {"alive": true}});
    writeln!(writer, "{ok5}").unwrap();
    writer.flush().unwrap();
    assert_eq!(recv_bounded(&rxe, "caller E").unwrap(), ok5);
    he.join().unwrap();

    assert_no_more_connections(&listener);
}

#[test]
fn malformed_and_protocol_errors_fail_all_pending_with_invalid_data() {
    let cases: &[(&str, &[u8])] = &[
        ("malformed json", b"not json\n"),
        ("invalid utf8", b"\xff\n"),
        ("non-object json", b"[1,2]\n"),
        (
            "trailing garbage",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}} extra\n",
        ),
        ("missing version", b"{\"id\":1,\"result\":{}}\n"),
        (
            "wrong version",
            b"{\"jsonrpc\":\"1.0\",\"id\":1,\"result\":{}}\n",
        ),
        (
            "numeric version",
            b"{\"jsonrpc\":2.0,\"id\":1,\"result\":{}}\n",
        ),
        ("missing id", b"{\"jsonrpc\":\"2.0\",\"result\":{}}\n"),
        (
            "string id",
            b"{\"jsonrpc\":\"2.0\",\"id\":\"1\",\"result\":{}}\n",
        ),
        (
            "null id",
            b"{\"jsonrpc\":\"2.0\",\"id\":null,\"result\":{}}\n",
        ),
        (
            "negative id",
            b"{\"jsonrpc\":\"2.0\",\"id\":-1,\"result\":{}}\n",
        ),
        (
            "float id",
            b"{\"jsonrpc\":\"2.0\",\"id\":1.0,\"result\":{}}\n",
        ),
        (
            "bool id",
            b"{\"jsonrpc\":\"2.0\",\"id\":true,\"result\":{}}\n",
        ),
        ("zero id", b"{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{}}\n"),
        (
            "unexpected id",
            b"{\"jsonrpc\":\"2.0\",\"id\":999,\"result\":{}}\n",
        ),
        (
            "duplicate id key",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"id\":2,\"result\":{}}\n",
        ),
        (
            "duplicate result key",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{},\"result\":{}}\n",
        ),
        (
            "neither result nor error",
            b"{\"jsonrpc\":\"2.0\",\"id\":1}\n",
        ),
        (
            "both result and error",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{},\
              \"error\":{\"code\":1,\"message\":\"no\"}}\n",
        ),
        (
            "both null result and error",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null,\
              \"error\":{\"code\":1,\"message\":\"no\"}}\n",
        ),
        (
            "both result and null error",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{},\"error\":null}\n",
        ),
        (
            "null error",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":null}\n",
        ),
        (
            "string error",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":\"no\"}\n",
        ),
        (
            "array error",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":[1,\"no\"]}\n",
        ),
        (
            "error missing message",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":1}}\n",
        ),
        (
            "error missing code",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"message\":\"no\"}}\n",
        ),
        (
            "error float code",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":1.5,\"message\":\"no\"}}\n",
        ),
        (
            "error string code",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":\"1\",\"message\":\"no\"}}\n",
        ),
    ];

    for &(label, bad_reply) in cases {
        let (_dir, door, listener) = bind_local();
        let conn = Arc::new(Connection::connect(&door).expect("connect"));
        let peer = accept_one(&listener);
        let mut writer = peer.try_clone().expect("clone peer");
        let mut reader = BufReader::new(peer);

        let (h1, rx1) = spawn_ask(&conn, "status", "{}");
        let (h2, rx2) = spawn_ask(&conn, "status", "{}");
        let _ = read_frame(&mut reader);
        let _ = read_frame(&mut reader);

        writer.write_all(bad_reply).unwrap();
        writer.flush().unwrap();

        let e1 = recv_bounded(&rx1, label).unwrap_err();
        let e2 = recv_bounded(&rx2, label).unwrap_err();
        h1.join().unwrap();
        h2.join().unwrap();
        assert_eq!(e1.kind(), ErrorKind::InvalidData, "{label}: {e1}");
        assert_eq!(e2.kind(), ErrorKind::InvalidData, "{label}: {e2}");

        // Subsequent asks fail immediately without reconnecting or replaying.
        let after = conn.ask("status", "{}").unwrap_err();
        assert_eq!(
            after.kind(),
            ErrorKind::InvalidData,
            "{label} after: {after}"
        );
        assert_no_more_connections(&listener);
    }
}

#[test]
fn duplicate_id_fails_pending_without_undoing_delivered_answer() {
    let (_dir, door, listener) = bind_local();
    let conn = Arc::new(Connection::connect(&door).expect("connect"));
    let peer = accept_one(&listener);
    let mut writer = peer.try_clone().expect("clone peer");
    let mut reader = BufReader::new(peer);

    let (h1, rx1) = spawn_ask(&conn, "call", r#"{"verb":"first"}"#);
    let (h2, rx2) = spawn_ask(&conn, "call", r#"{"verb":"second"}"#);

    let req1: Value = serde_json::from_slice(&read_frame(&mut reader)).unwrap();
    let req2: Value = serde_json::from_slice(&read_frame(&mut reader)).unwrap();
    let first_id = req1["id"].as_u64().unwrap();
    let first_is_h1 = req1["params"]["verb"] == "first";
    let _second_id = req2["id"].as_u64().unwrap();

    // Deliver a valid reply for first_id, then immediately send a duplicate reply for first_id
    // while the second request is still pending.
    let reply1 = json!({"jsonrpc": "2.0", "id": first_id, "result": {"delivered": 1}});
    let dup = json!({"jsonrpc": "2.0", "id": first_id, "result": {"delivered": "duplicate"}});
    let payload = format!("{reply1}\n{dup}\n");
    writer.write_all(payload.as_bytes()).unwrap();
    writer.flush().unwrap();

    let res1 = recv_bounded(&rx1, "caller 1");
    let res2 = recv_bounded(&rx2, "caller 2");
    h1.join().unwrap();
    h2.join().unwrap();

    let (delivered, failed) = if first_is_h1 {
        (res1, res2)
    } else {
        (res2, res1)
    };
    assert_eq!(delivered.expect("delivered answer stands"), reply1);
    assert_eq!(failed.unwrap_err().kind(), ErrorKind::InvalidData);

    // Subsequent asks fail without reconnecting or replaying.
    assert_eq!(
        conn.ask("status", "{}").unwrap_err().kind(),
        ErrorKind::InvalidData
    );
    assert_no_more_connections(&listener);
}

#[test]
fn disconnect_and_partial_final_line_wake_callers_in_flight() {
    // 1. Clean EOF with two callers in flight.
    {
        let (_dir, door, listener) = bind_local();
        let conn = Arc::new(Connection::connect(&door).expect("connect"));
        let peer = accept_one(&listener);
        let mut reader = BufReader::new(peer);

        let (h1, rx1) = spawn_ask(&conn, "status", "{}");
        let (h2, rx2) = spawn_ask(&conn, "status", "{}");
        let _ = read_frame(&mut reader);
        let _ = read_frame(&mut reader);

        drop(reader);

        let e1 = recv_bounded(&rx1, "eof caller 1").unwrap_err();
        let e2 = recv_bounded(&rx2, "eof caller 2").unwrap_err();
        h1.join().unwrap();
        h2.join().unwrap();
        assert_eq!(e1.kind(), ErrorKind::UnexpectedEof, "{e1}");
        assert_eq!(e2.kind(), ErrorKind::UnexpectedEof, "{e2}");

        let after = conn.ask("status", "{}").unwrap_err();
        assert_eq!(after.kind(), ErrorKind::UnexpectedEof, "{after}");
        assert_no_more_connections(&listener);
    }

    // 2. One valid reply followed by a partial final line (no LF) and EOF.
    {
        let (_dir, door, listener) = bind_local();
        let conn = Arc::new(Connection::connect(&door).expect("connect"));
        let peer = accept_one(&listener);
        let mut writer = peer.try_clone().expect("clone peer");
        let mut reader = BufReader::new(peer);

        let (h1, rx1) = spawn_ask(&conn, "call", r#"{"verb":"first"}"#);
        let (h2, rx2) = spawn_ask(&conn, "call", r#"{"verb":"second"}"#);
        let req1: Value = serde_json::from_slice(&read_frame(&mut reader)).unwrap();
        let req2: Value = serde_json::from_slice(&read_frame(&mut reader)).unwrap();
        let id1 = req1["id"].as_u64().unwrap();
        let id2 = req2["id"].as_u64().unwrap();
        let first_is_h1 = req1["params"]["verb"] == "first";

        let reply1 = json!({"jsonrpc": "2.0", "id": id1, "result": {"ok": 1}});
        let partial = format!("{{\"jsonrpc\":\"2.0\",\"id\":{id2},\"result\":{{\"ok\":2}}}}");
        writer
            .write_all(format!("{reply1}\n{partial}").as_bytes())
            .unwrap();
        writer.flush().unwrap();
        drop(writer);
        drop(reader);

        let res1 = recv_bounded(&rx1, "partial caller 1");
        let res2 = recv_bounded(&rx2, "partial caller 2");
        h1.join().unwrap();
        h2.join().unwrap();

        let (delivered, failed) = if first_is_h1 {
            (res1, res2)
        } else {
            (res2, res1)
        };
        assert_eq!(delivered.expect("first reply stands"), reply1);
        assert_eq!(failed.unwrap_err().kind(), ErrorKind::UnexpectedEof);

        let after = conn.ask("status", "{}").unwrap_err();
        assert_eq!(after.kind(), ErrorKind::UnexpectedEof, "{after}");
        assert_no_more_connections(&listener);
    }
}

#[test]
fn last_drop_closes_socket_and_releases_reader_while_peer_is_idle() {
    let (_dir, door, listener) = bind_local();
    let conn1 = Arc::new(Connection::connect(&door).expect("connect"));
    let conn2 = Arc::clone(&conn1);
    let peer = accept_one(&listener);
    let mut writer = peer.try_clone().expect("clone peer");
    let mut reader = BufReader::new(peer);

    // Dropping a non-last Arc keeps the connection open and usable.
    drop(conn1);
    let (h, rx) = spawn_ask(&conn2, "status", "{}");
    let req: Value = serde_json::from_slice(&read_frame(&mut reader)).unwrap();
    let id = req["id"].as_u64().unwrap();
    let reply = json!({"jsonrpc": "2.0", "id": id, "result": {"ok": true}});
    writeln!(writer, "{reply}").unwrap();
    writer.flush().unwrap();
    assert_eq!(
        recv_bounded(&rx, "alive after first Arc drop").unwrap(),
        reply
    );
    h.join().unwrap();

    // Dropping the last Arc while the peer stays idle must return promptly (releasing the reader)
    // and close the socket so the peer observes EOF.
    let (drop_tx, drop_rx) = mpsc::channel();
    let dropper = thread::spawn(move || {
        drop(conn2);
        let _ = drop_tx.send(());
    });
    recv_bounded(&drop_rx, "last Connection drop");
    dropper.join().unwrap();

    let mut buf = [0u8; 16];
    let n = reader.get_mut().read(&mut buf).expect("peer read EOF");
    assert_eq!(n, 0, "peer must observe EOF once last Connection drops");
}
