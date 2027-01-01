//! HTTP/1.1 on the real loopback sockets. Preserve duplicate headers and trailing bytes.

use proofs_host::mcp::page;
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

pub const REVISION: &str = "2026-07-28";
pub const IO_TIMEOUT: Duration = Duration::from_secs(15);

pub fn current_msg(id: i64, method: &str, params: Value) -> String {
    current_msg_with_caps(id, method, params, json!({}))
}

pub fn current_msg_with_caps(id: i64, method: &str, mut params: Value, caps: Value) -> String {
    params["_meta"] = proofs_host::mcp::revision(caps);
    json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}).to_string()
}

#[derive(Debug)]
pub struct HttpReply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl HttpReply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    #[track_caller]
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| {
            panic!("HTTP {} body is not JSON ({e}): {}", self.status, self.body)
        })
    }

    #[track_caller]
    pub fn check(&self, status: u16) {
        assert_eq!(self.status, status, "{}", self.body);
    }

    #[track_caller]
    pub fn ok(&self) -> Value {
        self.check(200);
        self.json()
    }
}

#[track_caller]
pub fn success(reply: HttpReply) -> Value {
    let body = reply.ok();
    assert_eq!(body["result"]["isError"], false, "{body}");
    body
}

pub fn finish_pages(
    (mut cursor, mut joined): (Option<String>, String),
    id: &mut i64,
    mut send: impl FnMut(&str) -> HttpReply,
) -> Value {
    while let Some(handle) = cursor {
        let request = current_msg(
            *id,
            "tools/call",
            json!({"name":"reply_more","arguments":{"cursor":handle}}),
        );
        *id += 1;
        let more = success(send(&request));
        let (next, part) = page(&more["result"]);
        joined.push_str(&part);
        cursor = next;
    }
    serde_json::from_str(&joined).unwrap()
}

pub fn free_loopback_addr() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

pub fn connect(addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(&addr, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    Ok(stream)
}

pub fn request(method: &str, target: &str, headers: &[(&str, &str)], body: &str) -> String {
    let mut wire = format!("{method} {target} HTTP/1.1\r\n");
    for (name, value) in headers {
        wire.push_str(&format!("{name}: {value}\r\n"));
    }
    wire.push_str("\r\n");
    wire.push_str(body);
    wire
}

pub fn post_wire(host: &str, bearer: Option<&str>, extra: &[(&str, &str)], body: &str) -> String {
    let auth = bearer.map(|token| format!("Bearer {token}"));
    let mut headers = vec![
        ("Host", host),
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
    ];
    if let Some(value) = auth.as_deref() {
        headers.push(("Authorization", value));
    }
    headers.extend_from_slice(extra);
    closed("POST", "/mcp", &headers, body)
}

pub fn post(
    addr: SocketAddr,
    host: &str,
    bearer: Option<&str>,
    extra: &[(&str, &str)],
    body: &str,
) -> HttpReply {
    let reply = send(addr, &post_wire(host, bearer, extra, body)).unwrap();
    if let Some(token) = bearer {
        assert!(!reply.body.contains(token));
        assert!(
            reply
                .headers
                .iter()
                .all(|(name, value)| !name.contains(token) && !value.contains(token)),
            "door reflected bearer"
        );
    }
    reply
}

pub fn raw_http(
    addr: SocketAddr,
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> io::Result<HttpReply> {
    send(addr, &closed(method, target, headers, body))
}

fn closed(method: &str, target: &str, headers: &[(&str, &str)], body: &str) -> String {
    let mut headers = headers.to_vec();
    let len = body.len().to_string();
    if !body.is_empty()
        && !headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("content-length"))
    {
        headers.push(("Content-Length", &len));
    }
    headers.push(("Connection", "close"));
    request(method, target, &headers, body)
}

fn send(addr: SocketAddr, wire: &str) -> io::Result<HttpReply> {
    let mut stream = connect(addr, IO_TIMEOUT)?;
    stream.write_all(wire.as_bytes())?;
    read_http_reply(stream)
}

pub fn read_http_reply(stream: TcpStream) -> io::Result<HttpReply> {
    read_response(&mut BufReader::new(stream))
}

#[track_caller]
pub fn one_reply(stream: TcpStream) -> HttpReply {
    let mut reader = BufReader::new(stream);
    let reply = read_response(&mut reader).unwrap();
    assert_eq!(
        reader.read(&mut [0]).unwrap(),
        0,
        "expected EOF after {reply:?}"
    );
    reply
}

fn read_response(reader: &mut BufReader<TcpStream>) -> io::Result<HttpReply> {
    let invalid = |line: &str| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("bad HTTP response: {line:?}"),
        )
    };
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| invalid(&line))?;
    let mut headers = Vec::new();
    let mut length = None;
    loop {
        line.clear();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line == "\n" {
            break;
        }
        let (k, v) = line.split_once(':').ok_or_else(|| invalid(&line))?;
        let v = v.trim();
        if k.eq_ignore_ascii_case("content-length") {
            length = Some(v.parse().map_err(|_| invalid(&line))?);
        }
        headers.push((k.to_owned(), v.to_owned()));
    }
    let body = if let Some(len) = length {
        let mut buf = vec![0; len];
        reader.read_exact(&mut buf)?;
        String::from_utf8(buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
    } else {
        let mut text = String::new();
        reader.read_to_string(&mut text)?;
        text
    };
    Ok(HttpReply {
        status,
        headers,
        body,
    })
}
