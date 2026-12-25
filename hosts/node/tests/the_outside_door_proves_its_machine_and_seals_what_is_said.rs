//! End-to-end proofs of row `the-outside-door-proves-its-machine-and-seals-what-is-said` over the
//! live outside WebSocket door on a TCP place.

use core_base::fingerprint::{Id, Purpose};
use core_gate::call::HandedValue;
use core_gate::core_body::part_b::people;
use core_gate::open::Start;
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_machine::{KEY_WS_PLAIN_BEYOND_LOOPBACK, MachineId, PURPOSE_WS_DOOR_PROOF};
use core_pack_api::ActInput;
use core_people::{Challenge, InvitationId, PersonKind, Presented};
use core_secret::Keystore;
use host_node::door::ws_client::{
    ChannelBinding, MAX_GREETING_BYTES, SEALED_GREETING_VERSION, SealedGreeting, SealedStream,
    TLS_RECORD_HANDSHAKE, WS_DOOR_CANNOT_PROVE, WS_DOOR_MACHINE_MISMATCH,
    WS_PLAIN_BEYOND_LOOPBACK_REFUSED, Wire, WireRefusalLine, door_proof_message, refusal_word, sub,
    tls13_ring_provider,
};
use host_node::door::{
    INVITE_PROOF_HEADER, InviteLine, OwnKey, REFUSAL_HEADER, join_by_invite_line,
};
use proofs_host::program::{Home, PATIENCE, Seat, program_is};
use proofs_host::seats::Served;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{AlwaysResolvesServerRawPublicKeys, NoServerSessionStorage};
use rustls::sign::CertifiedKey;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::HandshakeError;
use tungstenite::handshake::client::Response as HttpClientResponse;
use tungstenite::handshake::machine::TryParse;
use tungstenite::http::StatusCode;

const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");
const IO_TIMEOUT: Duration = Duration::from_secs(30);

fn rooted_home() -> Home {
    program_is(PROGRAM);
    let home = Home::with(&[]);
    assert_eq!(home.status["rooted"], json!(true), "vault must be rooted");
    home
}

fn bind_beyond_loopback(home: &Home) -> String {
    home.set_machine("machine.ws_listen", json!({"Text": "0.0.0.0:0"}));
    let bound = home.ws_door();
    let addr: SocketAddr = bound.parse().expect("bound TCP SocketAddr");
    assert!(
        !addr.ip().is_loopback(),
        "machine.ws_listen=0.0.0.0:0 must bind a non-loopback place, got {bound}"
    );
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), addr.port()).to_string()
}

fn give_vault_powers(home: &Home, seat: &Seat, powers: &[&str]) {
    home.owner(
        "grant.give",
        json!({
            "holder": seat.holder(),
            "role": null,
            "powers": powers,
            "reach": "Vault",
            "kind": "Ordinary",
            "line_maxima": {},
            "widens": null,
        }),
    );
}

fn invite_by_link(home: &Home, label: &str) -> Value {
    home.owner_act(
        &Value::Null,
        "people.invite",
        json!({
            "kind": "Human",
            "label": label,
            "lasts": 86_400_000,
            "by_link": true,
            "asks_account": false,
        }),
    )
}

fn roster_count(home: &Home) -> usize {
    home.owner("people.read", Value::Null)["people"]
        .as_array()
        .expect("people.read people array")
        .len()
}

fn ephemeral_tls_server_config() -> Arc<ServerConfig> {
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 =
        ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).expect("ephemeral ed25519 key");
    let provider = tls13_ring_provider();
    let signing_key = provider
        .key_provider
        .load_private_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            pkcs8.as_ref().to_vec(),
        )))
        .expect("load ephemeral ed25519 key");
    let spki = signing_key.public_key().expect("ed25519 spki");
    let certified = CertifiedKey::new(
        vec![CertificateDer::from(spki.as_ref().to_vec())],
        signing_key,
    );
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("TLS 1.3")
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(Arc::new(
            certified,
        ))));
    config.session_storage = Arc::new(NoServerSessionStorage {});
    config.max_early_data_size = 0;
    config.send_tls13_tickets = 0;
    Arc::new(config)
}

fn accept_tls_server(
    mut stream: TcpStream,
    config: Arc<ServerConfig>,
) -> (StreamOwned<ServerConnection, TcpStream>, ChannelBinding) {
    let _ = stream.set_nodelay(true);
    stream
        .set_read_timeout(Some(IO_TIMEOUT))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(IO_TIMEOUT))
        .expect("write timeout");
    let mut conn = ServerConnection::new(config).expect("server conn");
    while conn.is_handshaking() {
        conn.complete_io(&mut stream).expect("server TLS handshake");
    }
    let binding = ChannelBinding::from_server(&conn).expect("server channel binding");
    (StreamOwned::new(conn, stream), binding)
}

fn read_greeting_line<R: BufRead>(reader: &mut R) -> Vec<u8> {
    let mut line = Vec::new();
    reader
        .take(MAX_GREETING_BYTES as u64)
        .read_until(b'\n', &mut line)
        .expect("read greeting line");
    assert!(line.ends_with(b"\n"), "incomplete greeting line");
    line
}

fn read_until_eof_or_close<R: Read>(reader: &mut R) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionAborted
                ) =>
            {
                break;
            }
            Err(err) => panic!("unexpected read error waiting for peer close: {err}"),
        }
    }
    out
}

fn read_http_head<R: Read>(reader: &mut R) -> Vec<u8> {
    let mut out = Vec::new();
    let mut byte = [0u8; 1];
    while !out.ends_with(b"\r\n\r\n") {
        let n = reader.read(&mut byte).expect("read HTTP byte");
        assert!(n > 0, "EOF before end of HTTP head: {out:?}");
        out.push(byte[0]);
        assert!(out.len() <= 32 * 1024, "HTTP head too large");
    }
    out
}

