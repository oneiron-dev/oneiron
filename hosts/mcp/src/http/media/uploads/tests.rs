//! The upload routes against a real vault, over real loopback connections.

use super::*;
use crate::http::post::{BodyFraming, WireOutcome};
use crate::http::{Limits, LoopbackServer, Resource, Seat, Token, handle_wire_bytes};
use crate::{Replies, Server};
use host_node::forms::Forms;
use proofs_host::program::{Home, Seat as Person};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const NOW: u64 = 1_750_000_000;
const MIB: usize = 1024 * 1024;
/// 3.5 MiB: three whole pieces and a half.
const LARGE: usize = 3 * MIB + MIB / 2;
const OCTETS: (&str, &str) = ("Content-Type", "application/octet-stream");

/// Bytes of no text and no pattern (xorshift64). The first is no start of UTF-8.
fn noise(len: usize) -> Vec<u8> {
    let mut x = 0x9E37_79B9_7F4A_7C15_u64;
    let words = std::iter::repeat_with(|| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x.to_le_bytes()
    });
    let mut bytes: Vec<u8> = words.flatten().take(len).collect();
    bytes[0] = 0xff;
    bytes
}

fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    hex_32(digest.as_ref().try_into().unwrap())
}

/// The host's books of these tests: a bearer token names its person.
struct Books {
    people: Vec<(&'static str, Token, Seat)>,
    consents: bool,
}

impl Access for Books {
    fn lookup(&mut self, _: &str, bearer: &str) -> Option<Token> {
        let found = self.people.iter().find(|(name, ..)| *name == bearer);
        found.map(|(_, token, _)| token.clone())
    }

    fn select_place(&mut self, requested: Option<&Value>) -> bool {
        assert!(requested.is_none());
        self.consents
    }

    fn seat(&mut self, _: &str, subject: &str, _: &str) -> Option<&Seat> {
        let found = self.people.iter().find(|(name, ..)| *name == subject);
        found.map(|(.., seat)| seat)
    }
}

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn read(stream: &mut TcpStream) -> Reply {
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).expect("a whole answer");
        let end = bytes.windows(4).position(|w| w == b"\r\n\r\n");
        let body = bytes.split_off(end.expect("an answer's head") + 4);
        let head = String::from_utf8(bytes).unwrap();
        let mut lines = head.trim_end().split("\r\n");
        let status = lines.next().unwrap().split(' ').nth(1).unwrap();
        let headers = lines.map(|line| line.split_once(": ").unwrap());
        Reply {
            status: status.parse().unwrap(),
            headers: headers.map(|(k, v)| (k.into(), v.into())).collect(),
            body,
        }
    }

    fn header(&self, name: &str) -> &str {
        let found = self
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name));
        found.map_or("", |(_, value)| value)
    }

    #[track_caller]
    fn json(&self, status: u16) -> Value {
        let text = String::from_utf8_lossy(&self.body);
        assert_eq!(self.status, status, "{text}");
        assert_eq!(self.header("Content-Type"), "application/json");
        assert_eq!(self.header("Cache-Control"), "no-store");
        serde_json::from_str(&text).unwrap()
    }
}

/// The head of a request of `bearer`, with `headers` beside its `Host`.
fn head(method: &str, target: &str, bearer: &str, headers: &[(&str, &str)], host: &str) -> String {
    let mut head = format!("{method} {target} HTTP/1.1\r\nHost: {host}\r\n");
    if !bearer.is_empty() {
        head += &format!("Authorization: Bearer {bearer}\r\n");
    }
    for (name, value) in headers {
        head += &format!("{name}: {value}\r\n");
    }
    head + "\r\n"
}

/// `bytes` in HTTP chunks of `len`.
fn chunked(bytes: &[u8], len: usize) -> Vec<u8> {
    let mut wire = Vec::new();
    for chunk in bytes.chunks(len) {
        wire.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
        wire.extend_from_slice(chunk);
        wire.extend_from_slice(b"\r\n");
    }
    wire.extend_from_slice(b"0\r\n\r\n");
    wire
}

/// A home, and a loopback server whose bearer tokens are `member`, `other` (a second member),
/// `reader` (holds grants of the reads alone), `small` (may call `artifacts.upload` alone), and
/// the members' `expired` and `revoked`.
struct Site {
    home: Home,
    server: LoopbackServer,
    books: Books,
    host: String,
    limits: Limits,
}

