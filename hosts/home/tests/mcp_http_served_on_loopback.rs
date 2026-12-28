//! End-to-end proofs for `the-home-serves-its-mcp-door-on-loopback-with-host-kept-books`:
//! - Unset `machine.mcp_http_listen` (default) binds nothing; setting a loopback address serves
//!   the MCP HTTP door on that loopback address only.
//! - Any non-loopback address is refused and binds nothing (and non-Owners cannot set the risky
//!   Setting).
//! - Host-kept books (`<keys>/mcp-books.json`, managed via `oneiron mcp-books`) hold only
//!   domain-separated BLAKE3 digests (never raw bearers) and are read fresh at every request.
//! - Each bearer maps to its ONE keyed seat judged by the Gate; revocation holds immediately from
//!   the next request; unknown, wrong-issuer, and wrongly scoped bearers are refused per the
//!   landed access rule.
//! - An outside resident signed in through a stand-in front reads its task given by name with its
//!   brief, writes its result, and wakes the giver once.

use host_mcp::http::books::{BearerDigest, Books};
use host_mcp::http::{DEFAULT_HTTP_IO_TIMEOUT, Limits};
use host_node::door;
use proofs_host::mcp::page;
use proofs_host::program::{Home, Seat, note, program, task, text, with, word, world};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const REVISION: &str = "2026-07-28";
const SCOPE_MCP: &str = "mcp";
const IO_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug)]
struct HttpReply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl HttpReply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| {
            panic!("HTTP {} body is not JSON ({e}): {}", self.status, self.body)
        })
    }
}

fn free_loopback_addr() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral loopback");
    let addr = listener.local_addr().expect("ephemeral local addr");
    drop(listener);
    addr
}

fn raw_http(
    addr: SocketAddr,
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> io::Result<HttpReply> {
    let mut stream = TcpStream::connect_timeout(&addr, IO_TIMEOUT)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut wire = format!("{method} {target} HTTP/1.1\r\n");
    for (k, v) in headers {
        wire.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty()
        && !headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("content-length"))
    {
        wire.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    wire.push_str("Connection: close\r\n\r\n");
    wire.push_str(body);
    stream.write_all(wire.as_bytes())?;
    stream.flush()?;
    read_http_reply(stream)
}

fn read_http_reply(stream: TcpStream) -> io::Result<HttpReply> {
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line)?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("bad status: {status_line:?}"),
            )
        })?;
    let mut headers = Vec::new();
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line == "\n" || line.is_empty() {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if let Some((k, v)) = trimmed.split_once(':') {
            let name = k.trim().to_string();
            let val = v.trim().to_string();
            if name.eq_ignore_ascii_case("content-length") {
                content_length = val.parse::<usize>().ok();
            }
            headers.push((name, val));
        }
    }
    let body = match content_length {
        Some(len) => {
            let mut buf = vec![0u8; len];
            reader.read_exact(&mut buf)?;
            String::from_utf8(buf)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?
        }
        None => {
            let mut buf = String::new();
            reader.read_to_string(&mut buf)?;
            buf
        }
    };
    Ok(HttpReply {
        status,
        headers,
        body,
    })
}

/// Stand-in outside front/issuer: mints and keeps residents' bearers outside the Engine, accepts
/// requests from outside residents on its own loopback socket, attaches the resident's bearer,
/// forwards `POST /mcp` to the home program's loopback MCP HTTP door, and relays the response.
struct StandInFront {
    front_addr: SocketAddr,
    issuer: String,
    target_door: Arc<Mutex<Option<SocketAddr>>>,
    bearers: Arc<Mutex<BTreeMap<String, String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl StandInFront {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stand-in front");
        let front_addr = listener.local_addr().expect("front local addr");
        listener.set_nonblocking(true).expect("front nonblocking");
        let issuer = format!("http://{front_addr}");
        let target_door: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
        let bearers: Arc<Mutex<BTreeMap<String, String>>> = Arc::new(Mutex::new(BTreeMap::new()));
        let stop = Arc::new(AtomicBool::new(false));

        let t_door = Arc::clone(&target_door);
        let t_bearers = Arc::clone(&bearers);
        let t_stop = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            while !t_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = handle_front_client(stream, &t_door, &t_bearers);
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        });

        Self {
            front_addr,
            issuer,
            target_door,
            bearers,
            stop,
            thread: Some(thread),
        }
    }

    fn issuer(&self) -> &str {
        &self.issuer
    }

    fn set_door(&self, addr: SocketAddr) {
        *self
            .target_door
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(addr);
    }

    /// Issue a resident bearer outside the Engine and retain it in the front's session table.
    fn issue(&self, resident: &str, bearer: &str) -> String {
        self.bearers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(resident.to_string(), bearer.to_string());
        bearer.to_string()
    }

    /// Forward an MCP POST as a signed-in resident: the front attaches that resident's bearer.
    fn post_as(&self, resident: &str, body: &str) -> HttpReply {
        let bearer = self
            .bearers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(resident)
            .cloned()
            .unwrap_or_else(|| panic!("front has no bearer for {resident}"));
        let reply = raw_http(
            self.front_addr,
            "POST",
            "/forward",
            &[
                ("Host", &self.front_addr.to_string()),
                ("X-Front-Resident", resident),
                ("Content-Type", "application/json"),
            ],
            body,
        )
        .expect("stand-in front answered");
        assert!(
            !format!("{:?}{}", reply.headers, reply.body).contains(&bearer),
            "door response must never reflect a bearer"
        );
        reply
    }

    /// Forward an MCP POST with an explicit optional raw bearer (for anonymous/unknown/wrong-scope tests).
    fn post_with_bearer(&self, bearer: Option<&str>, body: &str) -> HttpReply {
        let host = self.front_addr.to_string();
        let mut headers = vec![
            ("Host", host.as_str()),
            ("Content-Type", "application/json"),
        ];
        if let Some(tok) = bearer {
            headers.push(("X-Front-Bearer", tok));
        }
        let reply = raw_http(self.front_addr, "POST", "/forward", &headers, body)
            .expect("stand-in front answered");
        if let Some(tok) = bearer {
            assert!(
                !format!("{:?}{}", reply.headers, reply.body).contains(tok),
                "door response must never reflect a bearer"
            );
        }
        reply
    }
}

impl Drop for StandInFront {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn handle_front_client(
    mut stream: TcpStream,
    target_door: &Arc<Mutex<Option<SocketAddr>>>,
    bearers: &Arc<Mutex<BTreeMap<String, String>>>,
) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut req_line = String::new();
    if reader.read_line(&mut req_line)? == 0 {
        return Ok(());
    }
    let mut resident: Option<String> = None;
    let mut explicit_bearer: Option<String> = None;
    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line == "\n" || line.is_empty() {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if let Some((k, v)) = trimmed.split_once(':') {
            let k = k.trim();
            let v = v.trim();
            if k.eq_ignore_ascii_case("x-front-resident") {
                resident = Some(v.to_string());
            } else if k.eq_ignore_ascii_case("x-front-bearer") {
                explicit_bearer = Some(v.to_string());
            } else if k.eq_ignore_ascii_case("content-length") {
                content_length = v.parse::<usize>().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0u8; content_length];
    reader.read_exact(&mut body)?;
    let body_str = String::from_utf8_lossy(&body).into_owned();

    let bearer = explicit_bearer.or_else(|| {
        resident.and_then(|name| {
            bearers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&name)
                .cloned()
        })
    });
    let door_addr = (*target_door.lock().unwrap_or_else(PoisonError::into_inner))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "door not set"))?;

    let host = door_addr.to_string();
    let auth = bearer.as_deref().map(|b| format!("Bearer {b}"));
    let mut headers = vec![
        ("Host", host.as_str()),
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
    ];
    if let Some(ref line) = auth {
        headers.push(("Authorization", line.as_str()));
    }
    let reply = raw_http(door_addr, "POST", "/mcp", &headers, &body_str)?;
    let mut out = format!("HTTP/1.1 {} Relay\r\n", reply.status);
    for (k, v) in &reply.headers {
        if !k.eq_ignore_ascii_case("content-length") && !k.eq_ignore_ascii_case("connection") {
            out.push_str(&format!("{k}: {v}\r\n"));
        }
    }
    out.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n{}",
        reply.body.len(),
        reply.body
    ));
    stream.write_all(out.as_bytes())?;
    stream.flush()?;
    let _ = stream.shutdown(Shutdown::Both);
    Ok(())
}

fn current_msg(id: i64, method: &str, mut params: Value) -> String {
    params.as_object_mut().unwrap().insert(
        "_meta".into(),
        json!({
            "io.modelcontextprotocol/protocolVersion": REVISION,
            "io.modelcontextprotocol/clientCapabilities": {},
        }),
    );
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

fn call_tool_msg(id: i64, tool: &str, args: Value) -> String {
    current_msg(
        id,
        "tools/call",
        json!({"name": tool, "arguments": {"args": args, "view": "whole"}}),
    )
}

fn mcp_books_run_in(
    home: &Home,
    cwd: Option<&Path>,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
) -> Output {
    let mut cmd = Command::new(program());
    cmd.arg("mcp-books")
        .args(args)
        .env(door::DOOR_VAR, &home.door)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd.spawn().expect("spawn oneiron mcp-books");
    if let Some(bytes) = stdin_bytes {
        child
            .stdin
            .take()
            .expect("stdin pipe")
            .write_all(bytes)
            .expect("write bearer to stdin");
    }
    child.wait_with_output().expect("wait oneiron mcp-books")
}

fn mcp_books_ok_in(
    home: &Home,
    cwd: Option<&Path>,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
) -> Value {
    let out = mcp_books_run_in(home, cwd, args, stdin_bytes);
    assert!(
        out.status.success(),
        "oneiron mcp-books {args:?} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "oneiron mcp-books {args:?} non-JSON stdout ({e}): {}",
            String::from_utf8_lossy(&out.stdout)
        )
    })
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read_http_reply_and_eof(stream: TcpStream) -> io::Result<(HttpReply, bool)> {
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line)?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("bad status: {status_line:?}"),
            )
        })?;
    let mut headers = Vec::new();
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line == "\n" || line.is_empty() {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if let Some((k, v)) = trimmed.split_once(':') {
            let name = k.trim().to_string();
            let val = v.trim().to_string();
            if name.eq_ignore_ascii_case("content-length") {
                content_length = val.parse::<usize>().ok();
            }
            headers.push((name, val));
        }
    }
    let body = match content_length {
        Some(len) => {
            let mut buf = vec![0u8; len];
            reader.read_exact(&mut buf)?;
            String::from_utf8(buf)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?
        }
        None => {
            let mut buf = String::new();
            reader.read_to_string(&mut buf)?;
            buf
        }
    };
    let mut probe = [0u8; 1];
    let eof = matches!(reader.read(&mut probe), Ok(0));
    Ok((
        HttpReply {
            status,
            headers,
            body,
        },
        eof,
    ))
}