fn read_http_response<R: Read>(reader: &mut R) -> Vec<u8> {
    let mut out = read_http_head(reader);
    if let Ok(Some((_, resp))) = HttpClientResponse::try_parse(&out)
        && let Some(len) = resp
            .headers()
            .get("Content-Length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<usize>().ok())
        && len > 0
    {
        let mut body = vec![0u8; len];
        reader
            .read_exact(&mut body)
            .expect("read exact Content-Length body bytes");
        out.extend_from_slice(&body);
    }
    out
}

fn parse_http_answer(raw: &[u8]) -> (HttpClientResponse, Vec<u8>) {
    let (head_len, resp) = HttpClientResponse::try_parse(raw)
        .unwrap_or_else(|err| panic!("door HTTP answer failed HTTP/1.1 parse ({err}): {raw:?}"))
        .unwrap_or_else(|| panic!("door HTTP answer had incomplete HTTP head: {raw:?}"));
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
    let body = raw[head_len..].to_vec();
    if let Some(cl) = resp.headers().get("Content-Length") {
        let expected: usize = cl
            .to_str()
            .expect("Content-Length is ASCII")
            .parse()
            .expect("Content-Length is numeric");
        assert_eq!(
            body.len(),
            expected,
            "Content-Length ({expected}) must equal body bytes read ({})",
            body.len()
        );
    }
    (resp, body)
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn ws_call<S: Read + Write>(wire: &mut Wire<S>, key: &OwnKey, id: u64, req: &Value) -> Value {
    let bytes = wire
        .call_reply(key, id, req.to_string().as_bytes())
        .expect("WebSocket RPC reply");
    serde_json::from_slice(&bytes).expect("JSON-RPC reply")
}

#[derive(Clone, Copy)]
enum RelayGreetingMode {
    SignWithRelayKey,
    ForwardDoorGreetingVerbatim,
}

fn run_refused_relay_once(
    door_addr: String,
    mode: RelayGreetingMode,
) -> (String, thread::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind relay");
    let relay_addr = listener.local_addr().expect("relay addr").to_string();
    let relay_tls = ephemeral_tls_server_config();

    let handle = thread::spawn(move || {
        let (client_tcp, _) = listener.accept().expect("relay accepts client");
        let (mut client_tls, client_binding) = accept_tls_server(client_tcp, relay_tls);

        // Relay also opens its own TLS 1.3 channel to the real door.
        let (mut door_tls, door_binding) =
            SealedStream::connect_tcp(&door_addr, Some(IO_TIMEOUT)).expect("relay connects door");
        assert_ne!(
            client_binding, door_binding,
            "two independent TLS 1.3 channels must have distinct channel bindings"
        );
        let door_greeting_bytes = read_greeting_line(&mut door_tls);
        let door_greeting: SealedGreeting =
            serde_json::from_slice(&door_greeting_bytes).expect("parse door greeting");

        let sent_to_caller = match mode {
            RelayGreetingMode::SignWithRelayKey => {
                let mut relay_ks = Keystore::in_memory();
                let relay_h = relay_ks.generate();
                let relay_pub = relay_ks.public(&relay_h).expect("relay public key");
                assert_ne!(
                    MachineId::of_key(&relay_pub).0,
                    door_greeting.machine,
                    "relay key must differ from door machine id"
                );
                let msg = door_proof_message(
                    SEALED_GREETING_VERSION,
                    &client_binding,
                    &door_greeting.salt,
                    door_greeting.vault,
                    door_greeting.machine,
                    door_greeting.at,
                );
                let sig = relay_ks
                    .sign(&relay_h, PURPOSE_WS_DOOR_PROOF, &msg)
                    .expect("relay signs forged greeting");
                let forged = SealedGreeting {
                    door_key: relay_pub,
                    door_signature: sig,
                    ..door_greeting
                };
                format!("{}\n", serde_json::to_string(&forged).expect("json")).into_bytes()
            }
            RelayGreetingMode::ForwardDoorGreetingVerbatim => door_greeting_bytes,
        };

        client_tls
            .write_all(&sent_to_caller)
            .expect("relay writes greeting");
        client_tls.flush().expect("relay flushes greeting");

        // Capture every decrypted byte the caller sends (must be 0 bytes: caller refuses first).
        let received_from_caller = read_until_eof_or_close(&mut client_tls);
        drop(door_tls);
        received_from_caller
    });

    (relay_addr, handle)
}

#[test]
fn a_relay_with_keys_of_its_own_is_refused_by_the_caller_and_gets_no_proof_or_secret() {
    let home = rooted_home();
    let door_addr = bind_beyond_loopback(&home);
    let door_machine = home.machine_id();
    let mia = home.seat("mia");
    give_vault_powers(&home, &mia, &["memory.read"]);
    let mia_key = mia.key();

    let invited = invite_by_link(&home, "Bob");
    let bob_line = invited["invite_line"].as_str().expect("bob invite line");
    let bob_parsed = InviteLine::parse(bob_line).expect("parse bob line");
    let bob_secret = *bob_parsed.secret();
    let bob_secret_hex = core_base::hex::encode(&bob_secret);
    let initial_roster = roster_count(&home);

    for mode in [
        RelayGreetingMode::SignWithRelayKey,
        RelayGreetingMode::ForwardDoorGreetingVerbatim,
    ] {
        // 1. Standing caller refuses by the closed word; relay gets 0 bytes (no proof).
        let (relay_addr, relay_done) = run_refused_relay_once(door_addr.clone(), mode);
        let uri = format!("wss://{relay_addr}/door");
        let err = match Wire::connect_sealed_with_beat(
            &relay_addr,
            Some(IO_TIMEOUT),
            &uri,
            None,
            door_machine,
            &mia_key,
            None,
            None,
        ) {
            Ok(_) => panic!("standing caller must refuse relayed door"),
            Err(err) => err,
        };
        assert_eq!(
            refusal_word(&err),
            Some(WS_DOOR_MACHINE_MISMATCH),
            "expected closed mismatch word, got {err}"
        );
        let captured = relay_done.join().expect("relay thread");
        assert!(
            captured.is_empty(),
            "relay received {} bytes from standing caller before refusal: {captured:?}",
            captured.len()
        );
        assert!(!contains_bytes(&captured, b"X-Oneiron-Proof"));

        // 2. Invitee refuses by the closed word; relay gets 0 bytes (no proof, no secret); door admits nobody.
        let (relay_addr, relay_done) = run_refused_relay_once(door_addr.clone(), mode);
        let bob_keys = home.file(match mode {
            RelayGreetingMode::SignWithRelayKey => "bob-relay-own",
            RelayGreetingMode::ForwardDoorGreetingVerbatim => "bob-relay-fwd",
        });
        let inv_err = join_by_invite_line(bob_line, &bob_keys, Some(&relay_addr))
            .expect_err("invitee must refuse relayed door");
        assert_eq!(
            inv_err.word(),
            WS_DOOR_MACHINE_MISMATCH,
            "expected closed mismatch word, got {inv_err}"
        );
        let captured = relay_done.join().expect("relay thread");
        assert!(
            captured.is_empty(),
            "relay received {} bytes from invitee before refusal: {captured:?}",
            captured.len()
        );
        assert!(!contains_bytes(&captured, &bob_secret));
        assert!(!contains_bytes(&captured, bob_secret_hex.as_bytes()));
        assert!(!contains_bytes(&captured, INVITE_PROOF_HEADER.as_bytes()));
        assert_eq!(roster_count(&home), initial_roster, "door admitted nobody");
    }
}

fn run_forwarding_relay_once(door_addr: String) -> (String, thread::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind relay");
    let relay_addr = listener.local_addr().expect("relay addr").to_string();
    let relay_tls = ephemeral_tls_server_config();

    let handle = thread::spawn(move || {
        let (client_tcp, _) = listener.accept().expect("relay accepts client");
        let (mut client_tls, client_binding) = accept_tls_server(client_tcp, relay_tls);

        let (mut door_tls, door_binding) =
            SealedStream::connect_tcp(&door_addr, Some(IO_TIMEOUT)).expect("relay connects door");
        assert_ne!(client_binding, door_binding);

        // Forward real door's greeting verbatim onto C1.
        let greeting_bytes = read_greeting_line(&mut door_tls);
        client_tls
            .write_all(&greeting_bytes)
            .expect("relay writes greeting to client");
        client_tls.flush().expect("relay flushes greeting");

        // Read the Check-2-skipping caller's HTTP upgrade (with its proof) from C1 and relay to C2.
        let upgrade_req = read_http_head(&mut client_tls);
        door_tls
            .write_all(&upgrade_req)
            .expect("relay forwards upgrade to door");
        door_tls.flush().expect("relay flushes upgrade");

        // Capture the real door's response and return it to client and caller.
        let door_resp = read_http_response(&mut door_tls);
        let _ = client_tls.write_all(&door_resp);
        let _ = client_tls.flush();
        door_resp
    });

    (relay_addr, handle)
}

#[test]
fn a_relayed_caller_that_skips_the_doors_proof_admits_nobody() {
    let home = rooted_home();
    let door_addr = bind_beyond_loopback(&home);
    let mia = home.seat("mia");
    give_vault_powers(&home, &mia, &["memory.read"]);
    let mia_key = mia.key();

    let invited = invite_by_link(&home, "Bob");
    let bob_line = InviteLine::parse(invited["invite_line"].as_str().expect("bob line"))
        .expect("parse bob line");
    let initial_roster = roster_count(&home);

    // 1. Standing caller intentionally skips Check 2 over the relay; its channel-bound proof is for
    //    C1, so forwarding it to C2 must be refused with HTTP 401 by the door.
    {
        let (relay_addr, relay_done) = run_forwarding_relay_once(door_addr.clone());
        let (mut tls, binding_1) = SealedStream::connect_tcp(&relay_addr, Some(IO_TIMEOUT))
            .expect("client connects relay");
        let greeting_bytes = read_greeting_line(&mut tls);
        let greeting: SealedGreeting =
            serde_json::from_slice(&greeting_bytes).expect("parse greeting");

        // Skip Check 2 deliberately; derive challenge from C1's channel binding and sign it.
        let challenge_c1 = Challenge {
            vault: greeting.vault,
            machine: greeting.machine,
            nonce: binding_1.challenge_nonce(&greeting.salt),
            at: greeting.at,
        };
        let caller = mia_key
            .prove_sealed(&challenge_c1, &binding_1)
            .expect("mia signs C1 sealed challenge");
        let proof_hex = core_base::hex::encode(&serde_json::to_vec(&caller).expect("caller json"));
        let ws_key = format!("{}==", "A".repeat(22));
        let req = format!(
            "GET /door HTTP/1.1\r\n\
             Host: {relay_addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {ws_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             X-Oneiron-Proof: {proof_hex}\r\n\
             \r\n"
        );
        tls.write_all(req.as_bytes()).expect("send relayed proof");
        tls.flush().expect("flush relayed proof");
        let _ = read_until_eof_or_close(&mut tls);

        let door_resp = relay_done.join().expect("relay thread");
        let (parsed, body) = parse_http_answer(&door_resp);
        assert_eq!(
            parsed.status(),
            StatusCode::UNAUTHORIZED,
            "relayed standing proof must be refused with HTTP 401"
        );
        assert!(body.is_empty());
        assert!(!parsed.headers().contains_key("Upgrade"));
        assert!(!parsed.headers().contains_key("Sec-WebSocket-Accept"));
    }

    // 2. Invitee intentionally skips Check 2 over the relay; its relayed InviteeProof admits nobody.
    {
        let (relay_addr, relay_done) = run_forwarding_relay_once(door_addr.clone());
        let bob_keys = home.file("bob-skip-check2");
        let bob_key = OwnKey::make(&bob_keys).expect("bob key");
        let (mut tls, binding_1) = SealedStream::connect_tcp(&relay_addr, Some(IO_TIMEOUT))
            .expect("invitee connects relay");
        let greeting_bytes = read_greeting_line(&mut tls);
        let greeting: SealedGreeting =
            serde_json::from_slice(&greeting_bytes).expect("parse greeting");

        let challenge_c1 = Challenge {
            vault: greeting.vault,
            machine: greeting.machine,
            nonce: binding_1.challenge_nonce(&greeting.salt),
            at: greeting.at,
        };
        let signature = bob_key
            .prove_invitee_sealed(&challenge_c1, &bob_line.invitation(), &binding_1)
            .expect("bob signs C1 sealed invitee challenge");
        let proof = host_node::door::invite::InviteeProof {
            invitation: bob_line.invitation(),
            secret: *bob_line.secret(),
            key: bob_key.public(),
            signature,
        };
        let proof_hex = core_base::hex::encode(&serde_json::to_vec(&proof).expect("proof json"));
        let ws_key = format!("{}==", "A".repeat(22));
        let req = format!(
            "GET /door HTTP/1.1\r\n\
             Host: {relay_addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {ws_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             {INVITE_PROOF_HEADER}: {proof_hex}\r\n\
             \r\n"
        );
        tls.write_all(req.as_bytes())
            .expect("send relayed invitee proof");
        tls.flush().expect("flush relayed invitee proof");
        let _ = read_until_eof_or_close(&mut tls);

        let door_resp = relay_done.join().expect("relay thread");
        let (parsed, body) = parse_http_answer(&door_resp);
        assert_eq!(
            parsed.status(),
            StatusCode::UNAUTHORIZED,
            "relayed invitee proof must be refused with HTTP 401"
        );
        assert!(body.is_empty());
        assert!(!parsed.headers().contains_key("Upgrade"));
        assert!(!parsed.headers().contains_key("Sec-WebSocket-Accept"));
        assert_eq!(
            roster_count(&home),
            initial_roster,
            "relayed invitee proof must admit nobody"
        );
    }

    // 3. Direct (non-relayed) sealed connection for Mia still succeeds cleanly.
    let mut direct = home.connect_ws_sealed(&mia, &door_addr, None);
    let reply = ws_call(
        &mut direct,
        &mia_key,
        1,
        &json!({"verb": "people.read_own", "args": null, "call": "direct-after-relay"}),
    );
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
    assert_eq!(reply["result"]["output"], mia.id);
    direct.close().expect("close direct wire");
}

#[test]
fn the_bytes_of_a_sealed_connection_hold_no_secret_and_no_call_text() {
    let home = rooted_home();
    let door_addr = bind_beyond_loopback(&home);
    let door_machine = home.machine_id();
    home.never_ask();

    let invited = invite_by_link(&home, "Cleo");
    let cleo_line = invited["invite_line"]
        .as_str()
        .expect("cleo line")
        .to_owned();
    let cleo_parsed = InviteLine::parse(&cleo_line).expect("parse cleo line");
    let secret = *cleo_parsed.secret();
    let secret_hex = core_base::hex::encode(&secret);
    let secret_hex_upper = secret_hex.to_ascii_uppercase();
    let call_sentinel = "cobalt-cedar-sealed-call-sentinel-739104";

    // Passive TCP wire-tap recording every raw byte carried in either direction across 2 sessions.
    let tap_listener = TcpListener::bind("127.0.0.1:0").expect("bind tap");
    let tap_addr = tap_listener.local_addr().expect("tap addr").to_string();
    let captured = Arc::new(Mutex::new(Vec::<u8>::new()));
    let captured_bg = Arc::clone(&captured);
    let door_addr_bg = door_addr.clone();
    let tap_thread = thread::spawn(move || {
        for _ in 0..2 {
            let (mut client_sock, _) = tap_listener.accept().expect("tap accept");
            let mut server_sock = TcpStream::connect(&door_addr_bg).expect("tap connect door");
            let _ = client_sock.set_nodelay(true);
            let _ = server_sock.set_nodelay(true);
            let mut c_read = client_sock.try_clone().expect("clone c");
            let mut s_write = server_sock.try_clone().expect("clone s");
            let cap_c2s = Arc::clone(&captured_bg);
            let c2s = thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = c_read.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    cap_c2s.lock().unwrap().extend_from_slice(&buf[..n]);
                    if s_write.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
                let _ = s_write.shutdown(Shutdown::Write);
            });
            let cap_s2c = Arc::clone(&captured_bg);
            let mut buf = [0u8; 4096];
            while let Ok(n) = server_sock.read(&mut buf) {
                if n == 0 {
                    break;
                }
                cap_s2c.lock().unwrap().extend_from_slice(&buf[..n]);
                if client_sock.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
            let _ = client_sock.shutdown(Shutdown::Write);
            c2s.join().expect("c2s join");
        }
    });

    // Session 1: invitee joins through the wire-tap over TLS 1.3.
    let cleo_keys = home.file("cleo-keys");
    let joined =
        join_by_invite_line(&cleo_line, &cleo_keys, Some(&tap_addr)).expect("cleo joins sealed");
    assert_eq!(json!(joined.person), invited["output"]["person"]);

    // Session 2: standing bound caller sends a call with known text through the wire-tap.
    home.give(
        json!({"kind": "Person", "id": invited["output"]["person"]}),
        &["memory.read", "memory.write"],
    );
    let cleo_key = OwnKey::open(&cleo_keys).expect("cleo key");
    let mut wire = Wire::connect_sealed_with_beat(
        &tap_addr,
        Some(IO_TIMEOUT),
        &format!("wss://{tap_addr}/door"),
        None,
        door_machine,
        &cleo_key,
        None,
        None,
    )
    .expect("cleo sealed wire");
    let put_reply = ws_call(
        &mut wire,
        &cleo_key,
        1,
        &json!({
            "verb": "memory.put_record",
            "args": {
                "kind": "memory.record",
                "text": call_sentinel,
                "fields": {},
                "source": "Observed",
                "level": 0,
                "written_from": [],
                "origin": b"sealed-origin".to_vec(),
            },
            "place": home.place,
            "call": "cleo-sealed-write",
        }),
    );
    assert_eq!(put_reply["result"]["answer"], "done", "{put_reply}");
    let read_reply = ws_call(
        &mut wire,
        &cleo_key,
        2,
        &json!({
            "verb": "people.read_own",
            "args": null,
            "place": home.place,
            "call": "cleo-sealed-read",
        }),
    );
    assert_eq!(read_reply["result"]["answer"], "done", "{read_reply}");
    assert_eq!(read_reply["result"]["output"], invited["output"]["person"]);
    wire.close().expect("close cleo wire");

    tap_thread.join().expect("tap thread finishes cleanly");
    let wire_bytes = captured.lock().unwrap();
    assert!(
        wire_bytes.len() > 256,
        "expected captured TLS traffic, got {} bytes",
        wire_bytes.len()
    );
    assert_eq!(
        wire_bytes[0], TLS_RECORD_HANDSHAKE,
        "sealed connection must begin with TLS handshake record"
    );
    for (label, forbidden) in [
        ("raw secret", &secret[..]),
        ("hex secret", secret_hex.as_bytes()),
        ("upper hex secret", secret_hex_upper.as_bytes()),
        ("invite line", cleo_line.as_bytes()),
        ("known call text", call_sentinel.as_bytes()),
        ("invite header", INVITE_PROOF_HEADER.as_bytes()),
        ("standing header", b"X-Oneiron-Proof"),
        ("accept verb", b"people.accept_invite"),
        ("put_record verb", b"memory.put_record"),
        ("HTTP GET", b"GET /door"),
    ] {
        assert!(
            !contains_bytes(&wire_bytes, forbidden),
            "sealed wire bytes leaked {label}"
        );
    }
}

#[test]
fn an_invitee_at_another_machines_door_refuses_before_the_secret_leaves() {
    let home_m = rooted_home();
    let home_other = Home::of_its_own(&[]);
    let addr_m = bind_beyond_loopback(&home_m);
    let addr_other = bind_beyond_loopback(&home_other);
    assert_ne!(
        home_m.machine_id(),
        home_other.machine_id(),
        "two independent hosts must have distinct machine ids"
    );

    let invited = invite_by_link(&home_m, "Dana");
    let line_m = invited["invite_line"]
        .as_str()
        .expect("dana line")
        .to_owned();
    let parsed_m = InviteLine::parse(&line_m).expect("parse dana line");
    assert_eq!(parsed_m.machine(), home_m.machine_id());
    let roster_m_before = roster_count(&home_m);
    let roster_other_before = roster_count(&home_other);

    // 1. Line naming machine M presented to another real machine's door: refused by closed word.
    let dana_keys_other = home_m.file("dana-other");
    let err = join_by_invite_line(&line_m, &dana_keys_other, Some(&addr_other))
        .expect_err("invitee must refuse another machine's door");
    assert_eq!(
        err.word(),
        WS_DOOR_MACHINE_MISMATCH,
        "expected closed mismatch word, got {err}"
    );
    assert_eq!(roster_count(&home_m), roster_m_before);
    assert_eq!(roster_count(&home_other), roster_other_before);

    // 2. Prove zero decrypted bytes (so zero secret bytes, even inside TLS) leave the invitee
    //    after receiving another machine's signed greeting.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind recording door");
    let rec_addr = listener.local_addr().expect("rec addr").to_string();
    let rec_tls = ephemeral_tls_server_config();
    let vault_m = parsed_m.vault();
    let rec_thread = thread::spawn(move || {
        let (tcp, _) = listener.accept().expect("accept invitee");
        let (mut tls, binding) = accept_tls_server(tcp, rec_tls);
        let mut ks = Keystore::in_memory();
        let h = ks.generate();
        let other_pub = ks.public(&h).expect("other pub");
        let other_machine = MachineId::of_key(&other_pub).0;
        let salt = [0x99u8; 32];
        let at = core_rows::scope::Moment(1_700_000_000_000);
        let msg = door_proof_message(
            SEALED_GREETING_VERSION,
            &binding,
            &salt,
            vault_m,
            other_machine,
            at,
        );
        let sig = ks
            .sign(&h, PURPOSE_WS_DOOR_PROOF, &msg)
            .expect("other machine signs greeting");
        let greeting = SealedGreeting {
            version: SEALED_GREETING_VERSION,
            vault: vault_m,
            machine: other_machine,
            at,
            salt,
            door_key: other_pub,
            door_signature: sig,
        };
        writeln!(tls, "{}", serde_json::to_string(&greeting).expect("json"))
            .expect("write greeting");
        tls.flush().expect("flush greeting");
        read_until_eof_or_close(&mut tls)
    });

    let dana_keys_rec = home_m.file("dana-rec");
    let err_rec = join_by_invite_line(&line_m, &dana_keys_rec, Some(&rec_addr))
        .expect_err("invitee must refuse recording wrong-machine door");
    assert_eq!(err_rec.word(), WS_DOOR_MACHINE_MISMATCH);
    let decrypted_received = rec_thread.join().expect("recording door thread");
    assert!(
        decrypted_received.is_empty(),
        "invitee sent {} bytes to another machine's door before refusing: {decrypted_received:?}",
        decrypted_received.len()
    );

    // 3. The same line still succeeds at machine M's own door.
    let dana_keys_m = home_m.file("dana-real");
    let joined = join_by_invite_line(&line_m, &dana_keys_m, Some(&addr_m))
        .expect("line joins cleanly at machine M's door");
    assert_eq!(json!(joined.person), invited["output"]["person"]);
    assert_eq!(roster_count(&home_m), roster_m_before + 1);
}

#[test]
fn a_plain_caller_beyond_loopback_is_refused_by_a_word_naming_the_setting_and_admitted_with_it() {
    let home = rooted_home();
    let setting_key = KEY_WS_PLAIN_BEYOND_LOOPBACK;
    let setting_name = setting_key.as_str();
    assert_eq!(setting_name, "machine.ws_plain_beyond_loopback");

    // 1. Setting defaults to false and is Risky (non-owner with setting.set cannot enable it).
    let read = home.owner("setting.read", json!(setting_name));
    assert_eq!(read["value"], json!({"Bool": false}));
    assert_eq!(read["mark"], json!("Risky"));

    let mia = home.seat("mia");
    give_vault_powers(&home, &mia, &["memory.read", "setting.set"]);
    let mia_key = mia.key();

    let non_owner_set = home.call_as(
        &mia,
        &Value::Null,
        "setting.set",
        json!({
            "key": setting_name,
            "place": {"Machine": home.status["machine"]},
            "value": {"Bool": true},
        }),
    );
    assert!(
        non_owner_set.get("error").is_some(),
        "non-owner must be refused setting risky {setting_name}: {non_owner_set}"
    );

    // 2. On loopback (default), a plain caller is still admitted unchanged.
    let loopback_addr = home.ws_door();
    let mut loopback_wire = home.connect_ws(&mia, &loopback_addr, None);
    let loopback_reply = ws_call(
        &mut loopback_wire,
        &mia_key,
        1,
        &json!({"verb": "people.read_own", "args": null, "call": "loopback-plain"}),
    );
    assert_eq!(loopback_reply["result"]["answer"], "done");
    assert_eq!(loopback_reply["result"]["output"], mia.id);
    loopback_wire.close().expect("close loopback wire");

    // 3. Move listener to a non-loopback TCP place (`0.0.0.0:0`): plain is refused by default
    //    with a word naming the Setting, while sealed TLS 1.3 is admitted.
    let beyond_addr = bind_beyond_loopback(&home);
    assert!(
        WS_PLAIN_BEYOND_LOOPBACK_REFUSED.contains("ws_plain_beyond_loopback"),
        "closed word must name the setting: {WS_PLAIN_BEYOND_LOOPBACK_REFUSED}"
    );

    // 3a. Plain standing caller refused by closed word naming the Setting.
    {
        let stream = TcpStream::connect(&beyond_addr).expect("connect plain");
        stream.set_read_timeout(Some(IO_TIMEOUT)).expect("timeout");
        stream.set_write_timeout(Some(IO_TIMEOUT)).expect("timeout");
        let uri = format!("ws://{beyond_addr}/door");
        let err = match Wire::open_with_options(stream, &uri, None, &mia_key, None) {
            Ok(_) => panic!("plain standing caller beyond loopback must be refused"),
            Err(err) => err,
        };
        assert_eq!(
            refusal_word(&err),
            Some(WS_PLAIN_BEYOND_LOOPBACK_REFUSED),
            "expected setting refusal word, got {err}"
        );
        assert!(
            err.to_string().contains(setting_name),
            "refusal must name {setting_name}, got: {err}"
        );
    }

    // 3b. Plain invitee (`ws://...`) refused by closed word naming the Setting.
    let invited = invite_by_link(&home, "Eli");
    let eli_line = invited["invite_line"].as_str().expect("eli line");
    let eli_keys = home.file("eli-keys");
    let plain_ws_uri = format!("ws://{beyond_addr}/door");
    let inv_err = join_by_invite_line(eli_line, &eli_keys, Some(&plain_ws_uri))
        .expect_err("plain ws:// invitee beyond loopback must be refused");
    assert_eq!(inv_err.word(), WS_PLAIN_BEYOND_LOOPBACK_REFUSED);
    assert!(
        inv_err.why().contains(setting_name),
        "invitee refusal must name {setting_name}, got: {inv_err}"
    );

    // 3c. Raw HTTP client speaking immediately beyond loopback gets HTTP 403 naming the Setting.
    {
        let mut raw = TcpStream::connect(&beyond_addr).expect("connect raw");
        raw.set_read_timeout(Some(IO_TIMEOUT)).expect("timeout");
        raw.set_write_timeout(Some(IO_TIMEOUT)).expect("timeout");
        let ws_key = format!("{}==", "A".repeat(22));
        let req = format!(
            "GET /door HTTP/1.1\r\n\
             Host: {beyond_addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {ws_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             \r\n"
        );
        raw.write_all(req.as_bytes()).expect("write raw GET");
        raw.flush().expect("flush raw GET");
        let raw_resp = read_until_eof_or_close(&mut raw);
        let (parsed, body) = parse_http_answer(&raw_resp);
        assert_eq!(
            parsed.status(),
            StatusCode::FORBIDDEN,
            "expected HTTP 403 for raw plain beyond loopback"
        );
        assert!(!parsed.headers().contains_key("Upgrade"));
        assert!(!parsed.headers().contains_key("Sec-WebSocket-Accept"));
        assert_eq!(
            parsed
                .headers()
                .get(REFUSAL_HEADER)
                .and_then(|v| v.to_str().ok()),
            Some(WS_PLAIN_BEYOND_LOOPBACK_REFUSED),
            "missing refusal header"
        );
        let body_text = String::from_utf8(body).expect("UTF-8 refusal body");
        assert!(
            !body_text.starts_with(char::is_whitespace),
            "refusal body must have no leading space: {body_text:?}"
        );
        assert!(
            body_text.contains(setting_name),
            "missing setting name in refusal body: {body_text:?}"
        );
    }

    // 3d. Sealed caller on the exact same non-loopback listener IS admitted with Setting off.
    {
        let mut sealed = home.connect_ws_sealed(&mia, &beyond_addr, None);
        let reply = ws_call(
            &mut sealed,
            &mia_key,
            1,
            &json!({"verb": "people.read_own", "args": null, "call": "beyond-sealed"}),
        );
        assert_eq!(reply["result"]["answer"], "done");
        assert_eq!(reply["result"]["output"], mia.id);
        sealed.close().expect("close sealed");
    }

    // 4. Enable `machine.ws_plain_beyond_loopback = true` live (no restart): plain is admitted!
    home.set_machine(setting_name, json!({"Bool": true}));
    {
        let mut plain = home.connect_ws(&mia, &beyond_addr, None);
        let reply = ws_call(
            &mut plain,
            &mia_key,
            1,
            &json!({"verb": "people.read_own", "args": null, "call": "beyond-plain-allowed"}),
        );
        assert_eq!(reply["result"]["answer"], "done");
        assert_eq!(reply["result"]["output"], mia.id);
        plain.close().expect("close plain");
    }
    let joined = join_by_invite_line(eli_line, &eli_keys, Some(&plain_ws_uri))
        .expect("plain invitee admitted when setting is enabled");
    assert_eq!(json!(joined.person), invited["output"]["person"]);

    // 5. Turn the Setting off live again: plain is refused again immediately.
    home.set_machine(setting_name, json!({"Bool": false}));
    let stream = TcpStream::connect(&beyond_addr).expect("connect plain after disable");
    stream.set_read_timeout(Some(IO_TIMEOUT)).expect("timeout");
    stream.set_write_timeout(Some(IO_TIMEOUT)).expect("timeout");
    let err = match Wire::open_with_options(
        stream,
        &format!("ws://{beyond_addr}/door"),
        None,
        &mia_key,
        None,
    ) {
        Ok(_) => panic!("plain caller must be refused once setting is turned back off"),
        Err(err) => err,
    };
    assert_eq!(refusal_word(&err), Some(WS_PLAIN_BEYOND_LOOPBACK_REFUSED));
}

#[test]
fn a_sealed_bound_caller_calls_and_is_pushed_and_check_bound_still_closes_it() {
    let home = rooted_home();
    let beyond_addr = bind_beyond_loopback(&home);
    let mia = home.seat("mia");
    give_vault_powers(&home, &mia, &["memory.read", "memory.write"]);
    let mia_key = mia.key();

    // Open two sealed wires for Mia: one for RPC + live subscription push, one for direct
    // `check_bound` closure on RPC after revocation.
    let mut sub_wire = home.connect_ws_sealed(&mia, &beyond_addr, Some("https://app.example"));
    let mut rpc_wire = home.connect_ws_sealed(&mia, &beyond_addr, None);

    // 1. One call over the sealed bound connection.
    let call_reply = ws_call(
        &mut sub_wire,
        &mia_key,
        1,
        &json!({"verb": "people.read_own", "args": null, "call": "sealed-bound-call"}),
    );
    assert_eq!(call_reply["result"]["answer"], "done", "{call_reply}");
    assert_eq!(call_reply["result"]["output"], mia.id);

    // 2. Open a live subscription and receive both the initial snapshot and one live push.
    let sub_req = json!({"verb": "people.read", "args": null}).to_string();
    sub_wire
        .open_sub(&mia_key, 1, sub_req.as_bytes())
        .expect("open people.read sub over sealed wire");
    let init = match sub_wire
        .next_timeout(PATIENCE)
        .expect("initial sub snapshot")
    {
        Some(sub::Event::Sub(update)) => update.json().expect("initial sub json"),
        other => panic!("expected Sub snapshot, got {other:?}"),
    };
    assert_eq!(init["result"]["answer"], "done", "{init}");
    let init_count = init["result"]["output"]["people"]
        .as_array()
        .expect("initial people array")
        .len();

    let nora = home.seat("nora");
    let pushed = match sub_wire.next_timeout(PATIENCE).expect("pushed sub update") {
        Some(sub::Event::Sub(update)) => update.json().expect("pushed sub json"),
        other => panic!("expected Sub push, got {other:?}"),
    };
    assert_eq!(pushed["result"]["answer"], "done", "{pushed}");
    let pushed_people = pushed["result"]["output"]["people"]
        .as_array()
        .expect("pushed people array");
    assert_eq!(pushed_people.len(), init_count + 1);
    assert!(
        pushed_people.iter().any(|p| p[0] == nora.id),
        "live push over sealed wire must include Nora: {pushed}"
    );

    // 3. Revoke Mia's key: both the subscribed wire and the RPC wire close when her key no longer
    //    speaks (`check_bound`).
    home.owner(
        "people.remove_key",
        json!({"person": mia.id, "key": mia_key.public()}),
    );

    // Subscribed wire receives `people.key_not_bound` push and then closes.
    let revoked_sub = match sub_wire
        .next_timeout(PATIENCE)
        .expect("revoked key sub push")
    {
        Some(sub::Event::Sub(update)) => update.json().expect("revoked sub json"),
        other => panic!("expected revoked Sub push, got {other:?}"),
    };
    assert_eq!(
        revoked_sub["error"]["data"]["word"], "people.key_not_bound",
        "{revoked_sub}"
    );
    let sub_closed = sub_wire
        .next_timeout(PATIENCE)
        .expect_err("subscribed sealed wire closes after revocation");
    assert_eq!(sub_closed.kind(), io::ErrorKind::UnexpectedEof);

    // Unsubscribed RPC wire hits `Gate::check_bound` directly, answers `people.key_not_bound`,
    // and closes the connection.
    let revoked_rpc = ws_call(
        &mut rpc_wire,
        &mia_key,
        2,
        &json!({"verb": "people.read_own", "args": null, "call": "sealed-after-revoke"}),
    );
    assert_eq!(
        revoked_rpc["error"]["data"]["word"], "people.key_not_bound",
        "{revoked_rpc}"
    );
    let rpc_closed = rpc_wire
        .next_timeout(PATIENCE)
        .expect_err("RPC sealed wire closes after check_bound refusal");
    assert_eq!(rpc_closed.kind(), io::ErrorKind::UnexpectedEof);

    // A fresh sealed connection attempt with the revoked key is refused at upgrade.
    let reconnect = Wire::connect_sealed_with_beat(
        &beyond_addr,
        Some(IO_TIMEOUT),
        &format!("wss://{beyond_addr}/door"),
        None,
        home.machine_id(),
        &mia_key,
        None,
        None,
    );
    assert!(
        reconnect.is_err(),
        "revoked key must not open a new sealed connection"
    );
}

/// Wraps a TCP stream so a test can arm a byte counter immediately after the TLS 1.3 handshake
/// finishes, proving zero application bytes (no caller proof, secret, or HTTP upgrade) leave the
/// client when the door's greeting fails Check 2 or refuses with a closed word.
struct CountAfterHandshake {
    inner: TcpStream,
    counting: Arc<AtomicBool>,
    bytes_written: Arc<AtomicUsize>,
}

impl Read for CountAfterHandshake {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Write for CountAfterHandshake {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.counting.load(Ordering::SeqCst) {
            self.bytes_written.fetch_add(buf.len(), Ordering::SeqCst);
        }
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn connect_counting_tls(
    addr: &str,
) -> (
    SealedStream<CountAfterHandshake>,
    ChannelBinding,
    Arc<AtomicBool>,
    Arc<AtomicUsize>,
) {
    let tcp = TcpStream::connect(addr).expect("connect outside door");
    let _ = tcp.set_nodelay(true);
    tcp.set_read_timeout(Some(IO_TIMEOUT))
        .expect("read timeout");
    tcp.set_write_timeout(Some(IO_TIMEOUT))
        .expect("write timeout");
    let counting = Arc::new(AtomicBool::new(false));
    let bytes_written = Arc::new(AtomicUsize::new(0));
    let wrapped = CountAfterHandshake {
        inner: tcp,
        counting: Arc::clone(&counting),
        bytes_written: Arc::clone(&bytes_written),
    };
    let (tls, binding) = SealedStream::connect(wrapped).expect("TLS 1.3 handshake");
    counting.store(true, Ordering::SeqCst);
    (tls, binding, counting, bytes_written)
}

#[test]
fn a_vault_with_no_root_yet_proves_its_own_machine_at_the_sealed_door() {
    let mut unrooted = Served::opening_bare(|o| o.start = Start::NoRootYet);
    assert_eq!(unrooted.status["rooted"], json!(false));
    assert!(unrooted.status["vault"].is_null());
    let machine_id = unrooted.machine_id();
    let commit_before = unrooted.status["commit"]
        .as_u64()
        .expect("unrooted commit seq");
    let ws_addr = unrooted.ws_door();

    // 1. Direct Check 2 against the live unrooted door: passes for this machine's id, writes
    //    nothing to the store, and refuses another machine id.
    let (mut tls, binding) =
        SealedStream::connect_tcp(&ws_addr, Some(IO_TIMEOUT)).expect("sealed connect unrooted");
    let greeting_line = read_greeting_line(&mut tls);
    let greeting: SealedGreeting =
        serde_json::from_slice(&greeting_line).expect("unrooted door sends SealedGreeting");
    let proved = greeting
        .verify(machine_id, &binding)
        .expect("unrooted door passes Check 2 for its own machine id");
    assert_eq!(proved.challenge().machine, machine_id);
    assert!(proved.challenge().vault.is_none());
    assert_eq!(MachineId::of_key(&proved.door_key()).0, machine_id);
    drop(tls);
    assert_eq!(
        unrooted.ask("status", json!({}))["result"]["commit"].as_u64(),
        Some(commit_before),
        "proving the outside door writes nothing to the store"
    );

    let mut ks = Keystore::in_memory();
    let other_handle = ks.generate();
    let other_machine = MachineId::of_key(&ks.public(&other_handle).expect("other pub")).0;
    assert_ne!(other_machine, machine_id);
    let mismatch = greeting
        .verify(other_machine, &binding)
        .err()
        .expect("Check 2 refuses another machine id");
    assert_eq!(mismatch.word(), WS_DOOR_MACHINE_MISMATCH);

    // 2. A sealed caller pinning another machine id refuses before sending a single byte after the
    //    TLS 1.3 handshake (both standing caller and invitee caller).
    let caller_key = OwnKey::make(&unrooted.file("caller-keys")).expect("caller key");
    let uri = format!("wss://{ws_addr}/door");
    let (tls, binding, _counting, written) = connect_counting_tls(&ws_addr);
    let err = match Wire::open_sealed_stream(
        tls,
        binding,
        &uri,
        None,
        other_machine,
        &caller_key,
        None,
        None,
    ) {
        Ok(_) => panic!("standing caller pinning another machine id must be refused"),
        Err(err) => err,
    };
    assert_eq!(refusal_word(&err), Some(WS_DOOR_MACHINE_MISMATCH), "{err}");
    assert_eq!(
        written.load(Ordering::SeqCst),
        0,
        "standing caller must send zero bytes after TLS handshake when pinning another machine"
    );

    let wrong_invite = InviteLine::new(
        None,
        None,
        other_machine,
        InvitationId(Id::of(Purpose::new("test.unrooted"), &[b"wrong-machine"])),
        [0x55u8; 32],
    );
    let (tls, binding, _counting, written_inv) = connect_counting_tls(&ws_addr);
    let inv_err = match Wire::open_as_invitee_sealed_stream(
        tls,
        binding,
        &uri,
        &caller_key,
        &wrong_invite,
        None,
    ) {
        Ok(_) => panic!("invitee pinning another machine id must be refused"),
        Err(err) => err,
    };
    assert_eq!(inv_err.word(), WS_DOOR_MACHINE_MISMATCH, "{inv_err}");
    assert_eq!(
        written_inv.load(Ordering::SeqCst),
        0,
        "invitee must send zero bytes after TLS handshake when pinning another machine"
    );

    // 3. Invite a person in the unrooted vault and complete both the sealed invitee join and a
    //    sealed standing call pinning this machine's id.
    let (invited_person, line) = {
        let host = unrooted.stop();
        let args = people::InviteArgs {
            kind: PersonKind::Human,
            label: "Nora".to_owned(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let input = ActInput {
            args: postcard::to_allocvec(&args).expect("invite args encode"),
            ..ActInput::default()
        }
        .encode();
        let CallAnswer::Done { output, .. } = host.call(CallReq {
            call: CallId::of(&[b"unrooted-sealed-door-invite"]),
            verb: people::INVITE,
            input,
            presented: Presented::OneMachine,
            for_whom: None,
            place: core_vault::log::log_place(),
        }) else {
            panic!("unrooted people.invite must succeed");
        };
        let handed: HandedValue = postcard::from_bytes(&output).expect("HandedValue");
        let invited: people::Invited = postcard::from_bytes(&handed.answer).expect("Invited");
        let secret: [u8; 32] = handed.value.try_into().expect("32-byte secret");
        let line = InviteLine::new(None, None, machine_id, invited.invitation, secret).encode();
        (invited.person, line)
    };
    unrooted.serve();
    let ws_addr = unrooted.ws_door();

    let nora_keys = unrooted.file("nora-keys");
    let joined = join_by_invite_line(&line, &nora_keys, Some(&ws_addr))
        .expect("invitee joins unrooted vault over sealed outside door");
    assert_eq!(joined.person, invited_person);
    assert_eq!(joined.machine, machine_id);
    assert!(joined.vault.is_none());

    let nora_key = OwnKey::open(&nora_keys).expect("open nora key");
    let mut standing = Wire::connect_sealed_with_beat(
        &ws_addr,
        Some(IO_TIMEOUT),
        &format!("wss://{ws_addr}/door"),
        None,
        machine_id,
        &nora_key,
        None,
        None,
    )
    .expect("bound caller opens sealed standing wire to unrooted vault");
    let reply = ws_call(
        &mut standing,
        &nora_key,
        1,
        &json!({"verb": "people.set_own_face", "args": {"face": 4}, "call": "unrooted-sealed-face"}),
    );
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
    let _ = standing.close();
}

#[test]
fn a_sealed_caller_the_door_cannot_prove_to_is_told_by_a_word() {
    // A joining copy before pairing has no machine signing key to prove with (`ws_door_signer` is
    // `None`) while its outside door is listening.
    let joining = Served::opening_bare(|o| o.start = Start::Joining);
    assert_eq!(joining.status["rooted"], json!(false));
    assert_eq!(joining.status["joined"], json!(false));
    assert!(joining.status["vault"].is_null());
    let machine_id = joining.machine_id();
    let ws_addr = joining.ws_door();
    let uri = format!("wss://{ws_addr}/door");

    // 1. Raw sealed connection reads a structured WireRefusalLine naming WS_DOOR_CANNOT_PROVE.
    let (mut tls, _binding) =
        SealedStream::connect_tcp(&ws_addr, Some(IO_TIMEOUT)).expect("TLS handshake completes");
    let raw_line = read_greeting_line(&mut tls);
    let parsed_refusal = WireRefusalLine::try_parse(&raw_line).unwrap_or_else(|| {
        panic!(
            "expected WireRefusalLine when door cannot prove, got {:?}",
            String::from_utf8_lossy(&raw_line)
        )
    });
    assert_eq!(parsed_refusal.word(), WS_DOOR_CANNOT_PROVE);
    drop(tls);

    // 2. Standing sealed client returns a PermissionDenied WsRefusal naming the word (not a reset)
    //    and sends zero bytes after the TLS handshake.
    let caller_key = OwnKey::make(&joining.file("caller-keys")).expect("caller key");
    let err = match Wire::connect_sealed_with_beat(
        &ws_addr,
        Some(IO_TIMEOUT),
        &uri,
        None,
        machine_id,
        &caller_key,
        None,
        None,
    ) {
        Ok(_) => panic!("standing sealed caller must be refused when door has no key"),
        Err(err) => err,
    };
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{err}");
    assert_eq!(refusal_word(&err), Some(WS_DOOR_CANNOT_PROVE), "{err}");
    assert!(
        err.to_string().contains(WS_DOOR_CANNOT_PROVE),
        "client error text must name the word: {err}"
    );

    let (tls, binding, _counting, written) = connect_counting_tls(&ws_addr);
    let err_counted = match Wire::open_sealed_stream(
        tls,
        binding,
        &uri,
        None,
        machine_id,
        &caller_key,
        None,
        None,
    ) {
        Ok(_) => panic!("standing sealed stream must be refused when door has no key"),
        Err(err) => err,
    };
    assert_eq!(
        refusal_word(&err_counted),
        Some(WS_DOOR_CANNOT_PROVE),
        "{err_counted}"
    );
    assert_eq!(
        written.load(Ordering::SeqCst),
        0,
        "client must send zero bytes after TLS handshake when door refuses with cannot-prove"
    );

    // 3. Invitee sealed client (`join_by_invite_line` and `Wire::open_as_invitee_sealed_stream`)
    //    names the word in its InviteError (never a transport reset) and sends zero bytes after
    //    the TLS handshake.
    let parsed_invite = InviteLine::new(
        None,
        None,
        machine_id,
        InvitationId(Id::of(Purpose::new("test.cannot_prove"), &[b"invite"])),
        [0x77u8; 32],
    );
    let line = parsed_invite.encode();
    let invitee_keys = joining.file("invitee-keys");
    let inv_err = join_by_invite_line(&line, &invitee_keys, Some(&ws_addr))
        .expect_err("invitee must be refused when door has no key");
    assert_eq!(
        inv_err.word(),
        WS_DOOR_CANNOT_PROVE,
        "invitee error must name the closed word, not a reset: {inv_err}"
    );
    assert!(
        inv_err.to_string().contains(WS_DOOR_CANNOT_PROVE),
        "invitee error text must name the word: {inv_err}"
    );

    let (tls, binding, _counting, written_inv) = connect_counting_tls(&ws_addr);
    let inv_stream_err = match Wire::open_as_invitee_sealed_stream(
        tls,
        binding,
        &uri,
        &caller_key,
        &parsed_invite,
        None,
    ) {
        Ok(_) => panic!("invitee sealed stream must be refused when door has no key"),
        Err(err) => err,
    };
    assert_eq!(
        inv_stream_err.word(),
        WS_DOOR_CANNOT_PROVE,
        "{inv_stream_err}"
    );
    assert_eq!(
        written_inv.load(Ordering::SeqCst),
        0,
        "invitee must send zero bytes after TLS handshake when door refuses with cannot-prove"
    );
}

#[test]
fn a_plain_refusal_beyond_loopback_is_one_whole_http_answer() {
    let home = rooted_home();
    let beyond_addr = bind_beyond_loopback(&home);
    let setting_key = KEY_WS_PLAIN_BEYOND_LOOPBACK;
    let setting_name = setting_key.as_str();

    // 1. Raw HTTP/1.1 GET parsed strictly by HTTP parser (httparse via tungstenite): 403,
    //    X-Oneiron-Refusal header, exact Content-Length matching body bytes, no leading spaces,
    //    body naming `machine.ws_plain_beyond_loopback`.
    {
        let mut raw = TcpStream::connect(&beyond_addr).expect("connect raw");
        raw.set_read_timeout(Some(IO_TIMEOUT)).expect("timeout");
        raw.set_write_timeout(Some(IO_TIMEOUT)).expect("timeout");
        let ws_key = format!("{}==", "A".repeat(22));
        let req = format!(
            "GET /door HTTP/1.1\r\n\
             Host: {beyond_addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {ws_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             \r\n"
        );
        raw.write_all(req.as_bytes()).expect("write GET");
        raw.flush().expect("flush GET");
        let raw_resp = read_until_eof_or_close(&mut raw);
        let (parsed, body) = parse_http_answer(&raw_resp);
        assert_eq!(parsed.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            parsed
                .headers()
                .get("Connection")
                .and_then(|v| v.to_str().ok()),
            Some("close")
        );
        assert_eq!(
            parsed
                .headers()
                .get(REFUSAL_HEADER)
                .and_then(|v| v.to_str().ok()),
            Some(WS_PLAIN_BEYOND_LOOPBACK_REFUSED)
        );
        assert!(!parsed.headers().contains_key("Upgrade"));
        assert!(!parsed.headers().contains_key("Sec-WebSocket-Accept"));
        let content_length: usize = parsed
            .headers()
            .get("Content-Length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse().ok())
            .expect("numeric Content-Length header");
        assert_eq!(content_length, body.len());
        assert!(!body.is_empty(), "refusal body must be non-empty");
        let body_text = String::from_utf8(body).expect("UTF-8 body");
        assert!(
            !body_text.starts_with(char::is_whitespace),
            "refusal body must not start with spaces: {body_text:?}"
        );
        assert!(
            body_text.contains(setting_name),
            "refusal body must name {setting_name}: {body_text:?}"
        );
    }

    // 2. A compliant WebSocket client (`tungstenite::client`) reads the exact HTTP 403 refusal
    //    rather than failing with an HTTP parse error.
    {
        let stream = TcpStream::connect(&beyond_addr).expect("connect tungstenite");
        stream.set_read_timeout(Some(IO_TIMEOUT)).expect("timeout");
        stream.set_write_timeout(Some(IO_TIMEOUT)).expect("timeout");
        let req = format!("ws://{beyond_addr}/door")
            .into_client_request()
            .expect("client request");
        match tungstenite::client(req, stream) {
            Err(HandshakeError::Failure(tungstenite::Error::Http(resp))) => {
                assert_eq!(resp.status(), StatusCode::FORBIDDEN);
                assert_eq!(
                    resp.headers()
                        .get(REFUSAL_HEADER)
                        .and_then(|v| v.to_str().ok()),
                    Some(WS_PLAIN_BEYOND_LOOPBACK_REFUSED)
                );
            }
            Err(other) => {
                panic!("compliant client must read HTTP 403 refusal, not parse error: {other:?}")
            }
            Ok(_) => panic!("plain client beyond loopback must not be admitted"),
        }
    }
}

fn run_plain_to_sealed_relay_once(
    door_addr: String,
) -> (String, thread::JoinHandle<(Vec<u8>, ChannelBinding)>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind plain relay");
    let relay_addr = listener.local_addr().expect("relay addr").to_string();

    let handle = thread::spawn(move || {
        let (mut client_tcp, _) = listener.accept().expect("relay accepts plain client");
        let _ = client_tcp.set_nodelay(true);
        client_tcp
            .set_read_timeout(Some(IO_TIMEOUT))
            .expect("client read timeout");
        client_tcp
            .set_write_timeout(Some(IO_TIMEOUT))
            .expect("client write timeout");

        // Open relay's own TLS 1.3 channel C2 to the real door and derive C2's nonce.
        let (mut door_tls, door_binding) =
            SealedStream::connect_tcp(&door_addr, Some(IO_TIMEOUT)).expect("relay connects door");
        let greeting_bytes = read_greeting_line(&mut door_tls);
        let greeting: SealedGreeting =
            serde_json::from_slice(&greeting_bytes).expect("parse door greeting");
        let plain_challenge = Challenge {
            vault: greeting.vault,
            machine: greeting.machine,
            nonce: door_binding.challenge_nonce(&greeting.salt),
            at: greeting.at,
        };

        // Hand C2's derived challenge nonce as a plain JSON challenge line on plain C1.
        writeln!(
            client_tcp,
            "{}",
            serde_json::to_string(&plain_challenge).expect("plain challenge json")
        )
        .expect("relay writes plain challenge");
        client_tcp.flush().expect("relay flushes plain challenge");

        // Capture plain caller's upgrade request (with X-Oneiron-Proof or X-Oneiron-Invite-Proof)
        // and replay it verbatim onto sealed channel C2.
        let upgrade_req = read_http_head(&mut client_tcp);
        door_tls
            .write_all(&upgrade_req)
            .expect("relay forwards plain proof to C2");
        door_tls.flush().expect("relay flushes C2");

        let door_resp = read_http_response(&mut door_tls);
        let _ = client_tcp.write_all(&door_resp);
        let _ = client_tcp.flush();
        let _ = client_tcp.shutdown(Shutdown::Both);
        (door_resp, door_binding)
    });

    (relay_addr, handle)
}

#[test]
fn a_plain_callers_proof_relayed_onto_a_sealed_channel_admits_nobody() {
    let home = rooted_home();
    let door_addr = bind_beyond_loopback(&home);
    let mia = home.seat("mia");
    give_vault_powers(&home, &mia, &["memory.read"]);
    let mia_key = mia.key();

    let invited = invite_by_link(&home, "Fay");
    let fay_line_str = invited["invite_line"]
        .as_str()
        .expect("fay invite line")
        .to_owned();
    let fay_line = InviteLine::parse(&fay_line_str).expect("parse fay line");
    let initial_roster = roster_count(&home);

    // 1. Person's plain proof (`Wire::open`) relayed onto sealed channel C2 admits nobody.
    let saved_binding = {
        let (relay_addr, relay_done) = run_plain_to_sealed_relay_once(door_addr.clone());
        let stream = TcpStream::connect(&relay_addr).expect("plain caller connects relay");
        stream.set_read_timeout(Some(IO_TIMEOUT)).expect("timeout");
        stream.set_write_timeout(Some(IO_TIMEOUT)).expect("timeout");
        let opened = Wire::open(
            stream,
            &format!("ws://{relay_addr}/door"),
            &mia_key,
            1024 * 1024,
        );
        let (door_resp, binding_c2) = relay_done.join().expect("relay thread");
        assert!(
            opened.is_err(),
            "plain standing caller relayed onto sealed channel must not be admitted"
        );
        let (parsed, body) = parse_http_answer(&door_resp);
        assert_eq!(
            parsed.status(),
            StatusCode::UNAUTHORIZED,
            "sealed door must refuse relayed plain standing proof with HTTP 401"
        );
        assert!(body.is_empty());
        assert!(!parsed.headers().contains_key("Upgrade"));
        assert!(!parsed.headers().contains_key("Sec-WebSocket-Accept"));
        binding_c2
    };

    // 2. Invitee's plain proof (`Wire::open_as_invitee`) relayed onto sealed channel C2 admits
    //    nobody and leaves the invitation waiting.
    let fay_plain_keys = home.file("fay-plain-relay");
    let fay_plain_key = OwnKey::make(&fay_plain_keys).expect("fay plain key");
    {
        let (relay_addr, relay_done) = run_plain_to_sealed_relay_once(door_addr.clone());
        let stream = TcpStream::connect(&relay_addr).expect("plain invitee connects relay");
        stream.set_read_timeout(Some(IO_TIMEOUT)).expect("timeout");
        stream.set_write_timeout(Some(IO_TIMEOUT)).expect("timeout");
        let opened = Wire::open_as_invitee(
            stream,
            &format!("ws://{relay_addr}/door"),
            &fay_plain_key,
            &fay_line,
            None,
        );
        let (door_resp, _) = relay_done.join().expect("relay thread");
        assert!(
            opened.is_err(),
            "plain invitee relayed onto sealed channel must not be admitted"
        );
        let (parsed, body) = parse_http_answer(&door_resp);
        assert_eq!(
            parsed.status(),
            StatusCode::UNAUTHORIZED,
            "sealed door must refuse relayed plain invitee proof with HTTP 401"
        );
        assert!(body.is_empty());
        assert!(!parsed.headers().contains_key("Upgrade"));
        assert!(!parsed.headers().contains_key("Sec-WebSocket-Accept"));
        assert_eq!(
            roster_count(&home),
            initial_roster,
            "relayed plain invitee proof must admit nobody"
        );
    }

    // 3. Reverse direction: sealed proofs (`prove_sealed` / `prove_invitee_sealed`) presented on a
    //    plain channel admit nobody.
    home.set_machine(KEY_WS_PLAIN_BEYOND_LOOPBACK.as_str(), json!({"Bool": true}));
    for is_invitee in [false, true] {
        let mut plain = TcpStream::connect(&door_addr).expect("connect plain for sealed proof");
        plain.set_read_timeout(Some(IO_TIMEOUT)).expect("timeout");
        plain.set_write_timeout(Some(IO_TIMEOUT)).expect("timeout");
        let mut reader = io::BufReader::new(plain.try_clone().expect("clone plain"));
        let ch_line = read_greeting_line(&mut reader);
        let ch: Challenge = serde_json::from_slice(&ch_line).expect("plain challenge json");
        let (header_name, proof_hex) = if is_invitee {
            let sig = fay_plain_key
                .prove_invitee_sealed(&ch, &fay_line.invitation(), &saved_binding)
                .expect("sealed invitee sig");
            let proof = host_node::door::invite::InviteeProof {
                invitation: fay_line.invitation(),
                secret: *fay_line.secret(),
                key: fay_plain_key.public(),
                signature: sig,
            };
            (
                INVITE_PROOF_HEADER,
                core_base::hex::encode(&serde_json::to_vec(&proof).expect("invitee proof json")),
            )
        } else {
            let caller = mia_key
                .prove_sealed(&ch, &saved_binding)
                .expect("sealed caller sig");
            (
                "X-Oneiron-Proof",
                core_base::hex::encode(&serde_json::to_vec(&caller).expect("caller json")),
            )
        };
        let ws_key = format!("{}==", "A".repeat(22));
        let req = format!(
            "GET /door HTTP/1.1\r\n\
             Host: {door_addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {ws_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             {header_name}: {proof_hex}\r\n\
             \r\n"
        );
        plain
            .write_all(req.as_bytes())
            .expect("send sealed proof on plain");
        plain.flush().expect("flush");
        let resp_bytes = read_http_response(&mut plain);
        let (parsed, body) = parse_http_answer(&resp_bytes);
        assert_eq!(
            parsed.status(),
            StatusCode::UNAUTHORIZED,
            "plain door must refuse sealed proof (invitee={is_invitee})"
        );
        assert!(body.is_empty());
        assert!(!parsed.headers().contains_key("Upgrade"));
        assert!(!parsed.headers().contains_key("Sec-WebSocket-Accept"));
    }
    home.set_machine(
        KEY_WS_PLAIN_BEYOND_LOOPBACK.as_str(),
        json!({"Bool": false}),
    );

    // 4. The invitation still waits and succeeds over a real sealed connection.
    assert_eq!(roster_count(&home), initial_roster);
    let fay_real_keys = home.file("fay-real-sealed");
    let joined = join_by_invite_line(&fay_line_str, &fay_real_keys, Some(&door_addr))
        .expect("waiting invitation must still join cleanly over sealed channel");
    assert_eq!(json!(joined.person), invited["output"]["person"]);
    assert_eq!(roster_count(&home), initial_roster + 1);
}

fn assert_joining_door_proves_machine_and_refuses_before_log(
    ws_addr: &str,
    expected_machine: Id,
    caller_key: &OwnKey,
    invitee_key: &OwnKey,
) {
    // 1. Standing caller passes Check 2 (`ProvedDoor` for `expected_machine`) and is then refused
    //    at Check 3 with HTTP 401 (`Gate::bind_key` -> `people.key_not_bound`), no admission.
    {
        let (mut tls, binding) = SealedStream::connect_tcp(ws_addr, Some(IO_TIMEOUT))
            .expect("sealed TLS handshake to joining copy must succeed");
        let greeting_bytes = read_greeting_line(&mut tls);
        let greeting: SealedGreeting =
            serde_json::from_slice(&greeting_bytes).expect("parse sealed greeting");
        let proved = greeting
            .verify(expected_machine, &binding)
            .expect("joining copy must prove its answered machine at Check 2");
        assert_eq!(proved.challenge().machine, expected_machine);
        assert_eq!(MachineId::of_key(&proved.door_key()).0, expected_machine);
        assert!(
            proved.challenge().vault.is_none(),
            "joining copy before log must report no vault id yet"
        );

        let caller = caller_key
            .prove_sealed(proved.challenge(), proved.binding())
            .expect("caller signs sealed proof");
        let proof_hex = core_base::hex::encode(&serde_json::to_vec(&caller).expect("caller json"));
        let ws_key = format!("{}==", "A".repeat(22));
        let req = format!(
            "GET /door HTTP/1.1\r\n\
             Host: {ws_addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {ws_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             X-Oneiron-Proof: {proof_hex}\r\n\
             \r\n"
        );
        tls.write_all(req.as_bytes())
            .expect("send standing upgrade");
        tls.flush().expect("flush standing upgrade");
        let resp_bytes = read_http_response(&mut tls);
        let (parsed, body) = parse_http_answer(&resp_bytes);
        assert_eq!(
            parsed.status(),
            StatusCode::UNAUTHORIZED,
            "standing caller before log arrives must be refused with HTTP 401"
        );
        assert!(body.is_empty());
        assert!(!parsed.headers().contains_key("Upgrade"));
        assert!(!parsed.headers().contains_key("Sec-WebSocket-Accept"));
    }

    // 2. Invitee caller also passes Check 2 (`ProvedDoor` for `expected_machine`) and is then
    //    refused at Check 3 with HTTP 401 carrying `X-Oneiron-Refusal: people.invitation_unknown`.
    {
        let (mut tls, binding) = SealedStream::connect_tcp(ws_addr, Some(IO_TIMEOUT))
            .expect("sealed TLS handshake to joining copy for invitee must succeed");
        let greeting_bytes = read_greeting_line(&mut tls);
        let greeting: SealedGreeting =
            serde_json::from_slice(&greeting_bytes).expect("parse sealed greeting");
        let proved = greeting
            .verify(expected_machine, &binding)
            .expect("joining copy must prove its answered machine at Check 2");
        assert_eq!(proved.challenge().machine, expected_machine);

        let probe_inv = InvitationId::of(&[b"joining-before-log-probe"]);
        let sig = invitee_key
            .prove_invitee_sealed(proved.challenge(), &probe_inv, proved.binding())
            .expect("invitee signs sealed proof");
        let proof = host_node::door::invite::InviteeProof {
            invitation: probe_inv,
            secret: [0x77u8; 32],
            key: invitee_key.public(),
            signature: sig,
        };
        let proof_hex = core_base::hex::encode(&serde_json::to_vec(&proof).expect("proof json"));
        let ws_key = format!("{}==", "A".repeat(22));
        let req = format!(
            "GET /door HTTP/1.1\r\n\
             Host: {ws_addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {ws_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             {INVITE_PROOF_HEADER}: {proof_hex}\r\n\
             \r\n"
        );
        tls.write_all(req.as_bytes()).expect("send invitee upgrade");
        tls.flush().expect("flush invitee upgrade");
        let resp_bytes = read_http_response(&mut tls);
        let (parsed, body) = parse_http_answer(&resp_bytes);
        assert_eq!(parsed.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            parsed
                .headers()
                .get(REFUSAL_HEADER)
                .and_then(|v| v.to_str().ok()),
            Some("people.invitation_unknown"),
            "invitee before log arrives must be refused with people.invitation_unknown"
        );
        assert!(body.is_empty());
        assert!(!parsed.headers().contains_key("Upgrade"));
        assert!(!parsed.headers().contains_key("Sec-WebSocket-Accept"));
    }
}

#[test]
fn a_copy_that_answered_a_pairing_proves_its_machine_at_the_sealed_door_before_its_log_arrives() {
    let home = rooted_home();
    let mia = home.seat("mia");
    let mia_key = mia.key();
    let probe_invitee_dir = home.file("probe-invitee");
    let probe_invitee_key = OwnKey::make(&probe_invitee_dir).expect("probe invitee key");

    let mut joining = Home::joining();
    let before_machine = joining.machine_id();
    let ws_addr_before = joining.ws_door();
    assert_eq!(joining.status["joined"], json!(false));
    assert_eq!(joining.status["rooted"], json!(false));

    let link = home.owner_act(
        &Value::Null,
        "machine.show_link",
        json!({
            "reach": "Vault",
            "answer": {
                "owner": home.first_person(),
                "class": "Yours",
            },
            "temporary": null,
        }),
    );
    let paired = joining.ask("answer_pairing", json!({"offer_raw": link["output_raw"]}));
    assert_eq!(paired["result"]["answer"], "done", "{paired}");
    let answered_hex = paired["result"]["machine"]
        .as_str()
        .expect("answered machine hex");
    let answered_machine =
        Id::from_stored(&core_base::hex::decode_vec_any_case(answered_hex).expect("valid hex"))
            .expect("valid machine Id");
    assert_ne!(
        answered_machine, before_machine,
        "answer_pairing must move the joining copy from its storage id to its key-derived machine id"
    );

    // 1. Immediately after `answer_pairing` returns (before any intervening call, commit, or log),
    //    the sealed door already proves `answered_machine` (Check 2) and refuses admission (Check 3).
    assert_joining_door_proves_machine_and_refuses_before_log(
        &ws_addr_before,
        answered_machine,
        &mia_key,
        &probe_invitee_key,
    );

    let status_before = joining.ask("status", json!({}))["result"].clone();
    assert_eq!(status_before["joined"], json!(false));
    assert_eq!(status_before["rooted"], json!(false));
    assert_eq!(status_before["vault"], home.status["vault"]);
    assert_eq!(status_before["machine"], json!(answered_hex));

    // 2. Restart the joining copy BEFORE its vault log arrives: it recovers the answered machine's
    //    door signer, proves `answered_machine` at Check 2, and still refuses admission at Check 3.
    joining.restart();
    assert_eq!(joining.status["rooted"], json!(false));
    assert_eq!(joining.status["vault"], home.status["vault"]);
    assert_eq!(joining.machine_id(), answered_machine);
    let ws_addr_after = joining.ws_door();
    assert_joining_door_proves_machine_and_refuses_before_log(
        &ws_addr_after,
        answered_machine,
        &mia_key,
        &probe_invitee_key,
    );
}