impl Site {
    fn new() -> Site {
        let home = Home::with(&["artifacts"]);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let resource = Resource {
            endpoint: format!("http://{addr}/mcp"),
            metadata_url: format!("http://{addr}/.well-known/oauth-protected-resource"),
            origins: vec!["https://client.example.test".into()],
            issuer: "https://issuer.example.test".into(),
            scope: "mcp".into(),
        };
        let member = home.person("member");
        home.member(&member);
        let other = home.person("other");
        home.member(&other);
        let reader = home.person("reader");
        home.give(
            reader.holder(),
            &["artifacts.list", "artifacts.versions", "artifacts.read"],
        );
        let small = home.person("small");
        home.give(small.holder(), &["artifacts.upload"]);

        let entry = |name: &'static str, person: &Person| {
            let token = Token {
                issuer: resource.issuer.clone(),
                subject: name.into(),
                audience: resource.endpoint.clone(),
                scopes: vec![resource.scope.clone()],
                expires_at: NOW + 300,
                active: true,
                revoked: false,
            };
            let server = Server {
                door: home.seats.clone(),
                key: Some(person.key()),
                folder: None,
                place: Some(home.place.to_string()),
                forms: Forms::walked(&[]),
            };
            let seat = Seat {
                issuer: resource.issuer.clone(),
                subject: name.into(),
                scope: resource.scope.clone(),
                server,
                replies: Replies::new(0),
            };
            (name, token, seat)
        };
        let mut people = vec![
            entry("member", &member),
            entry("other", &other),
            entry("reader", &reader),
            entry("small", &small),
            entry("expired", &member),
            entry("revoked", &member),
        ];
        people[4].1.expires_at = NOW;
        people[5].1.revoked = true;
        Site {
            server: LoopbackServer::new(addr, listener, resource).unwrap(),
            books: Books {
                people,
                consents: true,
            },
            host: addr.to_string(),
            limits: Site::limits(5_000),
            home,
        }
    }

    /// The bound on other bodies is far under every large upload of these tests.
    fn limits(io_ms: u64) -> Limits {
        let mcp = json!({"http_body_bytes": {"Int": 65_536}, "http_io_ms": {"Int": io_ms}});
        Limits::from_lead_defaults(&json!({"Map": {"mcp": {"Map": mcp}}})).unwrap()
    }

    /// One connection, served while `client` talks on it.
    fn connect(&mut self, client: impl FnOnce(&mut TcpStream) -> Reply + Send) -> Reply {
        /// Stops the server also when the client fails.
        struct Stops<'a>(&'a AtomicBool);
        impl Drop for Stops<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }
        let stop = AtomicBool::new(false);
        let (addr, limits) = (self.server.local_addr(), self.limits);
        std::thread::scope(|scope| {
            let client = scope.spawn(|| {
                let _stops = Stops(&stop);
                let mut stream = TcpStream::connect(addr).unwrap();
                let longest = Some(Duration::from_secs(60));
                stream.set_read_timeout(longest).unwrap();
                client(&mut stream)
            });
            self.server
                .serve_until(&stop, || Ok(limits), || NOW, &mut self.books)
                .unwrap();
            client.join().unwrap()
        })
    }

    /// One request with a `Content-Length`.
    fn ask(
        &mut self,
        method: &str,
        target: &str,
        bearer: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Reply {
        let length = body.len().to_string();
        let headers = [headers, &[("Content-Length", &length)]].concat();
        let head = head(method, target, bearer, &headers, &self.host);
        self.connect(|stream| {
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
            Reply::read(stream)
        })
    }

    /// One request with a chunked body.
    fn ask_chunked(&mut self, method: &str, target: &str, body: &[u8], chunk: usize) -> Reply {
        let headers = [OCTETS, ("Transfer-Encoding", "chunked")];
        let head = head(method, target, "member", &headers, &self.host);
        let wire = chunked(body, chunk);
        self.connect(|stream| {
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&wire).unwrap();
            Reply::read(stream)
        })
    }

    /// The head of a request whose body never comes. The answer has to come all the same.
    fn ask_head(
        &mut self,
        method: &str,
        target: &str,
        bearer: &str,
        headers: &[(&str, &str)],
    ) -> Reply {
        let head = head(method, target, bearer, headers, &self.host);
        let asked = std::time::Instant::now();
        let reply = self.connect(|stream| {
            stream.write_all(head.as_bytes()).unwrap();
            Reply::read(stream)
        });
        let limit = self.limits.io_timeout().unwrap();
        assert!(asked.elapsed() < limit, "the server waited for the body");
        reply
    }

    fn files(&self) -> Vec<Value> {
        let listed = self
            .home
            .owner("artifacts.list", json!({"after": null, "count": 100}));
        listed.as_array().unwrap().clone()
    }

    /// The uploads whose blocks are on the disk.
    fn open_uploads_on_disk(&self) -> usize {
        let Ok(folder) = std::fs::read_dir(self.home.machine.data().join("blobs")) else {
            return 0;
        };
        let names = folder.map(|file| file.unwrap().file_name().into_string().unwrap());
        names.filter(|name| name.starts_with("u_")).count()
    }

    /// `uploaded` is the one file of the home, with one version, and its bytes are `bytes`: as the
    /// media route and as `artifacts.read` give them.
    #[track_caller]
    fn holds_only(&mut self, uploaded: &Value, bytes: &[u8]) {
        let hash = blake3_hex(bytes);
        assert_eq!(uploaded["hash"], hash);
        assert_eq!(uploaded["bytes"], bytes.len());
        assert_eq!(uploaded["version"], 1);
        assert_eq!(uploaded["media_url"], format!("/media/v1/artifacts/{hash}"));
        let files = self.files();
        assert_eq!(files.len(), 1, "{files:?}");
        assert_eq!(files[0]["file"], uploaded["file"]);
        let artifact = proofs_host::kit::artifact(&uploaded["file"]);
        let versions = self
            .home
            .owner("artifacts.versions", json!({ "artifact": artifact }));
        assert_eq!(versions.as_array().unwrap().len(), 1, "{versions}");
        assert_eq!(self.open_uploads_on_disk(), 0);

        let target = uploaded["media_url"].as_str().unwrap();
        let got = self.ask("GET", target, "member", &[], b"");
        assert_eq!(got.status, 200);
        assert!(got.body == bytes, "the media route gives other bytes");
        let asked = json!({"artifact": artifact, "version": 1, "from": 0, "len": null,
                           "encoding": "base64"});
        let read = self.home.owner("artifacts.read", asked);
        let read = BASE64_STD
            .decode(read["bytes_b64"].as_str().unwrap())
            .unwrap();
        assert!(read == bytes, "artifacts.read gives other bytes");
    }

    /// Opens an upload with `bytes`: its path.
    #[track_caller]
    fn opened(&mut self, bearer: &str, bytes: &[u8]) -> String {
        let reply = self.ask("POST", MEDIA_UPLOADS_PATH, bearer, &[OCTETS], bytes);
        let opened = reply.json(201);
        assert_eq!(reply.header("Upload-Offset"), bytes.len().to_string());
        assert_eq!(opened["offset"], bytes.len());
        assert_eq!(
            (&opened["done"], &opened["cancelled"]),
            (&json!(false), &json!(false))
        );
        let url = opened["upload_url"].as_str().unwrap();
        assert_eq!(reply.header("Location"), url);
        assert_eq!(
            url,
            format!(
                "{MEDIA_UPLOADS_PREFIX}{}",
                opened["upload_id"].as_str().unwrap()
            )
        );
        url.to_string()
    }
}

