//! Observe the held stream and control the number of answers the door sends back.

use host_door_client::connection::Connection;
use host_door_client::door_in;
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Duration;

fn exchange(peer: &mut BufReader<UnixStream>, id: u64, method: &str, params: &str, result: Value) {
    let mut line = String::new();
    peer.read_line(&mut line).unwrap();
    // Parsing into Value would hide reordered argument fields.
    let expected =
        format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#);
    assert_eq!(line, format!("{expected}\n"));
    let reply = json!({"jsonrpc": "2.0", "id": id, "result": result});
    writeln!(peer.get_mut(), "{reply}").unwrap();
}

fn bracketed_group(reads: &[String], answers: &[Value]) -> io::Result<Vec<Value>> {
    let dir = tempfile::tempdir().unwrap();
    let door = door_in(dir.path());
    let listener = UnixListener::bind(&door).unwrap();
    let conn = Connection::connect(&door).unwrap();
    let (stream, _) = listener.accept().unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();

    let params = format!(r#"{{"calls":[{}]}}"#, reads.join(","));
    let result = json!({"answers": answers});
    let server = std::thread::spawn(move || {
        let mut peer = BufReader::new(stream);
        exchange(&mut peer, 1, "status", "{}", json!({"commit": 10}));
        exchange(&mut peer, 2, "calls", &params, result);
        exchange(&mut peer, 3, "status", "{}", json!({"commit": 11}));
        assert!(peer.fill_buf().unwrap().is_empty(), "extra frame");
        listener.set_nonblocking(true).unwrap();
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    });

    assert_eq!(conn.ask("status", "{}").unwrap()["result"]["commit"], 10);
    let group = conn.ask_reads(reads);
    assert_eq!(conn.ask("status", "{}").unwrap()["result"]["commit"], 11);
    drop(conn);
    server.join().unwrap();
    group
}

#[test]
fn one_exchange_keeps_every_read_or_rejects_the_count() {
    let reads = [
        r#"{"verb":"row.read","call":"first","args":{"z":1,"a":2},"as":{"signature":"a"}}"#,
        r#"{"verb":"row.read","call":"middle","args":{"z":3,"a":4},"as":{"signature":"b"}}"#,
        r#"{"verb":"row.read","call":"last","args":{"z":5,"a":6},"as":{"signature":"c"}}"#,
    ]
    .map(String::from);
    let answers = [
        json!({"result": {
            "call": "first", "answer": "done", "output": {"n": 1}, "output_raw": "01"
        }}),
        json!({"error": {"code": 1, "message": "refused", "data": {
            "word": "gate.no", "why": "not allowed", "receipt": {"call": "middle"}
        }}}),
        json!({"result": {
            "call": "last", "answer": "done", "output": {"n": 5}, "output_raw": "05"
        }}),
    ];

    assert_eq!(bracketed_group(&reads, &answers).unwrap(), answers);
    let short = bracketed_group(&reads, &answers[..2]).unwrap_err();
    assert_eq!(short.kind(), ErrorKind::InvalidData);
    let extra = bracketed_group(&reads[..2], &answers).unwrap_err();
    assert_eq!(extra.kind(), ErrorKind::InvalidData);
}