fn open_partial_post(addr: SocketAddr) -> TcpStream {
    let mut stream = TcpStream::connect_timeout(&addr, IO_TIMEOUT).expect("connect door");
    stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
    stream.write_all(b"POST /mcp HTTP/1.1\r\n").unwrap();
    stream.flush().unwrap();
    // Give the accept loop (>5ms poll) time to accept and enter read_http_request.
    thread::sleep(Duration::from_millis(80));
    stream
}

fn finish_post(
    mut stream: TcpStream,
    addr: SocketAddr,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> io::Result<HttpReply> {
    let mut wire =
        format!("Host: {addr}\r\nContent-Type: application/json\r\nAccept: application/json\r\n");
    for (k, v) in extra_headers {
        wire.push_str(&format!("{k}: {v}\r\n"));
    }
    wire.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ));
    stream.write_all(wire.as_bytes())?;
    stream.flush()?;
    read_http_reply(stream)
}

fn post_direct(
    addr: SocketAddr,
    bearer: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> io::Result<HttpReply> {
    let host = addr.to_string();
    let auth = format!("Bearer {bearer}");
    let mut headers = vec![
        ("Host", host.as_str()),
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
        ("Authorization", auth.as_str()),
    ];
    headers.extend_from_slice(extra_headers);
    raw_http(addr, "POST", "/mcp", &headers, body)
}

fn configure_issuer(home: &Home, issuer: &str, scope: &str) {
    let out = mcp_books_ok_in(home, None, &["issuer", issuer, "--scope", scope], None);
    assert_eq!(out["issuer"], json!(issuer));
    assert_eq!(out["scope"], json!(scope));
}

fn add_bearer(
    home: &Home,
    issuer: &str,
    subject: &str,
    scope: &str,
    seat: &Seat,
    place: &Value,
    bearer: &str,
) -> Value {
    let folder = seat.folder.to_str().expect("seat folder utf8");
    let place_json = place.to_string();
    let out = mcp_books_ok_in(
        home,
        None,
        &[
            "add",
            "--issuer",
            issuer,
            "--subject",
            subject,
            "--scope",
            scope,
            "--as",
            folder,
            "--place",
            &place_json,
            "--bearer-stdin",
        ],
        Some(bearer.as_bytes()),
    );
    assert!(
        !out.to_string().contains(bearer),
        "mcp-books add output must never contain raw bearer"
    );
    out
}

fn bind_loopback_door(home: &Home) -> SocketAddr {
    let addr = free_loopback_addr();
    home.set_machine("machine.mcp_http_listen", json!({"Text": addr.to_string()}));
    assert_eq!(
        home.ask("status", json!({}))["result"]["mcp_http_door"],
        json!(addr.to_string())
    );
    assert_eq!(
        door::read_mcp_http_door(&home.machine.keys()).expect("mcp-http-door file"),
        addr.to_string()
    );
    addr
}

#[test]
fn with_the_setting_unset_nothing_listens_and_set_the_door_answers_on_that_loopback_address_only() {
    let home = Home::with(&["notes", "talk"]);
    home.never_ask();
    let front = StandInFront::start();

    // Default Setting is empty (not served): nothing published, nothing listens.
    assert_eq!(home.setting("machine.mcp_http_listen"), json!(""));
    assert!(home.ask("status", json!({}))["result"]["mcp_http_door"].is_null());
    assert!(!door::mcp_http_door_in(&home.machine.keys()).exists());

    let chosen = free_loopback_addr();
    assert!(
        TcpStream::connect(chosen).is_err(),
        "nothing may listen before machine.mcp_http_listen is set"
    );

    // Configure books issuer and set the loopback address in machine.mcp_http_listen.
    configure_issuer(&home, front.issuer(), SCOPE_MCP);
    home.set_machine(
        "machine.mcp_http_listen",
        json!({"Text": chosen.to_string()}),
    );
    front.set_door(chosen);

    assert_eq!(
        home.ask("status", json!({}))["result"]["mcp_http_door"],
        json!(chosen.to_string())
    );
    assert_eq!(
        door::read_mcp_http_door(&home.machine.keys()).expect("published mcp-http-door"),
        chosen.to_string()
    );

    // Answers protected-resource metadata and anonymous server/discover on that loopback address.
    let host = chosen.to_string();
    let meta = raw_http(
        chosen,
        "GET",
        "/.well-known/oauth-protected-resource",
        &[("Host", &host)],
        "",
    )
    .expect("metadata GET");
    assert_eq!(meta.status, 200, "{}", meta.body);
    let meta_json = meta.json();
    assert_eq!(meta_json["resource"], json!(format!("http://{chosen}/mcp")));
    assert_eq!(meta_json["authorization_servers"], json!([front.issuer()]));
    assert_eq!(meta_json["scopes_supported"], json!([SCOPE_MCP]));

    let discover = front.post_with_bearer(None, &current_msg(1, "server/discover", json!({})));
    assert_eq!(discover.status, 200, "{}", discover.body);
    assert_eq!(discover.json()["result"]["resultType"], json!("complete"));

    // Other loopback addresses on the same port and other ports on 127.0.0.1 do NOT listen.
    let other_v4 = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2)), chosen.port());
    let v6_same_port = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), chosen.port());
    let other_port = free_loopback_addr();
    assert!(
        TcpStream::connect(other_v4).is_err(),
        "must not listen on other loopback IP {other_v4}"
    );
    assert!(
        TcpStream::connect(v6_same_port).is_err(),
        "must not listen on IPv6 loopback {v6_same_port}"
    );
    assert!(
        TcpStream::connect(other_port).is_err(),
        "must not listen on unrelated port {other_port}"
    );

    // Clearing machine.mcp_http_listen stops serving and unbinds immediately.
    home.owner_at(
        &Value::Null,
        "setting.clear",
        json!({"key": "machine.mcp_http_listen", "place": {"Machine": home.status["machine"]}}),
    );
    assert!(home.ask("status", json!({}))["result"]["mcp_http_door"].is_null());
    assert!(!door::mcp_http_door_in(&home.machine.keys()).exists());
    assert!(
        TcpStream::connect(chosen).is_err(),
        "listener must unbind when machine.mcp_http_listen is cleared"
    );
}

#[test]
fn an_address_that_is_not_loopback_is_refused_and_nothing_binds() {
    let home = Home::with(&[]);
    home.never_ask();
    let machine_place = json!({"Machine": home.status["machine"]});
    let port = free_loopback_addr().port();

    for bad in [
        format!("0.0.0.0:{port}"),
        format!("[::]:{port}"),
        format!("192.0.2.1:{port}"),
        format!("10.0.0.1:{port}"),
        format!("[::ffff:127.0.0.1]:{port}"),
        format!("localhost:{port}"),
        format!("example.com:{port}"),
        "/tmp/oneiron-mcp-http.sock".to_string(),
        format!("http://127.0.0.1:{port}"),
    ] {
        let reply = home.ask(
            "call",
            json!({
                "verb": "setting.set",
                "args": {
                    "key": "machine.mcp_http_listen",
                    "place": machine_place,
                    "value": {"Text": bad},
                }
            }),
        );
        assert_eq!(
            word(&reply),
            "machine.mcp_http_not_loopback",
            "expected loopback refusal for {bad:?}, got {reply}"
        );
        assert_eq!(home.setting("machine.mcp_http_listen"), json!(""));
        assert!(home.ask("status", json!({}))["result"]["mcp_http_door"].is_null());
        assert!(!door::mcp_http_door_in(&home.machine.keys()).exists());
        assert!(
            TcpStream::connect(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)).is_err(),
            "nothing may bind after refusing {bad:?}"
        );
    }

    // Even with Vault-wide `setting.set`, a non-Owner seat cannot change this risky Setting.
    let seat = home.seat("member");
    home.owner(
        "grant.give",
        json!({
            "holder": seat.holder(),
            "role": null,
            "powers": ["setting.set"],
            "reach": "Vault",
            "kind": "Ordinary",
            "line_maxima": {},
            "widens": null,
        }),
    );
    let loopback = format!("127.0.0.1:{port}");
    let refused = home.call_as(
        &seat,
        &Value::Null,
        "setting.set",
        json!({
            "key": "machine.mcp_http_listen",
            "place": machine_place,
            "value": {"Text": loopback},
        }),
    );
    assert_eq!(word(&refused), "setting.risky_needs_owner", "{refused}");
    assert!(home.ask("status", json!({}))["result"]["mcp_http_door"].is_null());
    assert!(TcpStream::connect(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)).is_err());
}

