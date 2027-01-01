use host_node::door::ws_client::MAX_GREETING_BYTES;
use std::io::{self, BufRead, Read, Write};
use tungstenite::handshake::client::Response as HttpClientResponse;
use tungstenite::handshake::machine::TryParse;
use tungstenite::http::StatusCode;

pub(super) fn read_greeting_line<R: BufRead>(reader: &mut R) -> Vec<u8> {
    let mut line = Vec::new();
    reader
        .take(MAX_GREETING_BYTES as u64)
        .read_until(b'\n', &mut line)
        .expect("read greeting line");
    assert!(line.ends_with(b"\n"), "incomplete greeting line");
    line
}

pub(super) fn read_until_eof_or_close<R: Read>(reader: &mut R) -> Vec<u8> {
    let mut out = Vec::new();
    if let Err(error) = reader.read_to_end(&mut out) {
        assert!(
            matches!(
                error.kind(),
                io::ErrorKind::UnexpectedEof
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::BrokenPipe
                    | io::ErrorKind::ConnectionAborted
            ),
            "unexpected read error waiting for peer close: {error}"
        );
    }
    out
}

pub(super) fn write_upgrade(to: &mut impl Write, host: &str, extra: Option<(&str, &str)>) {
    let key = format!("{}==", "A".repeat(22));
    let mut request = format!(
        "GET /door HTTP/1.1\r\n\
         Host: {host}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {key}\r\n\
         Sec-WebSocket-Version: 13\r\n"
    );
    if let Some((name, value)) = extra {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    to.write_all(request.as_bytes()).unwrap();
    to.flush().unwrap();
}

pub(super) fn read_http_head<R: Read>(reader: &mut R) -> Vec<u8> {
    let mut out = Vec::new();
    while !out.ends_with(b"\r\n\r\n") {
        assert!(out.len() < 32 * 1024, "HTTP head too large");
        let mut octet = [0];
        reader.read_exact(&mut octet).expect("incomplete HTTP head");
        out.push(octet[0]);
    }
    out
}

fn response_head(raw: &[u8]) -> (usize, HttpClientResponse) {
    HttpClientResponse::try_parse(raw)
        .unwrap_or_else(|err| panic!("invalid door HTTP response: {err}"))
        .unwrap_or_else(|| panic!("incomplete door HTTP head: {raw:?}"))
}

fn content_length(resp: &HttpClientResponse) -> Option<usize> {
    resp.headers()
        .get("Content-Length")
        .map(|n| n.to_str().unwrap().parse().unwrap())
}

pub(super) fn read_http_response(reader: &mut impl Read) -> Vec<u8> {
    let mut out = read_http_head(reader);
    let (head_len, resp) = response_head(&out);
    assert_eq!(head_len, out.len());
    if let Some(bytes) = content_length(&resp) {
        out.resize(head_len + bytes, 0);
        reader.read_exact(&mut out[head_len..]).unwrap();
    }
    out
}

pub(super) fn parse_http_answer(raw: &[u8]) -> (HttpClientResponse, &[u8]) {
    let (head_len, resp) = response_head(raw);
    assert!(
        raw[..head_len].ends_with(b"\r\n\r\n"),
        "HTTP head must end with CRLF CRLF: {:?}",
        &raw[..head_len]
    );
    let head_str = std::str::from_utf8(&raw[..head_len]).expect("HTTP head is UTF-8");
    for line in head_str.split("\r\n").skip(1).filter(|l| !l.is_empty()) {
        assert!(
            !line.starts_with(char::is_whitespace),
            "HTTP header line must have no leading space: {line:?}"
        );
    }
    let body = &raw[head_len..];
    if let Some(expected) = content_length(&resp) {
        assert_eq!(body.len(), expected, "HTTP Content-Length mismatch");
    }
    assert!(!resp.headers().contains_key("Upgrade"));
    assert!(!resp.headers().contains_key("Sec-WebSocket-Accept"));
    (resp, body)
}

#[track_caller]
pub(super) fn unauthorized(raw: &[u8]) -> HttpClientResponse {
    let (response, body) = parse_http_answer(raw);
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(body.is_empty());
    response
}
