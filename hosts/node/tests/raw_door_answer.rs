//! A named call can lose its reply even after the Owner's door committed it.

use host_door_client::answers::{RawAnswer, raw_call};
use host_door_client::door_in;
use serde_json::Value;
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