#[test]
fn two_bearers_are_judged_as_their_two_seats_and_a_verb_one_lacks_is_refused_to_it_alone() {
    let home = Home::with(&["notes"]);
    home.never_ask();
    let front = StandInFront::start();

    let reader = home.seat("reader");
    let writer = home.seat("writer");
    home.give(reader.holder(), &["memory.read", "notes.list"]);
    home.give(
        writer.holder(),
        &["memory.read", "notes.list", "notes.create"],
    );

    configure_issuer(&home, front.issuer(), SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);
    front.set_door(door_addr);

    let reader_bearer = front.issue("reader", "front-bearer-reader-111111");
    let writer_bearer = front.issue("writer", "front-bearer-writer-222222");
    let added_reader = add_bearer(
        &home,
        front.issuer(),
        "reader",
        SCOPE_MCP,
        &reader,
        &home.place,
        &reader_bearer,
    );
    let added_writer = add_bearer(
        &home,
        front.issuer(),
        "writer",
        SCOPE_MCP,
        &writer,
        &home.place,
        &writer_bearer,
    );
    assert_eq!(added_reader["revoked"], json!(false));
    assert_eq!(added_writer["revoked"], json!(false));

    let listed = mcp_books_ok_in(&home, None, &["list"], None);
    assert_eq!(listed["entries"].as_array().unwrap().len(), 2);
    assert!(!listed.to_string().contains(&reader_bearer));
    assert!(!listed.to_string().contains(&writer_bearer));

    // Both seats may call `notes.list`.
    for who in ["reader", "writer"] {
        let reply = front.post_as(who, &call_tool_msg(1, "notes_list", json!({})));
        assert_eq!(reply.status, 200, "{who}: {}", reply.body);
        assert_eq!(reply.json()["result"]["isError"], json!(false), "{who}");
    }

    // `notes.create` is refused by the Gate to `reader` alone (`grant.missing_power`).
    let create_args = with(
        &note("observation", "Harbour", "Tide rose at dawn", &[]),
        json!({"source": "Observed"}),
    );
    let reader_denied = front.post_as(
        "reader",
        &call_tool_msg(2, "notes_create", create_args.clone()),
    );
    assert_eq!(reader_denied.status, 200, "{}", reader_denied.body);
    let reader_json = reader_denied.json();
    assert_eq!(
        reader_json["result"]["isError"],
        json!(true),
        "{reader_json}"
    );
    assert!(
        reader_json.to_string().contains("grant.missing_power"),
        "reader must be refused by Gate: {reader_json}"
    );

    // Calling outside the seat's bound place is refused 403 at the HTTP boundary.
    let elsewhere = current_msg(
        3,
        "tools/call",
        json!({
            "name": "notes_create",
            "arguments": {"args": create_args, "place": world(), "view": "whole"},
        }),
    );
    assert_eq!(front.post_as("writer", &elsewhere).status, 403);

    // `writer` succeeds at its own bound place, and the vault records `writer.id` as the author.
    let writer_done = front.post_as("writer", &call_tool_msg(4, "notes_create", create_args));
    assert_eq!(writer_done.status, 200, "{}", writer_done.body);
    let writer_json = writer_done.json();
    assert_eq!(
        writer_json["result"]["isError"],
        json!(false),
        "{writer_json}"
    );

    let reader_sees = front.post_as("reader", &call_tool_msg(5, "notes_list", json!({})));
    assert_eq!(reader_sees.status, 200, "{}", reader_sees.body);
    let notes = reader_sees.json()["result"]["structuredContent"]["output"].take();
    let notes = notes.as_array().expect("notes array");
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0]["writer"], writer.id, "must act as writer seat");
    assert_eq!(notes[0]["title"], json!("Harbour"));
}

#[test]
fn a_revoked_bearer_is_refused_from_its_next_request_and_the_other_still_works() {
    let home = Home::with(&["notes"]);
    home.never_ask();
    let front = StandInFront::start();

    let alice = home.seat("alice");
    let bob = home.seat("bob");
    home.give(alice.holder(), &["memory.read", "notes.list"]);
    home.give(bob.holder(), &["memory.read", "notes.list"]);

    configure_issuer(&home, front.issuer(), SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);
    front.set_door(door_addr);

    let alice_bearer = front.issue("alice", "front-bearer-alice-revoke-1");
    let bob_bearer = front.issue("bob", "front-bearer-bob-stays-live-2");
    let alice_entry = add_bearer(
        &home,
        front.issuer(),
        "alice",
        SCOPE_MCP,
        &alice,
        &home.place,
        &alice_bearer,
    );
    add_bearer(
        &home,
        front.issuer(),
        "bob",
        SCOPE_MCP,
        &bob,
        &home.place,
        &bob_bearer,
    );

    // Both work before revocation.
    for who in ["alice", "bob"] {
        let reply = front.post_as(who, &call_tool_msg(1, "notes_list", json!({})));
        assert_eq!(reply.status, 200, "{who}: {}", reply.body);
        assert_eq!(reply.json()["result"]["isError"], json!(false));
    }

    // Revoke Alice via the Owner CLI (no restart of `oneiron`).
    let alice_digest = text(&alice_entry["digest"]);
    let revoked = mcp_books_ok_in(&home, None, &["revoke", "--digest", alice_digest], None);
    assert_eq!(revoked["count"], json!(1));
    assert_eq!(revoked["revoked"], json!([alice_digest]));

    // On the VERY NEXT request, Alice is refused 401 invalid_token and Bob still works.
    let alice_after = front.post_as("alice", &call_tool_msg(2, "notes_list", json!({})));
    assert_eq!(alice_after.status, 401, "{}", alice_after.body);
    let www = alice_after
        .header("www-authenticate")
        .expect("WWW-Authenticate on 401");
    assert!(www.contains("error=\"invalid_token\""), "{www}");

    let bob_after = front.post_as("bob", &call_tool_msg(3, "notes_list", json!({})));
    assert_eq!(bob_after.status, 200, "{}", bob_after.body);
    assert_eq!(bob_after.json()["result"]["isError"], json!(false));

    // Revoke Bob by bearer on stdin; Bob's very next request is refused 401 too.
    let bob_revoked = mcp_books_ok_in(
        &home,
        None,
        &["revoke", "--bearer-stdin"],
        Some(bob_bearer.as_bytes()),
    );
    assert_eq!(bob_revoked["count"], json!(1));
    let bob_gone = front.post_as("bob", &call_tool_msg(4, "notes_list", json!({})));
    assert_eq!(bob_gone.status, 401, "{}", bob_gone.body);
}

#[test]
fn unknown_and_wrongly_scoped_bearers_are_refused_as_the_landed_access_rule_states() {
    let home = Home::with(&["notes"]);
    home.never_ask();
    let front = StandInFront::start();

    let alice = home.seat("alice");
    let narrow = home.seat("narrow");
    home.give(alice.holder(), &["memory.read", "notes.list"]);
    home.give(narrow.holder(), &["memory.read", "notes.list"]);

    configure_issuer(&home, front.issuer(), SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);
    front.set_door(door_addr);
    let expected_meta = format!("http://{door_addr}/.well-known/oauth-protected-resource");

    let good_bearer = front.issue("alice", "front-bearer-good-scope-mcp");
    let wrong_scope_bearer = front.issue("narrow", "front-bearer-wrong-scope-read");
    let other_issuer_bearer = "front-bearer-other-issuer-999";

    add_bearer(
        &home,
        front.issuer(),
        "alice",
        SCOPE_MCP,
        &alice,
        &home.place,
        &good_bearer,
    );
    add_bearer(
        &home,
        front.issuer(),
        "narrow",
        "read-only",
        &narrow,
        &home.place,
        &wrong_scope_bearer,
    );
    add_bearer(
        &home,
        "https://other-issuer.example.test",
        "stranger",
        SCOPE_MCP,
        &narrow,
        &home.place,
        other_issuer_bearer,
    );

    let list_req = current_msg(1, "tools/list", json!({}));

    // 1. Missing bearer -> 401 with resource_metadata challenge and no invalid_token error.
    let no_auth = front.post_with_bearer(None, &list_req);
    assert_eq!(no_auth.status, 401, "{}", no_auth.body);
    let www_no_auth = no_auth
        .header("www-authenticate")
        .expect("WWW-Authenticate");
    assert!(
        www_no_auth.contains(&format!("resource_metadata=\"{expected_meta}\"")),
        "{www_no_auth}"
    );
    assert!(!www_no_auth.contains("invalid_token"), "{www_no_auth}");

    // 2. Unknown bearer -> 401 with error="invalid_token".
    let unknown = front.post_with_bearer(Some("totally-unknown-bearer-xyz"), &list_req);
    assert_eq!(unknown.status, 401, "{}", unknown.body);
    let www_unknown = unknown
        .header("www-authenticate")
        .expect("WWW-Authenticate");
    assert!(
        www_unknown.contains("error=\"invalid_token\""),
        "{www_unknown}"
    );
    assert!(
        www_unknown.contains(&format!("resource_metadata=\"{expected_meta}\"")),
        "{www_unknown}"
    );

    // 3. Bearer registered under a different issuer -> 401 with error="invalid_token".
    let other_iss = front.post_with_bearer(Some(other_issuer_bearer), &list_req);
    assert_eq!(other_iss.status, 401, "{}", other_iss.body);
    let www_other = other_iss
        .header("www-authenticate")
        .expect("WWW-Authenticate");
    assert!(www_other.contains("error=\"invalid_token\""), "{www_other}");

    // 4. Wrongly scoped bearer -> 403 with error="insufficient_scope" and required scope.
    let bad_scope = front.post_as("narrow", &list_req);
    assert_eq!(bad_scope.status, 403, "{}", bad_scope.body);
    let www_scope = bad_scope
        .header("www-authenticate")
        .expect("WWW-Authenticate on 403");
    assert!(
        www_scope.contains("error=\"insufficient_scope\""),
        "{www_scope}"
    );
    assert!(
        www_scope.contains(&format!("scope=\"{SCOPE_MCP}\"")),
        "{www_scope}"
    );
    assert!(
        www_scope.contains(&format!("resource_metadata=\"{expected_meta}\"")),
        "{www_scope}"
    );

    // 5. Valid bearer with matching issuer and scope -> 200.
    let ok = front.post_as("alice", &list_req);
    assert_eq!(ok.status, 200, "{}", ok.body);
    assert!(ok.json()["result"]["tools"].is_array());
}