#[test]
fn a_small_file_is_kept_by_one_upload_call() {
    let mut site = Site::new();
    let bytes = [&[0xff, 0x00, 0xfe, b'\r', b'\n'][..], &noise(70_000)].concat();
    let (blake3, sha256) = (blake3_hex(&bytes), sha256_hex(&bytes).to_uppercase());
    let checks = [
        OCTETS,
        ("X-Expected-Blake3", &*blake3),
        ("X-Expected-Sha256", &*sha256),
        ("X-Expected-Bytes", "70005"),
    ];
    // This seat holds no grant of `artifacts.upload_chunk`.
    let target = "/media/v1/artifacts?name=pic.bin";
    let reply = site.ask("POST", target, "small", &checks, &bytes);
    let uploaded = reply.json(201);
    assert_eq!(uploaded["new_version"], true);
    assert_eq!(reply.header("ETag"), format!("\"{blake3}\""));
    site.holds_only(&uploaded, &bytes);

    // The same bytes again for the same file are no new version.
    let file = uploaded["file"].as_str().unwrap();
    let target = format!("{target}&file={file}");
    let again = site
        .ask("POST", &target, "member", &[OCTETS], &bytes)
        .json(200);
    assert_eq!(again["new_version"], false);
    site.holds_only(&again, &bytes);

    // Other bytes are, made against the version the caller names.
    let target = format!("/media/v1/artifacts?name=pic.bin&file={file}&fork_from=1");
    let next = site.ask("POST", &target, "member", &[], b"next").json(201);
    assert_eq!(
        (&next["file"], &next["version"]),
        (&uploaded["file"], &json!(2))
    );

    let bad = [("X-Expected-Blake3", &*"0".repeat(64))];
    for (headers, query) in [
        (&bad[..], ""),
        (&[], "&expected_bytes=5"),
        (&[], &format!("&expected_sha256={}", "0".repeat(64))),
        (&[], "&fork_from=0"),
    ] {
        let target = format!("/media/v1/artifacts?name=bad.bin{query}");
        let refused = site.ask("POST", &target, "member", headers, b"next");
        assert_eq!(refused.json(400), json!({"error": "invalid_request"}));
    }
    assert_eq!(site.files().len(), 1);
}

#[test]
fn the_name_and_the_media_type_are_read_from_each_source() {
    let mut site = Site::new();
    let named = [
        ("?name=caf%C3%A9%20menu.pdf", vec![], "café menu.pdf"),
        ("", vec![("X-Artifact-Name", "a%20b.bin")], "a b.bin"),
        (
            "",
            vec![(
                "Content-Disposition",
                r#"attachment; filename="two; \"words\".txt""#,
            )],
            r#"two; "words".txt"#,
        ),
        (
            "?name=same.bin",
            vec![("X-Artifact-Name", "same.bin")],
            "same.bin",
        ),
    ];
    for (query, mut headers, name) in named {
        headers.push(("Content-Type", "Text/Plain; charset=utf-8"));
        let target = format!("/media/v1/artifacts{query}");
        let uploaded = site
            .ask("POST", &target, "member", &headers, name.as_bytes())
            .json(201);
        let read = site.home.owner(
            "artifacts.read",
            json!({"artifact": proofs_host::kit::artifact(&uploaded["file"]), "version": null,
                   "from": 0, "len": 0, "encoding": "base64"}),
        );
        assert_eq!(
            (&read["name"], &read["media_type"]),
            (&json!(name), &json!("text/plain"))
        );
    }
}

#[test]
fn a_large_file_is_streamed_into_one_version_with_either_framing() {
    let bytes = noise(LARGE);
    let (blake3, sha256) = (blake3_hex(&bytes), sha256_hex(&bytes));
    let target = format!(
        "/media/v1/artifacts?name=large.bin&expected_blake3={blake3}&expected_sha256={sha256}\
         &expected_bytes={LARGE}"
    );
    let mut site = Site::new();
    let reply = site.ask("POST", &target, "member", &[OCTETS], &bytes);
    let uploaded = reply.json(201);
    assert_eq!(reply.header("ETag"), format!("\"{blake3}\""));
    site.holds_only(&uploaded, &bytes);

    let mut site = Site::new();
    let uploaded = site.ask_chunked("POST", &target, &bytes, 100_003).json(201);
    site.holds_only(&uploaded, &bytes);

    // A chunked file that ends with a whole piece: its end is known only after that piece.
    let mut site = Site::new();
    let whole = &bytes[..2 * MIB];
    let target = "/media/v1/artifacts?name=whole.bin";
    let uploaded = site.ask_chunked("POST", target, whole, MIB).json(201);
    site.holds_only(&uploaded, whole);
}