#[test]
fn the_books_file_holds_no_bearer_only_digests() {
    let home = Home::with(&["notes"]);
    home.never_ask();
    let front = StandInFront::start();

    let one = home.seat("one");
    let two = home.seat("two");
    home.give(one.holder(), &["memory.read", "notes.list"]);
    home.give(two.holder(), &["memory.read", "notes.list"]);

    configure_issuer(&home, front.issuer(), SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);
    front.set_door(door_addr);

    let bearer_one = front.issue("one", "secret-resident-bearer-one-91c7e4f2");
    let bearer_two = front.issue("two", "secret-resident-bearer-two-38a5d0b6");
    let digest_one = BearerDigest::for_bearer(front.issuer(), &bearer_one).to_hex();
    let digest_two = BearerDigest::for_bearer(front.issuer(), &bearer_two).to_hex();

    add_bearer(
        &home,
        front.issuer(),
        "one",
        SCOPE_MCP,
        &one,
        &home.place,
        &bearer_one,
    );
    add_bearer(
        &home,
        front.issuer(),
        "two",
        SCOPE_MCP,
        &two,
        &home.place,
        &bearer_two,
    );

    // Confirm both bearers authenticate live before inspecting the books file.
    for who in ["one", "two"] {
        let reply = front.post_as(who, &call_tool_msg(1, "notes_list", json!({})));
        assert_eq!(reply.status, 200, "{who}: {}", reply.body);
    }

    let books_path = door::mcp_books_in(&home.machine.keys());
    let mode = fs::metadata(&books_path)
        .expect("books file exists")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "books file must be owner-only 0600");

    let raw = fs::read(&books_path).expect("read books file");
    assert!(
        !raw.windows(bearer_one.len())
            .any(|window| window == bearer_one.as_bytes()),
        "books file must hold no bytes of bearer_one"
    );
    assert!(
        !raw.windows(bearer_two.len())
            .any(|window| window == bearer_two.as_bytes()),
        "books file must hold no bytes of bearer_two"
    );
    let as_text = String::from_utf8(raw).expect("books file is UTF-8");
    assert!(!as_text.contains("91c7e4f2"), "no bearer suffix in books");
    assert!(!as_text.contains("38a5d0b6"), "no bearer suffix in books");
    assert!(as_text.contains(&digest_one), "digest_one must be stored");
    assert!(as_text.contains(&digest_two), "digest_two must be stored");

    let listed = mcp_books_ok_in(&home, None, &["list"], None);
    let listed_text = listed.to_string();
    assert!(!listed_text.contains(&bearer_one));
    assert!(!listed_text.contains(&bearer_two));
    assert!(listed_text.contains(&digest_one));
    assert!(listed_text.contains(&digest_two));

    // Even after a revoke, still no raw bearer bytes in the file.
    mcp_books_ok_in(&home, None, &["revoke", "--digest", &digest_one], None);
    let raw_after = fs::read(&books_path).expect("read books after revoke");
    assert!(
        !raw_after
            .windows(bearer_one.len())
            .any(|window| window == bearer_one.as_bytes())
    );
    assert!(
        !raw_after
            .windows(bearer_two.len())
            .any(|window| window == bearer_two.as_bytes())
    );
}

#[test]
fn an_outside_resident_reads_its_task_by_name_writes_its_result_and_the_giver_is_woken_once() {
    let home = Home::with(&["notes", "talk", "tasks"]);
    home.never_ask();
    let front = StandInFront::start();

    let giver = home.seat("giver");
    let resident = home.seat("outside-resident");
    home.member(&giver);
    home.give(giver.holder(), &["talk.wake.read", "talk.wake.take"]);
    home.give(
        resident.holder(),
        &[
            "memory.read",
            "tasks.list",
            "tasks.get",
            "tasks.brief",
            "tasks.take",
            "tasks.finish",
            "talk.read.room",
            "talk.turn.post",
        ],
    );
    let room = home.room(&[&giver, &resident]);

    // Before the resident acts, nothing is due for the giver.
    let wake_args = json!({"room": room, "lead": giver.id});
    let before_wake = home.by(&giver, "talk.wake.read", wake_args.clone());
    assert_eq!(before_wake["line"], json!("nothing due"), "{before_wake}");
    assert_eq!(before_wake["takes"], json!(0));

    // The giver creates a task given to the outside resident by name, with its brief.
    let brief = json!({
        "objective": "Verify the harbour beacon schedule",
        "intent": "Confirm high-water timing before departure",
        "limits": ["Read-only inspection"],
        "read_first": [],
        "done_means": ["Report exact beacon hours"],
        "ask_when": [],
    });
    let create_args = with(
        &task("Check harbour beacons"),
        json!({
            "assignee": resident.id,
            "open_to_take": false,
            "brief": brief,
        }),
    );
    let task_id = home.by(&giver, "tasks.create", create_args)["task"].take();

    // Serve the MCP HTTP door on loopback and enrol the outside resident's bearer in the books.
    configure_issuer(&home, front.issuer(), SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);
    front.set_door(door_addr);

    let resident_bearer = front.issue("outside-resident", "front-bearer-outside-resident-77");
    add_bearer(
        &home,
        front.issuer(),
        "outside-resident",
        SCOPE_MCP,
        &resident,
        &home.place,
        &resident_bearer,
    );

    // Helper: invoke one MCP tool through the stand-in front and return its structured output.
    let mut next_id = 1i64;
    let mut call_as_resident = |tool: &str, args: Value| -> Value {
        let id = next_id;
        next_id += 1;
        let reply = front.post_as("outside-resident", &call_tool_msg(id, tool, args));
        assert_eq!(reply.status, 200, "{tool}: {}", reply.body);
        let body = reply.json();
        assert_eq!(body["result"]["isError"], json!(false), "{tool}: {body}");
        let payload = if let Some(structured) = body["result"].get("structuredContent") {
            structured.clone()
        } else {
            let (mut cursor, mut joined) = page(&body["result"]);
            while let Some(next_cursor) = cursor {
                let more_id = next_id;
                next_id += 1;
                let more_req = current_msg(
                    more_id,
                    "tools/call",
                    json!({"name": "reply_more", "arguments": {"cursor": next_cursor}}),
                );
                let more_reply = front.post_as("outside-resident", &more_req);
                assert_eq!(more_reply.status, 200, "reply_more: {}", more_reply.body);
                let more_body = more_reply.json();
                assert_eq!(
                    more_body["result"]["isError"],
                    json!(false),
                    "reply_more: {more_body}"
                );
                let (next, part) = page(&more_body["result"]);
                joined.push_str(&part);
                cursor = next;
            }
            serde_json::from_str(&joined)
                .unwrap_or_else(|e| panic!("{tool}: joined reply not JSON ({e}): {joined}"))
        };
        payload["output"].clone()
    };

    // 1. Outside resident finds the task given to it by name.
    let listed = call_as_resident(
        "tasks_list",
        json!({
            "asked": resident.id,
            "origin": null,
            "role": null,
            "live_only": true,
            "count": 10,
        }),
    );
    let items = listed["tasks"].as_array().expect("tasks list");
    assert_eq!(items.len(), 1, "{listed}");
    assert_eq!(items[0][1]["task"], task_id);
    assert_eq!(items[0][1]["assignee"], resident.id);
    assert_eq!(items[0][1]["line"], json!("Check harbour beacons"));

    // 2. Outside resident reads the task and its brief.
    let seen = call_as_resident("tasks_get", json!({"task": task_id}));
    assert_eq!(seen["task"], task_id);
    assert_eq!(seen["assignee"], resident.id);
    assert_eq!(
        seen["brief"]["objective"],
        json!("Verify the harbour beacon schedule")
    );
    let seen_brief = call_as_resident("tasks_brief", json!({"task": task_id, "revision": 0}));
    assert_eq!(
        seen_brief["brief"]["done_means"],
        json!(["Report exact beacon hours"])
    );

    // 3. Outside resident takes the task, writes its result, and reports completion to the giver's room.
    let taken = call_as_resident("tasks_take", json!({"task": task_id}));
    let attempt = taken["attempt"].clone();
    assert!(attempt.is_string(), "{taken}");

    let result_text = "Harbour beacons confirmed: lights at 06:00 and 18:00.";
    let finished = call_as_resident(
        "tasks_finish",
        json!({
            "task": task_id,
            "attempt": attempt,
            "result": result_text,
            "behind": null,
            "judged": null,
        }),
    );
    assert_eq!(finished["state"], json!("Done"), "{finished}");

    let report_post = json!({
        "placing": {
            "room": room,
            "thread": null,
            "head": null,
            "answers": null,
            "addressed": [{"Person": giver.id}],
            "once_for": null,
            "continues": null,
            "regenerates": null,
            "started_session": null,
        },
        "parts": [{"text": format!("Finished task {}: {result_text}", text(&task_id)), "quote": null}],
        "end": "Complete",
    });
    let posted = call_as_resident("talk_turn_post", report_post);
    assert!(posted["turn"].is_string(), "{posted}");

    // 4. The giver reads the completed task result written under the resident's own identity.
    let after_task = home.by(&giver, "tasks.get", json!({"task": task_id}));
    assert_eq!(after_task["state"], json!("Done"), "{after_task}");
    assert_eq!(after_task["result"]["text"], json!(result_text));
    assert_eq!(after_task["result"]["by"], resident.id);

    // 5. The giver is woken once, and a second read/take finds nothing more due.
    let due = home.by(&giver, "talk.wake.read", wake_args.clone());
    assert!(
        text(&due["line"]).starts_with("due now:"),
        "expected giver wake due now: {due}"
    );
    let first_take = home.by(&giver, "talk.wake.take", wake_args.clone());
    assert_eq!(first_take["taken"], json!(true), "{first_take}");
    assert_eq!(first_take["takes"], json!(1), "{first_take}");

    let after_take = home.by(&giver, "talk.wake.read", wake_args.clone());
    assert_eq!(after_take["line"], json!("nothing due"), "{after_take}");
    assert_eq!(after_take["takes"], json!(1), "{after_take}");
    let second_take = home.by(&giver, "talk.wake.take", wake_args);
    assert_eq!(second_take["taken"], json!(false), "{second_take}");
    assert_eq!(second_take["takes"], json!(1), "{second_take}");
}