#[test]
fn a_large_file_that_is_not_the_one_expected_leaves_nothing() {
    let mut site = Site::new();
    let bytes = noise(LARGE);
    let wrong = format!("expected_sha256={}", "0".repeat(64));
    for expected in [&*wrong, "expected_bytes=3670017", "expected_bytes=1048577"] {
        let target = format!("/media/v1/artifacts?name=large.bin&{expected}");
        let refused = site.ask_chunked("POST", &target, &bytes, 65_536);
        assert_eq!(refused.json(400), json!({"error": "invalid_request"}));
        assert_eq!(site.open_uploads_on_disk(), 0);
    }
    assert!(site.files().is_empty());
}

#[test]
fn an_upload_over_several_requests_is_one_version() {
    let mut site = Site::new();
    let bytes = noise(LARGE);
    let url = site.opened("member", &bytes[..MIB / 2]);

    // By `Content-Range`, larger than one piece.
    let (from, to) = (MIB / 2, 2 * MIB + 17);
    let range = format!("bytes {from}-{}/{LARGE}", to - 1);
    let reply = site.ask(
        "PATCH",
        &url,
        "member",
        &[OCTETS, ("Content-Range", &range)],
        &bytes[from..to],
    );
    let went = reply.json(200);
    assert_eq!(reply.header("Upload-Offset"), to.to_string());
    assert_eq!(
        (&went["offset"], &went["done"], &went["uploaded"]),
        (&json!(to), &json!(false), &Value::Null)
    );

    // By `Upload-Offset`, and by the query with a chunked body.
    let (from, to) = (to, 3 * MIB);
    let offset = from.to_string();
    let went = site.ask(
        "PATCH",
        &url,
        "member",
        &[("Upload-Offset", &offset)],
        &bytes[from..to],
    );
    assert_eq!(went.json(200)["offset"], to);
    let (from, to) = (to, to + 1_000);
    let target = format!("{url}?offset={from}");
    let went = site.ask_chunked("PATCH", &target, &bytes[from..to], 333);
    assert_eq!(went.json(200)["offset"], to);

    // The range reaches the end of the file and the request names it: that finishes the upload.
    let (from, to) = (to, LARGE);
    let range = format!("bytes {from}-{}/{LARGE}", to - 1);
    let (blake3, sha256) = (blake3_hex(&bytes), sha256_hex(&bytes));
    let headers = [
        ("Content-Range", &*range),
        ("X-Artifact-Name", "large.bin"),
        ("X-Expected-Blake3", &*blake3),
        ("X-Expected-Sha256", &*sha256),
    ];
    let reply = site.ask("PATCH", &url, "member", &headers, &bytes[from..to]);
    let finished = reply.json(201);
    assert_eq!(reply.header("Upload-Offset"), LARGE.to_string());
    assert_eq!(finished["done"], true);
    site.holds_only(&finished["uploaded"], &bytes);

    // It is over.
    let offset = LARGE.to_string();
    let after = site.ask(
        "PATCH",
        &url,
        "member",
        &[("Upload-Offset", &offset)],
        b"more",
    );
    assert_eq!(after.json(404), json!({"error": "not_found"}));
}

#[test]
fn an_upload_is_opened_and_finished_with_no_body() {
    let mut site = Site::new();
    // Neither request says how long its body is: there is none.
    let opened = site
        .ask_head("POST", MEDIA_UPLOADS_PATH, "member", &[])
        .json(201);
    let url = opened["upload_url"].as_str().unwrap();
    let bytes = noise(10);
    // The range reaches the end, and the caller says it is not the end.
    let headers = [
        ("Content-Range", "bytes 0-9/10"),
        ("X-Artifact-Name", "ten.bin"),
        ("X-Upload-Finish", "false"),
    ];
    let went = site.ask("PATCH", url, "member", &headers, &bytes).json(200);
    assert_eq!(went["done"], false);
    let target = format!("{url}?finish=1&name=ten.bin&expected_bytes=10");
    let finished = site
        .ask_head("PATCH", &target, "member", &[("Upload-Offset", "10")])
        .json(201);
    site.holds_only(&finished["uploaded"], &bytes);

    // Opened and finished by one request: 201 for a new version, 200 for none.
    let file = finished["uploaded"]["file"].as_str().unwrap();
    for (body, status) in [(&bytes[..], 200), (b"other", 201)] {
        let target = format!("{MEDIA_UPLOADS_PATH}?finish=true&name=ten.bin&file={file}");
        let reply = site.ask("POST", &target, "member", &[], body);
        assert_eq!(reply.json(status)["done"], true);
        assert_eq!(reply.header("Upload-Offset"), body.len().to_string());
    }
}

#[test]
fn a_cancelled_upload_is_gone() {
    let mut site = Site::new();
    let bytes = noise(MIB);
    let url = site.opened("member", &bytes);
    assert_eq!(site.open_uploads_on_disk(), 1);
    let with_body = site.ask("DELETE", &url, "member", &[], b"x");
    assert_eq!(with_body.status, 400);
    let cancelled = site.ask("DELETE", &url, "member", &[], b"").json(200);
    assert_eq!(
        (&cancelled["done"], &cancelled["cancelled"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(site.open_uploads_on_disk(), 0);
    let offset = MIB.to_string();
    let after = site.ask(
        "PATCH",
        &url,
        "member",
        &[("Upload-Offset", &offset)],
        &bytes,
    );
    assert_eq!(after.status, 404);
    assert_eq!(site.ask("DELETE", &url, "member", &[], b"").status, 404);
}

#[test]
fn a_piece_at_a_wrong_offset_changes_nothing() {
    let mut site = Site::new();
    let bytes = noise(LARGE);
    let url = site.opened("member", &bytes[..MIB]);
    // The whole rest is sent: the answer reaches a caller that sends before it reads.
    for wrong in [MIB - 1, MIB + 1, 0] {
        let offset = wrong.to_string();
        let reply = site.ask(
            "PATCH",
            &url,
            "member",
            &[("Upload-Offset", &offset)],
            &bytes[MIB..],
        );
        assert_eq!(reply.json(409), json!({"error": "conflict"}));
    }
    let at = MIB.to_string();
    for (query, headers) in [
        ("", vec![("Content-Range", "bytes 1048576-1048575/*")]),
        ("", vec![("Content-Range", "bytes 1048576-1048579/1048579")]),
        ("", vec![("Content-Range", "bytes=1048576-1048579/*")]),
        ("", vec![("Content-Range", "bytes 1048576-1048580/*")]),
        ("", vec![("Content-Range", "bytes */1048576")]),
        (
            "",
            vec![
                ("Content-Range", "bytes 1048576-1048579/*"),
                ("Upload-Offset", "1048577"),
            ],
        ),
        (
            "?expected_bytes=9999999",
            vec![("Content-Range", "bytes 1048576-1048579/1048580")],
        ),
        ("?offset=1", vec![("Upload-Offset", &at)]),
        ("?finish=1", vec![("Upload-Offset", &at)]),
        ("?finish=1&name=x&finish=1", vec![("Upload-Offset", &at)]),
        (
            "?finish=1&name=x",
            vec![("Upload-Offset", &at), ("X-Upload-Finish", "false")],
        ),
        ("?finish=yes", vec![("Upload-Offset", &at)]),
        ("", vec![("Upload-Offset", "+1048576")]),
        ("", vec![]),
    ] {
        let reply = site.ask(
            "PATCH",
            &format!("{url}{query}"),
            "member",
            &headers,
            b"next",
        );
        assert_eq!(reply.status, 400, "{query} {headers:?}");
    }
    // A chunked body longer or shorter than its range is not taken to its end.
    for range in ["bytes 1048576-1048577/*", "bytes 1048576-1048580/*"] {
        let headers = [("Content-Range", range), ("Transfer-Encoding", "chunked")];
        let head = head("PATCH", &url, "member", &headers, &site.host);
        let reply = site.connect(|stream| {
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&chunked(b"next", 3)).unwrap();
            Reply::read(stream)
        });
        assert_eq!(reply.status, 400, "{range}");
    }

    let target = format!("{url}?finish=1&name=large.bin");
    let headers = [("Upload-Offset", &*at)];
    let finished = site.ask("PATCH", &target, "member", &headers, &bytes[MIB..]);
    site.holds_only(&finished.json(201)["uploaded"], &bytes);
}

#[test]
fn nobody_uploads_without_a_token_and_a_grant_and_the_body_is_not_awaited() {
    let mut site = Site::new();
    let huge = (3_u64 * 1024 * 1024 * 1024).to_string();
    let length = [OCTETS, ("Content-Length", &*huge)];
    let url = site.opened("member", b"start");
    let at = format!("{url}?offset=5");
    let requests = [
        ("POST", "/media/v1/artifacts?name=big.bin"),
        ("POST", MEDIA_UPLOADS_PATH),
        ("PATCH", &at),
    ];
    for (method, target) in requests {
        for (bearer, status) in [
            ("", 401),
            ("unknown", 401),
            ("expired", 401),
            ("revoked", 401),
            ("reader", 403),
            ("small", 403),
        ] {
            let reply = site.ask_head(method, target, bearer, &length);
            assert_eq!(reply.status, status, "{method} {target} as {bearer:?}");
            let challenges = reply.header("WWW-Authenticate").starts_with("Bearer ");
            assert_eq!(challenges, status == 401);
        }
        site.books.consents = false;
        assert_eq!(site.ask_head(method, target, "member", &length).status, 403);
        site.books.consents = true;

        // Each is refused by its head too.
        let wrong_host = head(method, target, "member", &length, "evil.example.test");
        let reply = site.connect(|stream| {
            stream.write_all(wrong_host.as_bytes()).unwrap();
            Reply::read(stream)
        });
        assert_eq!(reply.status, 400);
        for (header, status) in [
            (("Origin", "https://evil.example.test"), 403),
            (("Content-Encoding", "gzip"), 415),
        ] {
            let headers = [&length[..], &[header]].concat();
            assert_eq!(
                site.ask_head(method, target, "member", &headers).status,
                status
            );
        }
        let join = if target.contains('?') { '&' } else { '?' };
        let target = format!("{target}{join}access_token=member");
        assert_eq!(site.ask_head(method, &target, "", &length).status, 400);
    }
    assert_eq!(site.ask("DELETE", &url, "", &[], b"").status, 401);
    assert_eq!(site.ask("DELETE", &url, "reader", &[], b"").status, 403);

    // A whole file needs a length or chunks; one over the bound is refused at once.
    let target = "/media/v1/artifacts?name=big.bin";
    assert_eq!(site.ask_head("POST", target, "member", &[]).status, 411);
    let over = (MAX_MEDIA_UPLOAD_BYTES + 1).to_string();
    let over = [("Content-Length", &*over)];
    assert_eq!(site.ask_head("POST", target, "member", &over).status, 413);
    assert_eq!(site.ask_head("POST", "/mcp", "member", &[]).status, 411);
    assert_eq!(site.ask_head("POST", "/mcp", "member", &length).status, 413);
    assert!(site.files().is_empty());

    // The refusals left the one open upload as it was.
    let went = site.ask("PATCH", &at, "member", &[], b" and end").json(200);
    assert_eq!(went["offset"], 13);
}

#[test]
fn methods_and_paths_that_upload_nothing_are_refused() {
    let mut site = Site::new();
    let url = site.opened("member", b"start");
    let id = |hex: &str| format!("{MEDIA_UPLOADS_PREFIX}{hex}");
    let upper = id(&url[MEDIA_UPLOADS_PREFIX.len()..].to_uppercase());
    // Bytes that are no UTF-8 come to the upload paths; the others read their body as text.
    let raw: &[u8] = &[0xff, 0xfe];
    for (method, target, body, status, allow) in [
        ("GET", "/media/v1/artifacts", raw, 405, "POST"),
        ("PUT", "/media/v1/artifacts", raw, 405, "POST"),
        ("DELETE", "/media/v1/uploads", raw, 405, "POST"),
        ("POST", &url, raw, 405, "PATCH, DELETE"),
        ("GET", &url, raw, 405, "PATCH, DELETE"),
        ("PATCH", "/media/v1/uploads/", raw, 404, ""),
        ("PATCH", &id(&"0g".repeat(33)), raw, 404, ""),
        ("PATCH", &upper, raw, 404, ""),
        ("DELETE", &url[..url.len() - 1], b"", 404, ""),
        ("PATCH", &format!("{url}/parts"), raw, 404, ""),
        ("POST", "/media/v1/artifacts/?name=x", b"", 404, ""),
        ("POST", "/media/v1/./artifacts?name=x", b"", 400, ""),
        ("POST", "//media/v1/artifacts?name=x", b"", 400, ""),
    ] {
        let reply = site.ask(method, target, "member", &[], body);
        let told = (reply.status, reply.header("Allow"));
        assert_eq!(told, (status, allow), "{method} {target}");
    }
    // Ids in form: one that no upload has, and one of a rule the vault does not know.
    for hex in [format!("01{}", "ab".repeat(32)), "ab".repeat(33)] {
        let headers = [("Upload-Offset", "0")];
        let went = site.ask("PATCH", &id(&hex), "member", &headers, raw);
        assert_eq!(went.status, 404, "{hex}");
        let gone = site.ask("DELETE", &id(&hex), "member", &[], b"");
        assert_eq!(gone.status, 404, "{hex}");
    }
    let went = site.ask("PATCH", &format!("{url}?offset=5"), "member", &[], b"");
    assert_eq!(went.json(200)["offset"], 5);
}

#[test]
fn an_upload_is_its_own_seats_alone() {
    let mut site = Site::new();
    let url = site.opened("member", b"mine");
    let headers = [("Upload-Offset", "4")];
    assert_eq!(site.ask("PATCH", &url, "other", &headers, b"!").status, 404);
    assert_eq!(site.ask("DELETE", &url, "other", &[], b"").status, 404);
    let target = format!("{url}?finish=1&name=mine.txt");
    assert_eq!(
        site.ask("PATCH", &target, "other", &headers, b"!").status,
        404
    );
    let finished = site
        .ask("PATCH", &target, "member", &headers, b"!")
        .json(201);
    site.holds_only(&finished["uploaded"], b"mine!");
}

#[test]
fn a_body_that_does_not_come_whole_keeps_no_file() {
    let mut site = Site::new();
    site.limits = Site::limits(400);
    let bytes = noise(LARGE);
    let length = LARGE.to_string();
    let length = [("Content-Length", &*length)];
    let sent = &bytes[..MIB + 1_000];

    // The caller stops sending (408), or hangs up (400).
    for (hangs_up, status) in [(false, 408), (true, 400)] {
        let target = "/media/v1/artifacts?name=cut.bin";
        let head = head("POST", target, "member", &length, &site.host);
        let reply = site.connect(|stream| {
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(sent).unwrap();
            if hangs_up {
                stream.shutdown(Shutdown::Write).unwrap();
            }
            Reply::read(stream)
        });
        assert_eq!(reply.status, status);
        assert_eq!(site.open_uploads_on_disk(), 0);
    }

    // An upload the caller knows stands where its last whole piece ended.
    let url = site.opened("member", b"");
    let head = head(
        "PATCH",
        &format!("{url}?offset=0"),
        "member",
        &length,
        &site.host,
    );
    let reply = site.connect(|stream| {
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(sent).unwrap();
        Reply::read(stream)
    });
    assert_eq!(reply.status, 408);
    let target = format!("{url}?offset={MIB}&finish=1&name=cut.bin");
    let finished = site.ask("PATCH", &target, "member", &[], &bytes[MIB..]);
    site.holds_only(&finished.json(201)["uploaded"], &bytes);
}

/// The timeout bounds each wait, not the transfer.
#[test]
fn a_slow_upload_goes_on_while_bytes_come() {
    let mut site = Site::new();
    site.limits = Site::limits(400);
    let bytes = noise(MIB + MIB / 2);
    let length = bytes.len().to_string();
    let target = "/media/v1/artifacts?name=slow.bin";
    let headers = [("Content-Length", &*length)];
    let head = head("POST", target, "member", &headers, &site.host);
    let reply = site.connect(|stream| {
        stream.write_all(head.as_bytes()).unwrap();
        for part in bytes.chunks(bytes.len() / 8) {
            std::thread::sleep(Duration::from_millis(120));
            stream.write_all(part).unwrap();
        }
        Reply::read(stream)
    });
    site.holds_only(&reply.json(201), &bytes);
}

#[test]
fn a_file_that_holds_a_secret_is_refused_and_not_told() {
    let mut site = Site::new();
    let secret = ["AK", "IA", "QWERTYUIOP234567"].concat();
    let small = format!("key = {secret} .").into_bytes();
    let mut large = vec![b' '; LARGE];
    // Over the edge of two pieces.
    large[MIB - 8..MIB - 8 + secret.len()].copy_from_slice(secret.as_bytes());
    for bytes in [small, large] {
        let target = "/media/v1/artifacts?name=notes.txt";
        let reply = site.ask("POST", target, "member", &[], &bytes);
        assert_eq!(reply.json(403), json!({"error": "access_denied"}));
        assert_eq!(site.open_uploads_on_disk(), 0);
    }
    assert!(site.files().is_empty());
}

#[test]
fn the_in_process_boundary_takes_raw_bytes() {
    let mut site = Site::new();
    let resource = site.server.resource().clone();
    let bytes = noise(LARGE);
    let host = site.host.clone();
    let mut ask = |target: &str, body: &[u8]| {
        let request = WireRequest {
            method: "POST",
            target,
            headers: &[("Host", &host), ("Authorization", "Bearer member")],
            body,
        };
        handle_wire_bytes(&resource, request, NOW, &mut site.books)
    };
    let reply = ask("/media/v1/artifacts?name=large.bin", &bytes);
    assert_eq!(reply.status, 201);
    // No other route takes bytes that are no text.
    assert_eq!(ask("/mcp", &bytes).status, 400);
    let uploaded = serde_json::from_slice(reply.body.as_bytes()).unwrap();
    site.holds_only(&uploaded, &bytes);
}

#[test]
fn refusals_of_the_door_have_their_own_status() {
    let refused = |word: &str, why: &str| {
        let data = json!({"word": word, "why": why});
        let error = json!({"error": {"code": 1, "message": "refused", "data": data}});
        let result = json!({"result": {"answer": "refused", "word": word, "why": why}});
        let denied = classify_upload_answer(error).unwrap_err();
        assert_eq!(classify_upload_answer(result).unwrap_err(), denied);
        denied
    };
    for (word, denied) in [
        ("grant.missing_power", Denied::AccessDenied),
        ("gate.not_granted", Denied::AccessDenied),
        ("secret.content_holds_a_secret", Denied::AccessDenied),
        ("a.word_of_tomorrow", Denied::AccessDenied),
        ("artifacts.no_such_artifact", Denied::NotFound),
        ("artifacts.no_such_version", Denied::NotFound),
        ("gate.no_such_large_bytes", Denied::NotFound),
        ("artifacts.form_refused", Denied::BadRequest),
        ("artifacts.invalid_encoding", Denied::BadRequest),
        ("artifacts.version_refused", Denied::BadRequest),
        ("artifacts.unreadable", Denied::BadRequest),
        ("gate.large_bytes_over_bound", Denied::PayloadTooLarge),
        ("artifacts.over_ceiling", Denied::PayloadTooLarge),
        ("store.staging_not_written", Denied::InternalError),
    ] {
        assert_eq!(refused(word, "why"), denied, "{word}");
    }
    let stands = "the upload of large bytes stands at byte 4, and the piece begins at byte 5";
    assert_eq!(
        refused("store.staging_not_written", stands),
        Denied::Conflict
    );
    for unclear in [json!({}), json!({"result": {"answer": "held"}})] {
        assert_eq!(classify_upload_answer(unclear), Err(Denied::AccessDenied));
    }
}

#[test]
fn a_content_range_is_read_strictly() {
    let range = ContentRange::parse("bytes 5-9/*").unwrap();
    assert_eq!((range.start, range.len(), range.total), (5, 5, None));
    let range = ContentRange::parse("bytes 0-0/1").unwrap();
    assert_eq!((range.len(), range.total), (1, Some(1)));
    for bad in [
        "",
        "bytes",
        "bytes 5-9",
        "bytes 5/9",
        "bytes -9/10",
        "bytes 5-/10",
        "bytes 9-5/10",
        "bytes 5-9/9",
        "bytes 5-9/",
        "bytes  5-9/10",
        "bytes 5 - 9/10",
        "bytes 5-9/10 ",
        "bytes +5-9/10",
        "bytes 0x5-9/10",
        "items 5-9/10",
        "bytes */10",
        "bytes 5-9/*/",
        "bytes 0-18446744073709551615/*",
        "bytes 0-18446744073709551616/*",
        "bytes 0-1,3-4/10",
    ] {
        assert_eq!(ContentRange::parse(bad), None, "{bad:?}");
    }
}

#[test]
fn a_content_disposition_gives_its_file_name() {
    for (raw, name) in [
        ("attachment", None),
        ("attachment; size=5", None),
        ("attachment; filename=plain.txt", Some("plain.txt")),
        (
            "form-data; name=\"f\"; FileName=\"a;b=c \\\\ %22.txt\"",
            Some("a;b=c \\ \".txt"),
        ),
        (
            "attachment; filename=\"old.txt\"; filename*=UTF-8''na%C3%AFve.txt",
            Some("naïve.txt"),
        ),
        (
            "attachment; filename*=utf-8'en'x.txt ; filename=old.txt",
            Some("x.txt"),
        ),
        ("attachment; filename=\"\"", Some("")),
    ] {
        let found = disposition_filename(raw).unwrap();
        assert_eq!(found.as_deref(), name, "{raw}");
    }
    for bad in [
        "",
        "; filename=x",
        "attachment filename=x",
        "attachment;",
        "attachment; filename",
        "attachment; filename=",
        "attachment; filename=\"open",
        "attachment; filename=a b",
        "attachment; filename=a; filename=a",
        "attachment; filename*=latin1''x",
        "attachment; filename*=x",
        "attachment; filename=\"%00\"",
        "attachment; filename=\"%0a\"",
        "attachment; filename=\"%ff\"",
        "attachment; filename=\"50%\"",
    ] {
        assert_eq!(
            disposition_filename(bad),
            Err(Denied::BadRequest),
            "{bad:?}"
        );
    }
}

/// The pieces of a body read in steps of `step` bytes after `leftover`.
fn pieces(
    leftover: &[u8],
    tail: &[u8],
    framing: BodyFraming,
    step: usize,
) -> Result<Vec<Vec<u8>>, Denied> {
    let mut rest = tail;
    let mut fill = |dst: &mut [u8]| {
        let (now, later) = rest.split_at(rest.len().min(step).min(dst.len()));
        dst[..now.len()].copy_from_slice(now);
        rest = later;
        Ok(now.len())
    };
    let mut body = BodyStream::new(leftover, framing, 10, &mut fill);
    let mut pieces = Vec::new();
    while !body.is_complete() {
        let mut piece = b"of before".to_vec();
        body.read_piece(&mut piece, 4)?;
        pieces.push(piece);
    }
    Ok(pieces)
}

#[test]
fn a_body_is_read_in_full_pieces_with_either_framing() {
    let fixed = |wire: &[u8], len, step| pieces(wire, b"", BodyFraming::Fixed(len), step);
    assert_eq!(fixed(b"", 0, 1).unwrap(), Vec::<Vec<u8>>::new());
    // What follows the body is not its own.
    assert_eq!(fixed(b"0123456789", 8, 1).unwrap(), [b"0123", b"4567"]);
    assert_eq!(fixed(b"0123", 5, 1), Err(Denied::BadRequest));

    let wire = b"3\r\n012\r\n6;x=1\r\n345678\r\n1\r\n9\r\n0\r\n\r\n";
    for split in 0..=wire.len() {
        for step in [1, 3, 64] {
            let (leftover, tail) = wire.split_at(split);
            let read = pieces(leftover, tail, BodyFraming::Chunked, step).unwrap();
            assert_eq!(read, [&b"0123"[..], b"4567", b"89"], "{split} {step}");
        }
    }
    let chunked = |wire: &[u8]| pieces(b"", wire, BodyFraming::Chunked, 5);
    // A full last piece: one empty piece more tells the end.
    assert_eq!(
        chunked(b"4\r\n0123\r\n0\r\n\r\n").unwrap(),
        [&b"0123"[..], b""]
    );
    for bad in [
        &b"4\r\n012"[..],
        b"4\r\n01234\r\n0\r\n\r\n",
        b"2\r\n01\r\n0\r\nX-Trailer: 1\r\n\r\n",
        b"2\r\n01\r\n",
        b"zz\r\n",
    ] {
        assert_eq!(chunked(bad), Err(Denied::BadRequest), "{bad:?}");
    }
    // Over the bound of 10, in one chunk and in two: refused before the chunk is read.
    assert_eq!(chunked(b"b\r\n"), Err(Denied::PayloadTooLarge));
    assert_eq!(chunked(b"2\r\n01\r\n9\r\n"), Err(Denied::PayloadTooLarge));

    let mut lost = |_: &mut [u8]| Err(WireOutcome::Closed);
    let mut body = BodyStream::new(b"01", BodyFraming::Fixed(4), 10, &mut lost);
    assert!(body.read_piece(&mut Vec::new(), 4).is_err());
    assert!(body.is_closed() && !body.is_complete());
}

#[test]
fn http_upload_retains_expected_bytes_and_rejects_non_final_digests() {
    let mut site = Site::new();

    // Non-final requests carrying finish-only digest or target metadata are rejected (400),
    // never silently discarded.
    let zero_hex = "0".repeat(64);
    for (target, headers) in [
        (
            format!("{MEDIA_UPLOADS_PATH}?name=early.bin&expected_sha256={zero_hex}"),
            vec![],
        ),
        (
            MEDIA_UPLOADS_PATH.to_string(),
            vec![("X-Expected-Blake3", zero_hex.as_str())],
        ),
        (format!("{MEDIA_UPLOADS_PATH}?fork_from=1"), vec![]),
    ] {
        let refused = site.ask("POST", &target, "member", &headers, b"12345");
        assert_eq!(refused.status, 400, "{target} {headers:?}");
    }

    // Open with expected_bytes=10 (via query) and 5 bytes.
    let opened = site
        .ask(
            "POST",
            &format!("{MEDIA_UPLOADS_PATH}?expected_bytes=10"),
            "member",
            &[],
            b"12345",
        )
        .json(201);
    let url = opened["upload_url"].as_str().unwrap();

    // Conflicting Content-Range total (12 != 10) is refused with 400 (not 404).
    let conflict_total = site.ask(
        "PATCH",
        url,
        "member",
        &[("Content-Range", "bytes 5-9/12")],
        b"67890",
    );
    assert_eq!(conflict_total.status, 400);

    // Short finish omitting expected_bytes is refused with 400; upload stays intact at offset 5.
    let short_finish = site.ask(
        "PATCH",
        &format!("{url}?finish=1&name=ten.bin"),
        "member",
        &[("Upload-Offset", "5")],
        b"678",
    );
    assert_eq!(short_finish.status, 400);

    // Exact finish at 10 bytes omitting expected_bytes succeeds cleanly.
    let exact = site
        .ask(
            "PATCH",
            &format!("{url}?finish=1&name=ten.bin"),
            "member",
            &[("Upload-Offset", "5")],
            b"67890",
        )
        .json(201);
    site.holds_only(&exact["uploaded"], b"1234567890");
}