#[test]
fn a_key_folder_given_by_a_relative_path_serves_from_any_working_directory() {
    let home = Home::with(&["notes"]);
    home.never_ask();
    let front = StandInFront::start();

    let intended = home.seat("intended");
    home.give(
        intended.holder(),
        &["memory.read", "notes.list", "notes.create"],
    );

    configure_issuer(&home, front.issuer(), SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);
    front.set_door(door_addr);

    let seat_parent = intended.folder.parent().expect("seat parent dir");
    let seat_name = intended
        .folder
        .file_name()
        .and_then(|n| n.to_str())
        .expect("seat folder name");
    let cli_cwd = seat_parent.join("cli-relative-cwd");
    fs::create_dir_all(&cli_cwd).expect("create CLI cwd");
    let rel_arg = format!("../{seat_name}");

    let bearer = front.issue("intended", "front-bearer-relative-path-101");
    let place_json = home.place.to_string();
    let added = mcp_books_ok_in(
        &home,
        Some(&cli_cwd),
        &[
            "add",
            "--issuer",
            front.issuer(),
            "--subject",
            "intended",
            "--scope",
            SCOPE_MCP,
            "--as",
            &rel_arg,
            "--place",
            &place_json,
            "--bearer-stdin",
        ],
        Some(bearer.as_bytes()),
    );

    let canonical = fs::canonicalize(&intended.folder).expect("canonical seat folder");
    assert_eq!(added["key_folder"], json!(canonical.to_str().unwrap()));

    let books_path = door::mcp_books_in(&home.machine.keys());
    let loaded = Books::load(&books_path).expect("books load");
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].key_folder, canonical);
    assert!(loaded.entries[0].key_folder.is_absolute());

    // The serving process runs in a different working directory than `cli_cwd` and must still
    // open `intended`'s canonical key folder (never 403, never a different seat).
    let create_args = with(
        &note(
            "observation",
            "RelativePath",
            "Served from canonical path",
            &[],
        ),
        json!({"source": "Observed"}),
    );
    let created = front.post_as("intended", &call_tool_msg(1, "notes_create", create_args));
    assert_eq!(created.status, 200, "{}", created.body);
    assert_eq!(created.json()["result"]["isError"], json!(false));

    let listed = front.post_as("intended", &call_tool_msg(2, "notes_list", json!({})));
    assert_eq!(listed.status, 200, "{}", listed.body);
    let notes = listed.json()["result"]["structuredContent"]["output"].take();
    let notes = notes.as_array().expect("notes array");
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0]["writer"], intended.id);
    assert_eq!(notes[0]["title"], json!("RelativePath"));

    // A relative path written into the books file before this row must be refused by name at load
    // and never resolved against the serving process's working directory.
    let mut tampered: Value =
        serde_json::from_str(&fs::read_to_string(&books_path).unwrap()).unwrap();
    tampered["entries"][0]["key_folder"] = json!("legacy-relative/seat");
    fs::write(&books_path, serde_json::to_vec_pretty(&tampered).unwrap()).unwrap();

    let load_err = Books::load(&books_path).expect_err("relative key_folder must be refused");
    assert!(
        load_err.to_string().contains("legacy-relative/seat"),
        "load error must name the refused relative path: {load_err}"
    );
    let list_out = mcp_books_run_in(&home, None, &["list"], None);
    assert!(!list_out.status.success());
    assert!(
        String::from_utf8_lossy(&list_out.stderr).contains("legacy-relative/seat"),
        "CLI stderr must name the refused relative path: {}",
        String::from_utf8_lossy(&list_out.stderr)
    );
    let refused = front.post_as("intended", &call_tool_msg(3, "notes_list", json!({})));
    assert_eq!(refused.status, 500, "{}", refused.body);
}

#[test]
fn two_spellings_of_one_key_folder_are_one_seat() {
    let home = Home::with(&["notes"]);
    home.never_ask();
    let front = StandInFront::start();

    let alice = home.seat("alice");
    let other = home.seat("other");
    home.give(alice.holder(), &["memory.read", "notes.list"]);
    home.give(other.holder(), &["memory.read", "notes.list"]);

    configure_issuer(&home, front.issuer(), SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);
    front.set_door(door_addr);

    let seat_parent = alice.folder.parent().expect("alice parent dir");
    let seat_name = alice
        .folder
        .file_name()
        .and_then(|n| n.to_str())
        .expect("alice folder name");
    let rel_spelling = format!("./{seat_name}");
    let link_spelling = home.machine.folder().join("alice-key-symlink");
    symlink(&alice.folder, &link_spelling).expect("create symlink to alice key folder");
    let detour = seat_parent.join("detour");
    fs::create_dir_all(&detour).expect("create detour dir");
    let dotdot_spelling = detour.join("..").join(seat_name);

    let b1 = front.issue("alice-1", "front-bearer-alice-spelling-1");
    let b2 = front.issue("alice-2", "front-bearer-alice-spelling-2");
    let b3 = front.issue("alice-3", "front-bearer-alice-spelling-3");
    let place_json = home.place.to_string();

    let e1 = mcp_books_ok_in(
        &home,
        Some(seat_parent),
        &[
            "add",
            "--issuer",
            front.issuer(),
            "--subject",
            "alice",
            "--scope",
            SCOPE_MCP,
            "--as",
            &rel_spelling,
            "--place",
            &place_json,
            "--bearer-stdin",
        ],
        Some(b1.as_bytes()),
    );
    let e2 = mcp_books_ok_in(
        &home,
        None,
        &[
            "add",
            "--issuer",
            front.issuer(),
            "--subject",
            "alice",
            "--scope",
            SCOPE_MCP,
            "--as",
            link_spelling.to_str().unwrap(),
            "--place",
            &place_json,
            "--bearer-stdin",
        ],
        Some(b2.as_bytes()),
    );
    let e3 = mcp_books_ok_in(
        &home,
        None,
        &[
            "add",
            "--issuer",
            front.issuer(),
            "--subject",
            "alice",
            "--scope",
            SCOPE_MCP,
            "--as",
            dotdot_spelling.to_str().unwrap(),
            "--place",
            &place_json,
            "--bearer-stdin",
        ],
        Some(b3.as_bytes()),
    );

    let canonical = fs::canonicalize(&alice.folder).expect("canonical alice folder");
    let canonical_str = canonical.to_str().unwrap();
    assert_eq!(e1["key_folder"], json!(canonical_str));
    assert_eq!(e2["key_folder"], json!(canonical_str));
    assert_eq!(e3["key_folder"], json!(canonical_str));

    for who in ["alice-1", "alice-2", "alice-3"] {
        let reply = front.post_as(who, &call_tool_msg(1, "notes_list", json!({})));
        assert_eq!(reply.status, 200, "{who}: {}", reply.body);
        assert_eq!(reply.json()["result"]["isError"], json!(false), "{who}");
    }

    // A genuinely different key folder for the same (issuer, subject, scope) is still refused.
    let conflict = mcp_books_run_in(
        &home,
        None,
        &[
            "add",
            "--issuer",
            front.issuer(),
            "--subject",
            "alice",
            "--scope",
            SCOPE_MCP,
            "--as",
            other.folder.to_str().unwrap(),
            "--place",
            &place_json,
            "--bearer-stdin",
        ],
        Some(b"front-bearer-alice-conflict-4"),
    );
    assert!(
        !conflict.status.success(),
        "different seat folder for same (issuer, subject, scope) must be refused"
    );

    // Even when two distinct absolute spellings already sit in the books file on disk, Books::load
    // and the live door treat them as one seat.
    let books_path = door::mcp_books_in(&home.machine.keys());
    let mut on_disk: Value =
        serde_json::from_str(&fs::read_to_string(&books_path).unwrap()).unwrap();
    on_disk["entries"][1]["key_folder"] = json!(link_spelling.to_str().unwrap());
    fs::write(&books_path, serde_json::to_vec_pretty(&on_disk).unwrap()).unwrap();
    Books::load(&books_path).expect("two absolute spellings of one folder must validate");
    for who in ["alice-1", "alice-2"] {
        let reply = front.post_as(who, &call_tool_msg(2, "notes_list", json!({})));
        assert_eq!(reply.status, 200, "{who}: {}", reply.body);
        assert_eq!(reply.json()["result"]["isError"], json!(false), "{who}");
    }
}

#[test]
fn a_bearer_that_expires_while_its_request_is_unread_is_refused() {
    let home = Home::with(&["notes"]);
    home.never_ask();

    let alice = home.seat("alice");
    home.give(alice.holder(), &["memory.read", "notes.list"]);

    let issuer = "https://issuer.example.test";
    configure_issuer(&home, issuer, SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);

    let bearer = "bearer-expires-while-unread-303";
    let place_json = home.place.to_string();
    let folder = alice.folder.to_str().expect("alice folder utf8");
    let expires_at = now_unix_secs() + 2;
    let exp_str = expires_at.to_string();
    mcp_books_ok_in(
        &home,
        None,
        &[
            "add",
            "--issuer",
            issuer,
            "--subject",
            "alice",
            "--scope",
            SCOPE_MCP,
            "--as",
            folder,
            "--place",
            &place_json,
            "--expires-at",
            &exp_str,
            "--bearer-stdin",
        ],
        Some(bearer.as_bytes()),
    );

    // Connect while the bearer is still live and hold the request unread until expiry.
    let stream = open_partial_post(door_addr);
    assert!(
        now_unix_secs() < expires_at,
        "bearer must still be unexpired when the TCP connection was accepted"
    );
    while now_unix_secs() < expires_at {
        thread::sleep(Duration::from_millis(50));
    }

    let auth = format!("Bearer {bearer}");
    let reply = finish_post(
        stream,
        door_addr,
        &[("Authorization", &auth)],
        &call_tool_msg(1, "notes_list", json!({})),
    )
    .expect("door replied after expiry");
    assert_eq!(reply.status, 401, "{}", reply.body);
    let www = reply
        .header("www-authenticate")
        .expect("WWW-Authenticate on 401");
    assert!(www.contains("error=\"invalid_token\""), "{www}");
}

#[test]
fn a_scope_narrowed_while_a_request_is_unread_is_judged_by_the_narrower_scope() {
    let home = Home::with(&["notes"]);
    home.never_ask();

    let alice = home.seat("alice");
    home.give(alice.holder(), &["memory.read", "notes.list"]);

    let issuer = "https://issuer.example.test";
    configure_issuer(&home, issuer, SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);

    let bearer = "bearer-scope-narrowed-404";
    add_bearer(
        &home,
        issuer,
        "alice",
        SCOPE_MCP,
        &alice,
        &home.place,
        bearer,
    );

    // Works before narrowing.
    let before = post_direct(
        door_addr,
        bearer,
        &[],
        &call_tool_msg(1, "notes_list", json!({})),
    )
    .expect("before narrow");
    assert_eq!(before.status, 200, "{}", before.body);

    // Connect and hold the request unread while narrowing the required scope in books.
    let stream = open_partial_post(door_addr);
    configure_issuer(&home, issuer, "mcp:strict");

    let auth = format!("Bearer {bearer}");
    let after = finish_post(
        stream,
        door_addr,
        &[("Authorization", &auth)],
        &call_tool_msg(2, "notes_list", json!({})),
    )
    .expect("door replied after narrowing");
    assert_eq!(after.status, 403, "{}", after.body);
    let www = after
        .header("www-authenticate")
        .expect("WWW-Authenticate on 403");
    assert!(www.contains("error=\"insufficient_scope\""), "{www}");
    assert!(www.contains("scope=\"mcp:strict\""), "{www}");

    let books = Books::load(&door::mcp_books_in(&home.machine.keys())).expect("books reload");
    assert!(
        books
            .resolve_seat_entry(issuer, "alice", SCOPE_MCP)
            .is_none(),
        "resolve_seat_entry must reject a seat whose scope no longer matches books.scope"
    );
}

#[test]
fn an_origin_cleared_while_a_request_is_unread_is_refused() {
    let home = Home::with(&["notes"]);
    home.never_ask();

    let alice = home.seat("alice");
    home.give(alice.holder(), &["memory.read", "notes.list"]);

    let issuer = "https://issuer.example.test";
    let origin = "https://browser.example.test";
    mcp_books_ok_in(
        &home,
        None,
        &["issuer", issuer, "--scope", SCOPE_MCP, "--origin", origin],
        None,
    );
    let door_addr = bind_loopback_door(&home);

    let bearer = "bearer-origin-cleared-505";
    add_bearer(
        &home,
        issuer,
        "alice",
        SCOPE_MCP,
        &alice,
        &home.place,
        bearer,
    );

    // Allowed before clearing origins.
    let before = post_direct(
        door_addr,
        bearer,
        &[("Origin", origin)],
        &call_tool_msg(1, "notes_list", json!({})),
    )
    .expect("before clear origins");
    assert_eq!(before.status, 200, "{}", before.body);

    // Connect and hold the request unread while clearing origins in books.
    let stream = open_partial_post(door_addr);
    mcp_books_ok_in(&home, None, &["issuer", issuer, "--clear-origins"], None);

    let auth = format!("Bearer {bearer}");
    let after = finish_post(
        stream,
        door_addr,
        &[("Origin", origin), ("Authorization", &auth)],
        &call_tool_msg(2, "notes_list", json!({})),
    )
    .expect("door replied after clearing origins");
    assert_eq!(after.status, 403, "{}", after.body);
    assert_eq!(after.json()["error"], json!("forbidden_origin"));
}

#[test]
fn a_request_not_read_within_its_bound_is_dropped() {
    let home = Home::with(&["notes", "talk"]);
    home.never_ask();

    let issuer = "https://issuer.example.test";
    configure_issuer(&home, issuer, SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);

    let orig_snapshot = home.owner("setting.read", json!("talk.lead.defaults"));
    assert_eq!(
        Limits::from_lead_defaults(&orig_snapshot).unwrap().io_ms(),
        None,
        "mcp.http_io_ms starts unset"
    );

    // 1. With mcp.http_io_ms unset, both an idle connection and a partial-header connection are
    //    dropped within DEFAULT_HTTP_IO_TIMEOUT.
    let idle = thread::spawn(move || {
        let started = Instant::now();
        let stream = TcpStream::connect_timeout(&door_addr, IO_TIMEOUT).expect("connect idle");
        stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        let (reply, eof) = read_http_reply_and_eof(stream).expect("idle timeout reply");
        (reply, eof, started.elapsed())
    });
    let partial = thread::spawn(move || {
        let started = Instant::now();
        let mut stream =
            TcpStream::connect_timeout(&door_addr, IO_TIMEOUT).expect("connect partial");
        stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        stream.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
        stream
            .write_all(b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1")
            .unwrap();
        stream.flush().unwrap();
        let (reply, eof) = read_http_reply_and_eof(stream).expect("partial timeout reply");
        (reply, eof, started.elapsed())
    });

    for (label, handle) in [("idle", idle), ("partial", partial)] {
        let (reply, eof, elapsed) = handle.join().expect("timeout thread");
        assert_eq!(reply.status, 408, "{label}: {}", reply.body);
        assert_eq!(reply.json()["error"], json!("request_timeout"), "{label}");
        assert!(eof, "{label}: connection must close after timeout");
        assert!(
            elapsed >= DEFAULT_HTTP_IO_TIMEOUT.saturating_sub(Duration::from_millis(500)),
            "{label}: dropped too early ({elapsed:?})"
        );
        assert!(
            elapsed < DEFAULT_HTTP_IO_TIMEOUT + Duration::from_secs(5),
            "{label}: default bound did not drop promptly ({elapsed:?})"
        );
    }

    // 2. When the Owner sets a tighter mcp.http_io_ms, that bound governs immediately.
    let mut overridden = orig_snapshot["value"].clone();
    overridden["Map"]["mcp"]["Map"]["http_io_ms"] = json!({"Int": 200});
    home.set("talk.lead.defaults", overridden);

    let started = Instant::now();
    let mut stream = TcpStream::connect_timeout(&door_addr, IO_TIMEOUT).expect("connect tight");
    stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
    stream.write_all(b"POST /mcp HTTP/1.1\r\n").unwrap();
    stream.flush().unwrap();
    let (tight_reply, tight_eof) = read_http_reply_and_eof(stream).expect("tight timeout reply");
    let tight_elapsed = started.elapsed();
    assert_eq!(tight_reply.status, 408, "{}", tight_reply.body);
    assert!(tight_eof);
    assert!(
        tight_elapsed < Duration::from_secs(2),
        "owner override http_io_ms=200 must apply, took {tight_elapsed:?}"
    );
}

#[test]
fn two_requests_of_one_seat_at_once_keep_both_cursors() {
    let home = Home::with(&["notes"]);
    home.never_ask();

    let alice = home.seat("alice");
    home.give(alice.holder(), &["memory.read", "notes.brief.view"]);

    let issuer = "https://issuer.example.test";
    configure_issuer(&home, issuer, SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);

    let bearer = "bearer-concurrent-paging-707";
    add_bearer(
        &home,
        issuer,
        "alice",
        SCOPE_MCP,
        &alice,
        &home.place,
        bearer,
    );

    // Create 4 distinct large notes (> DEFAULT_BUDGET = 8_000 bytes, <= HELD_REPLIES = 8) so
    // each `notes_brief_view` call paginates and places its tail marker past page 1.
    const COUNT: usize = 4;
    let mut note_ids = Vec::with_capacity(COUNT);
    for i in 0..COUNT {
        let body = format!("HEAD-{i}-{}-TAIL-{i}", "p".repeat(11_500));
        let created = home.note("observation", &format!("Paged-{i}"), &body, &[]);
        note_ids.push(created["note"].clone());
    }

    // Open all connections first and release all requests simultaneously so they overlap on the
    // server's per-connection threads for the same seat.
    let streams: Vec<TcpStream> = (0..COUNT)
        .map(|_| {
            let s = TcpStream::connect_timeout(&door_addr, IO_TIMEOUT).expect("connect");
            s.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
            s.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
            s
        })
        .collect();
    thread::sleep(Duration::from_millis(30));

    let barrier = Arc::new(Barrier::new(COUNT));
    let mut handles = Vec::with_capacity(COUNT);
    for (i, mut stream) in streams.into_iter().enumerate() {
        let barrier = Arc::clone(&barrier);
        let note_id = note_ids[i].clone();
        handles.push(thread::spawn(move || {
            let body = call_tool_msg(i as i64 + 1, "notes_brief_view", json!({"note": note_id}));
            let wire = format!(
                "POST /mcp HTTP/1.1\r\nHost: {door_addr}\r\nContent-Type: application/json\r\nAccept: application/json\r\nAuthorization: Bearer {bearer}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            barrier.wait();
            stream.write_all(wire.as_bytes()).expect("write request");
            stream.flush().expect("flush request");
            let reply = read_http_reply(stream).expect("read page 1 reply");
            assert_eq!(reply.status, 200, "req {i}: {}", reply.body);
            let json_body = reply.json();
            assert_eq!(
                json_body["result"]["isError"],
                json!(false),
                "req {i}: {json_body}"
            );
            let (cursor, first_part) = page(&json_body["result"]);
            let cursor = cursor.unwrap_or_else(|| panic!("req {i} must paginate: {json_body}"));
            (i, cursor, first_part)
        }));
    }

    let first_pages: Vec<(usize, String, String)> = handles
        .into_iter()
        .map(|h| h.join().expect("concurrent worker"))
        .collect();
    let unique_cursors: BTreeSet<&str> = first_pages.iter().map(|(_, c, _)| c.as_str()).collect();
    assert_eq!(
        unique_cursors.len(),
        COUNT,
        "every overlapping request must get its own distinct cursor: {first_pages:?}"
    );

    // Every cursor saved by the overlapping requests must remain readable via `reply_more` after
    // all initial requests have finished.
    let mut next_id = 100i64;
    for (i, first_cursor, mut joined) in first_pages {
        let mut cursor = Some(first_cursor);
        while let Some(handle) = cursor {
            let req = current_msg(
                next_id,
                "tools/call",
                json!({"name": "reply_more", "arguments": {"cursor": handle}}),
            );
            next_id += 1;
            let more_reply = post_direct(door_addr, bearer, &[], &req).expect("reply_more");
            assert_eq!(more_reply.status, 200, "req {i}: {}", more_reply.body);
            let more_json = more_reply.json();
            assert_eq!(
                more_json["result"]["isError"],
                json!(false),
                "req {i} cursor must not be lost: {more_json}"
            );
            let (next, part) = page(&more_json["result"]);
            joined.push_str(&part);
            cursor = next;
        }
        let decoded: Value = serde_json::from_str(&joined)
            .unwrap_or_else(|e| panic!("req {i}: joined reply not JSON ({e}): {joined}"));
        assert_eq!(
            decoded["output"]["note"]["title"],
            json!(format!("Paged-{i}"))
        );
        let note_text = text(&decoded["output"]["text"]);
        assert!(note_text.contains(&format!("HEAD-{i}-")));
        assert!(note_text.contains(&format!("-TAIL-{i}")));
    }
}

#[test]
fn public_endpoint_config_and_path_scoped_prm_and_host_pinning() {
    let home = Home::with(&["notes"]);
    home.never_ask();

    let books_path = door::mcp_books_in(&home.machine.keys());
    let public_url = "https://mcp.example.test/mcp";
    let public_host = "mcp.example.test";
    let issuer = "https://issuer.example.test";

    // Before books exist: `list` returns clean JSON and `public-endpoint` refuses cleanly.
    let pre_list = mcp_books_ok_in(&home, None, &["list"], None);
    assert_eq!(pre_list["issuer"], Value::Null);
    assert_eq!(pre_list["entries"], json!([]));
    let pre_set = mcp_books_run_in(&home, None, &["public-endpoint", public_url], None);
    assert!(!pre_set.status.success());
    assert!(!books_path.exists());

    // Set up a keyed seat, one note, books issuer + bearer, and a live loopback HTTP door.
    let alice = home.seat("alice");
    home.give(alice.holder(), &["memory.read", "notes.list"]);
    home.note(
        "observation",
        "PublicDoorNote",
        "served through explicit public https endpoint",
        &[],
    );

    configure_issuer(&home, issuer, SCOPE_MCP);
    let bearer = "bearer-public-endpoint-808";
    add_bearer(
        &home,
        issuer,
        "alice",
        SCOPE_MCP,
        &alice,
        &home.place,
        bearer,
    );
    let door_addr = bind_loopback_door(&home);
    let loopback_host = door_addr.to_string();

    // Configure canonical https:// public_endpoint on the live running home (no restart).
    let set_out = mcp_books_ok_in(&home, None, &["public-endpoint", public_url], None);
    assert_eq!(set_out["public_endpoint"], json!(public_url));
    assert_eq!(
        fs::metadata(&books_path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let listed = mcp_books_ok_in(&home, None, &["list"], None);
    assert_eq!(listed["public_endpoint"], json!(public_url));

    // Both root and RFC 9728 §3.1 path-scoped PRM return 200 with identical JSON.
    let meta_root = raw_http(
        door_addr,
        "GET",
        "/.well-known/oauth-protected-resource",
        &[("Host", public_host), ("Accept", "application/json")],
        "",
    )
    .expect("root PRM GET");
    assert_eq!(meta_root.status, 200, "{}", meta_root.body);
    let meta_root_json = meta_root.json();
    assert_eq!(meta_root_json["resource"], json!(public_url));
    assert_eq!(meta_root_json["authorization_servers"], json!([issuer]));
    assert_eq!(
        meta_root_json["bearer_methods_supported"],
        json!(["header"])
    );
    assert_eq!(meta_root_json["scopes_supported"], json!([SCOPE_MCP]));

    let meta_scoped = raw_http(
        door_addr,
        "GET",
        "/.well-known/oauth-protected-resource/mcp",
        &[("Host", public_host), ("Accept", "application/json")],
        "",
    )
    .expect("path-scoped PRM GET");
    assert_eq!(meta_scoped.status, 200, "{}", meta_scoped.body);
    assert_eq!(meta_scoped.json(), meta_root_json);

    let meta_post = raw_http(
        door_addr,
        "POST",
        "/.well-known/oauth-protected-resource/mcp",
        &[("Host", public_host), ("Content-Length", "0")],
        "",
    )
    .expect("path-scoped PRM POST");
    assert_eq!(meta_post.status, 405, "{}", meta_post.body);
    assert_eq!(meta_post.header("Allow"), Some("GET"));

    let meta_query = raw_http(
        door_addr,
        "GET",
        "/.well-known/oauth-protected-resource/mcp?x=1",
        &[("Host", public_host)],
        "",
    )
    .expect("path-scoped PRM query");
    assert_eq!(meta_query.status, 404, "{}", meta_query.body);

    // Exact Host pinning and total blindness to untrusted X-Forwarded-* / Forwarded headers.
    for (target, bad_headers) in [
        (
            "/.well-known/oauth-protected-resource",
            vec![
                ("Host", loopback_host.as_str()),
                ("X-Forwarded-Host", public_host),
                ("X-Forwarded-Proto", "https"),
            ],
        ),
        (
            "/.well-known/oauth-protected-resource/mcp",
            vec![
                ("Host", loopback_host.as_str()),
                ("X-Forwarded-Host", public_host),
                ("X-Forwarded-Proto", "https"),
            ],
        ),
        (
            "/.well-known/oauth-protected-resource",
            vec![("Host", "evil.test"), ("X-Forwarded-Host", public_host)],
        ),
        (
            "/.well-known/oauth-protected-resource",
            vec![("Host", "mcp.example.test:443")],
        ),
        (
            "/.well-known/oauth-protected-resource/mcp",
            vec![("Host", "mcp.example.test:443")],
        ),
    ] {
        let bad = raw_http(door_addr, "GET", target, &bad_headers, "").expect("bad Host GET");
        assert_eq!(
            bad.status, 400,
            "{target} {bad_headers:?} must fail closed: {}",
            bad.body
        );
    }

    // Unauthenticated POST /mcp returns 401 pointing at path-scoped HTTPS resource_metadata.
    let list_body = current_msg(1, "tools/list", json!({}));
    let unauth = raw_http(
        door_addr,
        "POST",
        "/mcp",
        &[
            ("Host", public_host),
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
        ],
        &list_body,
    )
    .expect("unauthenticated POST /mcp");
    assert_eq!(unauth.status, 401, "{}", unauth.body);
    let expected_challenge = format!(
        r#"Bearer resource_metadata="https://{public_host}/.well-known/oauth-protected-resource/mcp", scope="{SCOPE_MCP}""#
    );
    assert_eq!(
        unauth.header("WWW-Authenticate"),
        Some(expected_challenge.as_str())
    );

    // Authenticated POST /mcp succeeds with exact public Host and RFC 8707 audience bound to public_url.
    let auth_header = format!("Bearer {bearer}");
    let notes_call = call_tool_msg(2, "notes_list", json!({}));
    let authed = raw_http(
        door_addr,
        "POST",
        "/mcp",
        &[
            ("Host", public_host),
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
            ("Authorization", &auth_header),
        ],
        &notes_call,
    )
    .expect("authenticated POST /mcp");
    assert_eq!(authed.status, 200, "{}", authed.body);
    assert!(
        !format!("{:?}{}", authed.headers, authed.body).contains(bearer),
        "response must never leak raw bearer"
    );
    let authed_json = authed.json();
    assert_eq!(
        authed_json["result"]["isError"],
        json!(false),
        "{authed_json}"
    );
    assert!(
        authed.body.contains("PublicDoorNote"),
        "expected authenticated seat to read its note: {}",
        authed.body
    );
    let loaded_books = Books::load(&books_path).expect("reload books");
    assert_eq!(loaded_books.endpoint_for(door_addr), public_url);
    let token = loaded_books
        .lookup_token(issuer, bearer, &loaded_books.endpoint_for(door_addr))
        .expect("token lookup");
    assert_eq!(token.audience, public_url);

    // POST /mcp with explicit :443 or loopback Host + X-Forwarded-* is still refused with 400.
    for bad_post_headers in [
        vec![
            ("Host", "mcp.example.test:443"),
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
            ("Authorization", auth_header.as_str()),
        ],
        vec![
            ("Host", loopback_host.as_str()),
            ("X-Forwarded-Host", public_host),
            ("X-Forwarded-Proto", "https"),
            ("Forwarded", "host=mcp.example.test;proto=https"),
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
            ("Authorization", auth_header.as_str()),
        ],
    ] {
        let refused =
            raw_http(door_addr, "POST", "/mcp", &bad_post_headers, &notes_call).expect("bad POST");
        assert_eq!(
            refused.status, 400,
            "{bad_post_headers:?}: {}",
            refused.body
        );
    }

    // Invalid public-endpoint values are rejected by both CLI (zero disk mutation) and Books::validate.
    let before_bytes = fs::read(&books_path).expect("snapshot books bytes");
    for invalid in [
        "http://mcp.example.test/mcp",
        "https://mcp.example.test/mcp?x=1",
        "https://mcp.example.test/.well-known/x",
        "https://user@mcp.example.test/mcp",
        "https://mcp.example.test/../mcp",
    ] {
        let out = mcp_books_run_in(&home, None, &["public-endpoint", invalid], None);
        assert!(
            !out.status.success(),
            "CLI must reject invalid public-endpoint {invalid:?}"
        );
        let mut candidate = loaded_books.clone();
        candidate.public_endpoint = Some(invalid.to_string());
        assert!(
            candidate.validate().is_err(),
            "Books::validate must reject {invalid:?}"
        );
    }
    assert_eq!(
        fs::read(&books_path).expect("books bytes after invalid CLI calls"),
        before_bytes,
        "invalid CLI public-endpoint calls must leave mcp-books.json untouched"
    );

    // Clearing reverts immediately on the very next request with zero restart.
    let clear_out = mcp_books_ok_in(&home, None, &["public-endpoint", "--clear"], None);
    assert_eq!(clear_out["public_endpoint"], Value::Null);
    let cleared_list = mcp_books_ok_in(&home, None, &["list"], None);
    assert!(cleared_list.get("public_endpoint").is_none());

    let stale_host = raw_http(
        door_addr,
        "GET",
        "/.well-known/oauth-protected-resource",
        &[("Host", public_host)],
        "",
    )
    .expect("old public host after clear");
    assert_eq!(stale_host.status, 400, "{}", stale_host.body);

    let reverted_meta = raw_http(
        door_addr,
        "GET",
        "/.well-known/oauth-protected-resource",
        &[("Host", &loopback_host)],
        "",
    )
    .expect("loopback PRM after clear");
    assert_eq!(reverted_meta.status, 200, "{}", reverted_meta.body);
    let expected_loopback_ep = format!("http://{door_addr}/mcp");
    assert_eq!(
        reverted_meta.json()["resource"],
        json!(expected_loopback_ep)
    );

    let reverted_scoped = raw_http(
        door_addr,
        "GET",
        "/.well-known/oauth-protected-resource/mcp",
        &[("Host", &loopback_host)],
        "",
    )
    .expect("loopback path-scoped PRM after clear");
    assert_eq!(reverted_scoped.status, 200, "{}", reverted_scoped.body);
    assert_eq!(reverted_scoped.json(), reverted_meta.json());

    let reverted_unauth = raw_http(
        door_addr,
        "POST",
        "/mcp",
        &[
            ("Host", &loopback_host),
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
        ],
        &list_body,
    )
    .expect("reverted unauth POST");
    assert_eq!(reverted_unauth.status, 401, "{}", reverted_unauth.body);
    let expected_lo_challenge = format!(
        r#"Bearer resource_metadata="http://{door_addr}/.well-known/oauth-protected-resource", scope="{SCOPE_MCP}""#
    );
    assert_eq!(
        reverted_unauth.header("WWW-Authenticate"),
        Some(expected_lo_challenge.as_str())
    );

    let reverted_authed = post_direct(
        door_addr,
        bearer,
        &[],
        &call_tool_msg(3, "notes_list", json!({})),
    )
    .expect("reverted authenticated POST");
    assert_eq!(reverted_authed.status, 200, "{}", reverted_authed.body);
    assert_eq!(
        reverted_authed.json()["result"]["isError"],
        json!(false),
        "{}",
        reverted_authed.body
    );
    assert!(reverted_authed.body.contains("PublicDoorNote"));
}

#[test]
fn seat_projection_tools_budget_and_live_refresh() {
    let home = Home::with(&["notes", "artifacts"]);
    home.never_ask();

    let books_path = door::mcp_books_in(&home.machine.keys());
    let issuer = "https://issuer.example.test";
    let bearer = "bearer-seat-projection-909";

    let alice = home.seat("alice");
    home.give(
        alice.holder(),
        &["memory.read", "notes.list", "notes.create"],
    );
    configure_issuer(&home, issuer, SCOPE_MCP);

    let folder = alice.folder.to_str().expect("seat folder utf8");
    let place_json = home.place.to_string();
    let added = mcp_books_ok_in(
        &home,
        None,
        &[
            "add",
            "--issuer",
            issuer,
            "--subject",
            "alice",
            "--scope",
            SCOPE_MCP,
            "--as",
            folder,
            "--place",
            &place_json,
            "--bearer-stdin",
            "--tools",
            "notes.list,notes.create,artifacts.publish",
            "--reply-budget",
            "16000",
            "--reply-view",
            "whole",
        ],
        Some(bearer.as_bytes()),
    );
    assert!(
        !added.to_string().contains(bearer),
        "mcp-books add output must never leak raw bearer"
    );
    assert_eq!(
        added["tools"],
        json!(["notes.list", "notes.create", "artifacts.publish"])
    );
    assert_eq!(added["reply_budget"], json!(16_000));
    assert_eq!(added["reply_view"], json!("whole"));

    let listed = mcp_books_ok_in(&home, None, &["list"], None);
    assert!(
        !listed.to_string().contains(bearer),
        "mcp-books list output must never leak raw bearer"
    );
    assert_eq!(listed["entries"].as_array().unwrap().len(), 1);
    assert_eq!(
        listed["entries"][0]["tools"],
        json!(["notes.list", "notes.create", "artifacts.publish"])
    );
    assert_eq!(listed["entries"][0]["reply_budget"], json!(16_000));
    assert_eq!(listed["entries"][0]["reply_view"], json!("whole"));

    // Invalid CLI flags exit 2 without mutating mcp-books.json.
    let before_bytes = fs::read(&books_path).expect("snapshot books bytes");
    let invalid_invocations: Vec<Vec<&str>> = vec![
        vec!["--tools", "--full"],
        vec!["--tools", ""],
        vec!["--tools", "notes.list,"],
        vec!["--tools", "notes.list,notes.list"],
        vec!["--reply-budget", "0"],
        vec!["--reply-budget", "1048577"],
        vec!["--reply-view", "bogus"],
    ];
    for extra in invalid_invocations {
        let mut args = vec![
            "add",
            "--issuer",
            issuer,
            "--subject",
            "alice-bad",
            "--scope",
            SCOPE_MCP,
            "--as",
            folder,
            "--place",
            &place_json,
            "--bearer-stdin",
        ];
        args.extend(extra.iter().copied());
        let out = mcp_books_run_in(&home, None, &args, Some(b"bearer-unused-invalid-1"));
        assert_eq!(
            out.status.code(),
            Some(2),
            "invalid CLI flags {extra:?} must exit 2: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
    }
    assert_eq!(
        fs::read(&books_path).expect("books bytes after invalid CLI calls"),
        before_bytes,
        "invalid CLI flags must leave mcp-books.json untouched"
    );

    let door_addr = bind_loopback_door(&home);

    // Authenticated tools/list exposes ONLY the granted subset of configured tools (+ reply_more).
    let list_reply = post_direct(
        door_addr,
        bearer,
        &[],
        &current_msg(1, "tools/list", json!({})),
    )
    .expect("tools/list over HTTP");
    assert_eq!(list_reply.status, 200, "{}", list_reply.body);
    let list_json = list_reply.json();
    let tools = list_json["result"]["tools"]
        .as_array()
        .expect("tools array");
    let names: BTreeSet<&str> = tools
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .collect();
    assert_eq!(
        names,
        BTreeSet::from(["notes_create", "notes_list", "reply_more"]),
        "tools/list must intersect configured tools with live Gate grants: {list_json}"
    );
    let more_desc = tools
        .iter()
        .find(|t| t["name"] == json!("reply_more"))
        .and_then(|t| t["description"].as_str())
        .expect("reply_more description");
    assert!(
        more_desc.contains("16000 bytes"),
        "reply_more description must reflect configured 16000-byte reply_budget: {more_desc}"
    );

    // Authenticated tools/call for granted notes_create succeeds (using seat reply_view whole).
    let create_args = with(
        &note(
            "observation",
            "ProjectedNote",
            "Created over scoped HTTP",
            &[],
        ),
        json!({"source": "Observed"}),
    );
    let create_reply = post_direct(
        door_addr,
        bearer,
        &[],
        &current_msg(
            2,
            "tools/call",
            json!({"name": "notes_create", "arguments": {"args": create_args}}),
        ),
    )
    .expect("notes_create over HTTP");
    assert_eq!(create_reply.status, 200, "{}", create_reply.body);
    let create_json = create_reply.json();
    assert_eq!(
        create_json["result"]["isError"],
        json!(false),
        "{create_json}"
    );

    let notes_list_reply = post_direct(
        door_addr,
        bearer,
        &[],
        &current_msg(
            3,
            "tools/call",
            json!({"name": "notes_list", "arguments": {"args": {}}}),
        ),
    )
    .expect("notes_list over HTTP");
    assert_eq!(notes_list_reply.status, 200, "{}", notes_list_reply.body);
    let notes_list_json = notes_list_reply.json();
    assert_eq!(
        notes_list_json["result"]["isError"],
        json!(false),
        "{notes_list_json}"
    );
    assert!(
        notes_list_reply.body.contains("ProjectedNote"),
        "created note must appear in notes_list: {}",
        notes_list_reply.body
    );

    // Calling ungranted artifacts_publish is refused by the Gate even though listed in tools.
    let publish_args = json!({
        "artifact": {"table": "artifacts.file", "key": [1, 2, 3, 4]},
        "version": 1,
        "pointer": "Published",
        "tier": "PlaceMembers",
    });
    let denied_publish = post_direct(
        door_addr,
        bearer,
        &[],
        &current_msg(
            4,
            "tools/call",
            json!({"name": "artifacts_publish", "arguments": {"args": publish_args}}),
        ),
    )
    .expect("ungranted artifacts_publish over HTTP");
    assert_eq!(denied_publish.status, 200, "{}", denied_publish.body);
    let denied_json = denied_publish.json();
    assert_eq!(
        denied_json["result"]["isError"],
        json!(true),
        "ungranted artifacts_publish must be refused: {denied_json}"
    );
    assert!(
        denied_json.to_string().contains("grant.missing_power"),
        "ungranted artifacts_publish must fail with grant.missing_power: {denied_json}"
    );

    // Calling start_map remains blocked at the HTTP boundary (403).
    let blocked_start_map = post_direct(
        door_addr,
        bearer,
        &[],
        &current_msg(
            5,
            "tools/call",
            json!({"name": "start_map", "arguments": {}}),
        ),
    )
    .expect("start_map over HTTP");
    assert_eq!(
        blocked_start_map.status, 403,
        "start_map must remain blocked over HTTP: {}",
        blocked_start_map.body
    );

    // Narrowing tools (and updating reply_budget) on disk takes effect on the very next HTTP
    // tools/list WITHOUT restarting oneiron run.
    let mut books = Books::load(&books_path).expect("load books for live edit");
    books.entries[0].tools = Some(vec!["notes.list".into()]);
    books.entries[0].reply_budget = Some(10_000);
    books.save_atomic(&books_path).expect("save narrowed books");

    let refreshed_reply = post_direct(
        door_addr,
        bearer,
        &[],
        &current_msg(6, "tools/list", json!({})),
    )
    .expect("refreshed tools/list over HTTP");
    assert_eq!(refreshed_reply.status, 200, "{}", refreshed_reply.body);
    let refreshed_json = refreshed_reply.json();
    let refreshed_tools = refreshed_json["result"]["tools"]
        .as_array()
        .expect("refreshed tools array");
    let refreshed_names: BTreeSet<&str> = refreshed_tools
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .collect();
    assert_eq!(
        refreshed_names,
        BTreeSet::from(["notes_list", "reply_more"]),
        "narrowed tools must take effect immediately without restart: {refreshed_json}"
    );
    let refreshed_more_desc = refreshed_tools
        .iter()
        .find(|t| t["name"] == json!("reply_more"))
        .and_then(|t| t["description"].as_str())
        .expect("refreshed reply_more description");
    assert!(
        refreshed_more_desc.contains("10000 bytes"),
        "refreshed reply_more description must reflect updated 10000-byte reply_budget: {refreshed_more_desc}"
    );
}
