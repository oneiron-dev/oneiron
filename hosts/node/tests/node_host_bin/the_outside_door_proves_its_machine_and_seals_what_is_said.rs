//! End-to-end proofs of row `the-outside-door-proves-its-machine-and-seals-what-is-said` over the
//! live outside WebSocket door on a TCP place.

use core_base::fingerprint::Id;
use core_gate::open::Start;
use core_gate::types::CallId;
use core_machine::{KEY_WS_PLAIN_BEYOND_LOOPBACK, MachineId, PURPOSE_WS_DOOR_PROOF};
use core_people::{Challenge, InvitationId};
use core_secret::Keystore;
use host_node::door::ws_client::{
    ChannelBinding, SEALED_GREETING_VERSION, SealedGreeting, SealedStream, TLS_RECORD_HANDSHAKE,
    WS_DOOR_CANNOT_PROVE, WS_DOOR_MACHINE_MISMATCH, WS_PLAIN_BEYOND_LOOPBACK_REFUSED, Wire,
    WireRefusalLine, door_proof_message, refusal_word, sub, tls13_ring_provider,
};
use host_node::door::{
    INVITE_PROOF_HEADER, InviteLine, OwnKey, REFUSAL_HEADER, join_by_invite_line,
};
use proofs_host::program::{Home, PATIENCE, Seat, output, text, word};
use proofs_host::seats::Served;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{AlwaysResolvesServerRawPublicKeys, NoServerSessionStorage};
use rustls::sign::CertifiedKey;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::HandshakeError;
use tungstenite::http::StatusCode;

use super::{
    DAY_MS, IO_TIMEOUT, connect,
    http::{
        parse_http_answer, read_greeting_line, read_http_head, read_http_response,
        read_until_eof_or_close, unauthorized, write_upgrade,
    },
    invite_by_link, invite_unrooted, rooted_home, roster_count, ws_call,
};
use proofs_harness::recording::holds;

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

fn member(home: &Home, powers: &[&str]) -> Seat {
    let seat = home.seat("mia");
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
    seat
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
) -> (StreamOwned<ServerConnection, TcpStream>, ChannelBinding) {
    let mut conn = ServerConnection::new(ephemeral_tls_server_config()).expect("server conn");
    while conn.is_handshaking() {
        conn.complete_io(&mut stream).expect("server TLS handshake");
    }
    let binding = ChannelBinding::from_server(&conn).expect("server channel binding");
    (StreamOwned::new(conn, stream), binding)
}

type SealedWire = Wire<SealedStream<TcpStream>>;

fn sealed(addr: &str, machine: Id, key: &OwnKey) -> io::Result<SealedWire> {
    let uri = format!("wss://{addr}/door");
    Wire::connect_sealed_with_beat(addr, Some(IO_TIMEOUT), &uri, None, machine, key, None, None)
}

fn challenge(greeting: &SealedGreeting, binding: &ChannelBinding) -> Challenge {
    Challenge {
        vault: greeting.vault,
        machine: greeting.machine,
        nonce: binding.challenge_nonce(&greeting.salt),
        at: greeting.at,
    }
}

fn sealed_upgrade(
    stream: &mut impl Write,
    addr: &str,
    key: &OwnKey,
    invite: Option<&InviteLine>,
    challenge: &Challenge,
    binding: &ChannelBinding,
) {
    let (header, bytes) = match invite {
        Some(line) => {
            let invitation = line.invitation();
            let proof = host_node::door::invite::InviteeProof {
                invitation,
                secret: *line.secret(),
                key: key.public(),
                signature: key
                    .prove_invitee_sealed(challenge, &invitation, binding)
                    .unwrap(),
            };
            (INVITE_PROOF_HEADER, serde_json::to_vec(&proof).unwrap())
        }
        None => {
            let proof = key.prove_sealed(challenge, binding).unwrap();
            ("X-Oneiron-Proof", serde_json::to_vec(&proof).unwrap())
        }
    };
    write_upgrade(
        stream,
        addr,
        Some((header, &core_base::hex::encode(&bytes))),
    );
}

fn read_own<S: Read + Write>(wire: &mut Wire<S>, seat: &Seat, call: &str) {
    let req = json!({"verb":"people.read_own", "args":null, "call":call});
    assert_eq!(output(ws_call(wire, &seat.key(), 1, &req)), seat.id);
}

#[derive(Clone, Copy, Debug)]
enum Relay {
    SignWithRelayKey,
    OtherMachine,
    ForwardDoorGreetingVerbatim,
    ForwardUpgrade,
    Plain,
}

fn forward_upgrade(
    client: &mut (impl Read + Write),
    door: &mut SealedStream<TcpStream>,
) -> Vec<u8> {
    door.write_all(&read_http_head(client)).unwrap();
    door.flush().unwrap();
    let response = read_http_response(door);
    let _ = client.write_all(&response).and_then(|()| client.flush());
    response
}

fn relay(
    door_addr: String,
    mode: Relay,
) -> (String, thread::JoinHandle<(Vec<u8>, ChannelBinding)>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind relay");
    let relay_addr = listener.local_addr().expect("relay addr").to_string();

    let handle = thread::spawn(move || {
        let (mut client_tcp, _) = listener.accept().unwrap();
        client_tcp.set_nodelay(true).unwrap();
        client_tcp.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        client_tcp.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
        let (mut door_tls, door_binding) =
            SealedStream::connect_tcp(&door_addr, Some(IO_TIMEOUT)).expect("relay connects door");
        let door_greeting_bytes = read_greeting_line(&mut door_tls);
        let door_greeting: SealedGreeting =
            serde_json::from_slice(&door_greeting_bytes).expect("parse door greeting");

        if matches!(mode, Relay::Plain) {
            let plain = challenge(&door_greeting, &door_binding);
            writeln!(client_tcp, "{}", serde_json::to_string(&plain).unwrap()).unwrap();
            client_tcp.flush().unwrap();
            let response = forward_upgrade(&mut client_tcp, &mut door_tls);
            let _ = client_tcp.shutdown(Shutdown::Both);
            return (response, door_binding);
        }
        let (mut client_tls, client_binding) = accept_tls_server(client_tcp);
        assert_ne!(client_binding, door_binding, "independent channel bindings");
        let sent_to_caller = match mode {
            Relay::SignWithRelayKey | Relay::OtherMachine => {
                let mut relay_ks = Keystore::in_memory();
                let relay_h = relay_ks.generate();
                let relay_pub = relay_ks.public(&relay_h).expect("relay public key");
                let relay_machine = MachineId::of_key(&relay_pub).0;
                assert_ne!(relay_machine, door_greeting.machine);
                let machine = match mode {
                    Relay::OtherMachine => relay_machine,
                    _ => door_greeting.machine,
                };
                let msg = door_proof_message(
                    SEALED_GREETING_VERSION,
                    &client_binding,
                    &door_greeting.salt,
                    door_greeting.vault,
                    machine,
                    door_greeting.at,
                );
                let sig = relay_ks
                    .sign(&relay_h, PURPOSE_WS_DOOR_PROOF, &msg)
                    .expect("relay signs forged greeting");
                let forged = SealedGreeting {
                    machine,
                    door_key: relay_pub,
                    door_signature: sig,
                    ..door_greeting
                };
                format!("{}\n", serde_json::to_string(&forged).expect("json")).into_bytes()
            }
            _ => door_greeting_bytes,
        };

        client_tls
            .write_all(&sent_to_caller)
            .expect("relay writes greeting");
        client_tls.flush().expect("relay flushes greeting");

        let response = match mode {
            Relay::ForwardUpgrade => forward_upgrade(&mut client_tls, &mut door_tls),
            _ => read_until_eof_or_close(&mut client_tls),
        };
        (response, door_binding)
    });

    (relay_addr, handle)
}

#[test]
fn a_relay_with_keys_of_its_own_is_refused_by_the_caller_and_gets_no_proof_or_secret() {
    let home = rooted_home();
    let door_addr = bind_beyond_loopback(&home);
    let door_machine = home.machine_id();
    let mia = member(&home, &["memory.read"]);
    let mia_key = mia.key();

    let invited = invite_by_link(&home, "Bob", DAY_MS);
    let bob_line = text(&invited["invite_line"]);
    let bob_parsed = InviteLine::parse(bob_line).expect("parse bob line");
    let initial_roster = roster_count(&home);
    assert_eq!(bob_parsed.machine(), door_machine);

    let other = Home::of_its_own(&[]);
    let addr = bind_beyond_loopback(&other);
    assert_ne!(door_machine, other.machine_id());
    let before = roster_count(&other);
    let err = join_by_invite_line(bob_line, &home.file("bob-other"), Some(&addr)).unwrap_err();
    assert_eq!(err.word(), WS_DOOR_MACHINE_MISMATCH);
    assert_eq!(roster_count(&other), before);
    assert_eq!(roster_count(&home), initial_roster);
    drop(other);

    for mode in [
        Relay::SignWithRelayKey,
        Relay::ForwardDoorGreetingVerbatim,
        Relay::OtherMachine,
    ] {
        let (relay_addr, relay_done) = relay(door_addr.clone(), mode);
        let err = sealed(&relay_addr, door_machine, &mia_key)
            .err()
            .expect("standing caller refused");
        assert_eq!(refusal_word(&err), Some(WS_DOOR_MACHINE_MISMATCH), "{err}");
        let (captured, _) = relay_done.join().expect("relay thread");
        assert!(
            captured.is_empty(),
            "relay received {} bytes from standing caller before refusal: {captured:?}",
            captured.len()
        );
        assert!(!holds(&captured, b"X-Oneiron-Proof"));
        let (relay_addr, relay_done) = relay(door_addr.clone(), mode);
        let bob_keys = home.file(format!("bob-{mode:?}").as_str());
        let inv_err = join_by_invite_line(bob_line, &bob_keys, Some(&relay_addr))
            .expect_err("invitee must refuse relayed door");
        assert_eq!(
            inv_err.word(),
            WS_DOOR_MACHINE_MISMATCH,
            "expected closed mismatch word, got {inv_err}"
        );
        let (captured, _) = relay_done.join().expect("relay thread");
        assert!(
            captured.is_empty(),
            "relay received {} bytes from invitee before refusal: {captured:?}",
            captured.len()
        );
        assert!(!holds(&captured, bob_parsed.secret()));
        assert!(!holds(
            &captured,
            core_base::hex::encode(bob_parsed.secret()).as_bytes()
        ));
        assert!(!holds(&captured, INVITE_PROOF_HEADER.as_bytes()));
        assert_eq!(roster_count(&home), initial_roster, "door admitted nobody");
    }

    let bob_key = OwnKey::make(&home.file("bob-skip-check2")).unwrap();
    for (key, invite) in [(&mia_key, None), (&bob_key, Some(&bob_parsed))] {
        let (addr, response) = relay(door_addr.clone(), Relay::ForwardUpgrade);
        let (mut tls, binding) = SealedStream::connect_tcp(&addr, Some(IO_TIMEOUT)).unwrap();
        let greeting = serde_json::from_slice(&read_greeting_line(&mut tls)).unwrap();
        // The caller has skipped machine verification and signs for its own TLS channel.
        let challenge = challenge(&greeting, &binding);
        sealed_upgrade(&mut tls, &addr, key, invite, &challenge, &binding);
        read_until_eof_or_close(&mut tls);
        unauthorized(&response.join().unwrap().0);
        assert_eq!(
            roster_count(&home),
            initial_roster,
            "relay admitted someone"
        );
    }

    let mut direct = home.connect_ws_sealed(&mia, &door_addr, None);
    read_own(&mut direct, &mia, "direct-after-relay");
    direct.close().expect("close direct wire");
    let joined = join_by_invite_line(bob_line, &home.file("bob-real"), Some(&door_addr)).unwrap();
    assert_eq!(json!(joined.person), invited["output"]["person"]);
    assert_eq!(roster_count(&home), initial_roster + 1);
}

#[test]
fn the_bytes_of_a_sealed_connection_hold_no_secret_and_no_call_text() {
    let home = rooted_home();
    let door_addr = bind_beyond_loopback(&home);
    let door_machine = home.machine_id();
    home.never_ask();

    let invited = invite_by_link(&home, "Cleo", DAY_MS);
    let cleo_line = text(&invited["invite_line"]);
    let cleo_parsed = InviteLine::parse(cleo_line).unwrap();
    let secret = *cleo_parsed.secret();
    let secret_hex = core_base::hex::encode(&secret);
    let secret_hex_upper = secret_hex.to_ascii_uppercase();
    let call_sentinel = "cobalt-cedar-sealed-call-sentinel-739104";

    // Keep each direction contiguous so a TLS record split across reads cannot hide a leak.
    fn capture(mut from: &TcpStream, mut to: &TcpStream) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut buf = [0; 4096];
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&buf[..n]);
            if to.write_all(&buf[..n]).is_err() {
                break;
            }
        }
        let _ = to.shutdown(Shutdown::Write);
        bytes
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let tap_addr = listener.local_addr().unwrap().to_string();
    let tap_thread = thread::spawn(move || {
        let mut bytes = Vec::new();
        for _ in 0..2 {
            let client = listener.accept().unwrap().0;
            let door = TcpStream::connect(&door_addr).unwrap();
            client.set_nodelay(true).unwrap();
            door.set_nodelay(true).unwrap();
            thread::scope(|scope| {
                let out = scope.spawn(|| capture(&client, &door));
                let reply = capture(&door, &client);
                bytes.extend(out.join().unwrap());
                bytes.extend(reply);
            });
        }
        bytes
    });

    let cleo_keys = home.file("cleo-keys");
    let joined =
        join_by_invite_line(cleo_line, &cleo_keys, Some(&tap_addr)).expect("cleo joins sealed");
    assert_eq!(json!(joined.person), invited["output"]["person"]);

    home.give(
        json!({"kind": "Person", "id": invited["output"]["person"]}),
        &["memory.read", "memory.write"],
    );
    let cleo_key = OwnKey::open(&cleo_keys).expect("cleo key");
    let mut wire = sealed(&tap_addr, door_machine, &cleo_key).unwrap();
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

    let wire_bytes = tap_thread.join().unwrap();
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
            !holds(&wire_bytes, forbidden),
            "sealed wire bytes leaked {label}"
        );
    }
}

#[test]
fn a_plain_caller_beyond_loopback_is_refused_by_a_word_naming_the_setting_and_admitted_with_it() {
    let home = rooted_home();
    let setting_key = KEY_WS_PLAIN_BEYOND_LOOPBACK;
    let setting_name = setting_key.as_str();
    assert_eq!(setting_name, "machine.ws_plain_beyond_loopback");

    let read = home.owner("setting.read", json!(setting_name));
    assert_eq!(read["value"], json!({"Bool": false}));
    assert_eq!(read["mark"], json!("Risky"));

    let mia = member(&home, &["memory.read", "setting.set"]);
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
    assert_eq!(
        non_owner_set["result"]["answer"], "held",
        "a non-owner only asks the Owner to set risky {setting_name}: {non_owner_set}"
    );

    let loopback_addr = home.ws_door();
    let mut loopback_wire = home.connect_ws(&mia, &loopback_addr, None);
    read_own(&mut loopback_wire, &mia, "loopback-plain");
    loopback_wire.close().expect("close loopback wire");

    let beyond_addr = bind_beyond_loopback(&home);
    assert!(
        WS_PLAIN_BEYOND_LOOPBACK_REFUSED.contains("ws_plain_beyond_loopback"),
        "closed word must name the setting: {WS_PLAIN_BEYOND_LOOPBACK_REFUSED}"
    );

    let plain_ws_uri = format!("ws://{beyond_addr}/door");
    let refused = || {
        let err =
            Wire::open_with_options(connect(&beyond_addr), &plain_ws_uri, None, &mia_key, None)
                .err()
                .expect("plain caller refused");
        assert_eq!(refusal_word(&err), Some(WS_PLAIN_BEYOND_LOOPBACK_REFUSED));
        assert!(err.to_string().contains(setting_name), "{err}");
    };
    refused();

    let invited = invite_by_link(&home, "Eli", DAY_MS);
    let eli_line = invited["invite_line"].as_str().expect("eli line");
    let eli_keys = home.file("eli-keys");
    let inv_err = join_by_invite_line(eli_line, &eli_keys, Some(&plain_ws_uri))
        .expect_err("plain ws:// invitee beyond loopback must be refused");
    assert_eq!(inv_err.word(), WS_PLAIN_BEYOND_LOOPBACK_REFUSED);
    assert!(
        inv_err.why().contains(setting_name),
        "invitee refusal must name {setting_name}, got: {inv_err}"
    );

    plain_http_refused(&beyond_addr, setting_name);

    {
        let mut sealed = home.connect_ws_sealed(&mia, &beyond_addr, None);
        read_own(&mut sealed, &mia, "beyond-sealed");
        sealed.close().expect("close sealed");
    }

    home.set_machine(setting_name, json!({"Bool": true}));
    {
        let mut plain = home.connect_ws(&mia, &beyond_addr, None);
        read_own(&mut plain, &mia, "beyond-plain-allowed");
        plain.close().expect("close plain");
    }
    let joined = join_by_invite_line(eli_line, &eli_keys, Some(&plain_ws_uri))
        .expect("plain invitee admitted when setting is enabled");
    assert_eq!(json!(joined.person), invited["output"]["person"]);

    home.set_machine(setting_name, json!({"Bool": false}));
    refused();
}

#[test]
fn a_sealed_bound_caller_calls_and_is_pushed_and_check_bound_still_closes_it() {
    let home = rooted_home();
    let beyond_addr = bind_beyond_loopback(&home);
    let mia = member(&home, &["memory.read", "memory.write"]);
    let mia_key = mia.key();

    let mut sub_wire = home.connect_ws_sealed(&mia, &beyond_addr, Some("https://app.example"));
    let mut rpc_wire = home.connect_ws_sealed(&mia, &beyond_addr, None);

    read_own(&mut sub_wire, &mia, "sealed-bound-call");

    let sub_req = json!({"verb": "people.read", "args": null}).to_string();
    sub_wire
        .open_sub(&mia_key, 1, sub_req.as_bytes())
        .expect("open people.read sub over sealed wire");
    let next = |wire: &mut Wire<SealedStream<TcpStream>>| match wire.next_timeout(PATIENCE).unwrap()
    {
        Some(sub::Event::Sub(update)) => update.json().unwrap(),
        other => panic!("expected subscription update, got {other:?}"),
    };
    let initial = output(next(&mut sub_wire));
    let count = initial["people"].as_array().unwrap().len();
    let nora = home.seat("nora");
    let pushed = output(next(&mut sub_wire));
    let people = pushed["people"].as_array().unwrap();
    assert_eq!(people.len(), count + 1);
    assert!(people.iter().any(|p| p[0] == nora.id), "{pushed}");

    home.owner(
        "people.remove_key",
        json!({"person": mia.id, "key": mia_key.public()}),
    );

    let closed = |wire: &mut Wire<SealedStream<TcpStream>>, reply: Value| {
        assert_eq!(word(&reply), "people.key_not_bound");
        assert_eq!(
            wire.next_timeout(PATIENCE).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    };
    let revoked = next(&mut sub_wire);
    closed(&mut sub_wire, revoked);
    let revoked_rpc = ws_call(
        &mut rpc_wire,
        &mia_key,
        2,
        &json!({"verb": "people.read_own", "args": null, "call": "sealed-after-revoke"}),
    );
    closed(&mut rpc_wire, revoked_rpc);

    let reconnect = sealed(&beyond_addr, home.machine_id(), &mia_key);
    assert!(
        reconnect.is_err(),
        "revoked key must not open a new sealed connection"
    );
}

// Count attempted writes, including a failed or partial send of sensitive bytes.
struct CountAfterHandshake {
    inner: TcpStream,
    bytes_written: Arc<AtomicUsize>,
}

impl Read for CountAfterHandshake {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Write for CountAfterHandshake {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.bytes_written.fetch_add(buf.len(), Ordering::SeqCst);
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
    Arc<AtomicUsize>,
) {
    let tcp = connect(addr);
    tcp.set_nodelay(true).unwrap();
    let bytes_written = Arc::new(AtomicUsize::new(0));
    let wrapped = CountAfterHandshake {
        inner: tcp,
        bytes_written: Arc::clone(&bytes_written),
    };
    let (tls, binding) = SealedStream::connect(wrapped).expect("TLS 1.3 handshake");
    bytes_written.store(0, Ordering::SeqCst);
    (tls, binding, bytes_written)
}

fn probe(machine: Id) -> InviteLine {
    InviteLine::new(
        None,
        None,
        machine,
        InvitationId::of(&[b"unissued probe"]),
        [0x77; 32],
    )
}

fn both_refused(addr: &str, key: &OwnKey, line: &InviteLine, expected: &str) {
    let uri = format!("wss://{addr}/door");
    let (tls, binding, written) = connect_counting_tls(addr);
    let error = Wire::open_sealed_stream(tls, binding, &uri, None, line.machine(), key, None, None)
        .err()
        .expect("standing caller refused");
    assert_eq!(refusal_word(&error), Some(expected), "{error}");
    assert_eq!(
        written.load(Ordering::SeqCst),
        0,
        "standing caller wrote after handshake"
    );

    let (tls, binding, written) = connect_counting_tls(addr);
    let error = Wire::open_as_invitee_sealed_stream(tls, binding, &uri, key, line, None)
        .err()
        .expect("invitee refused");
    assert_eq!(error.word(), expected);
    assert_eq!(
        written.load(Ordering::SeqCst),
        0,
        "invitee wrote after handshake"
    );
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

    let caller_key = OwnKey::make(&unrooted.file("caller-keys")).expect("caller key");
    both_refused(
        &ws_addr,
        &caller_key,
        &probe(other_machine),
        WS_DOOR_MACHINE_MISMATCH,
    );

    let call = CallId::of(&[b"unrooted-sealed-door-invite"]);
    let (invited_person, line) = invite_unrooted(unrooted.stop(), "Nora", call);
    unrooted.serve();
    let ws_addr = unrooted.ws_door();

    let nora_keys = unrooted.file("nora-keys");
    let joined = join_by_invite_line(&line, &nora_keys, Some(&ws_addr))
        .expect("invitee joins unrooted vault over sealed outside door");
    assert_eq!(joined.person, invited_person);
    assert_eq!(joined.machine, machine_id);
    assert!(joined.vault.is_none());

    let nora_key = OwnKey::open(&nora_keys).expect("open nora key");
    let mut standing = sealed(&ws_addr, machine_id, &nora_key).unwrap();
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
    // The joining listener starts before it has a machine signing key.
    let joining = Served::opening_bare(|o| o.start = Start::Joining);
    assert_eq!(joining.status["rooted"], json!(false));
    assert_eq!(joining.status["joined"], json!(false));
    assert!(joining.status["vault"].is_null());
    let machine_id = joining.machine_id();
    let ws_addr = joining.ws_door();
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

    let caller_key = OwnKey::make(&joining.file("caller-keys")).expect("caller key");
    let err = sealed(&ws_addr, machine_id, &caller_key)
        .err()
        .expect("no key to prove");
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{err}");
    assert_eq!(refusal_word(&err), Some(WS_DOOR_CANNOT_PROVE), "{err}");
    assert!(
        err.to_string().contains(WS_DOOR_CANNOT_PROVE),
        "client error text must name the word: {err}"
    );

    let parsed_invite = probe(machine_id);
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

    both_refused(&ws_addr, &caller_key, &parsed_invite, WS_DOOR_CANNOT_PROVE);
}

fn plain_http_refused(beyond_addr: &str, setting_name: &str) {
    let mut raw = connect(beyond_addr);
    write_upgrade(&mut raw, beyond_addr, None);
    let raw_resp = read_until_eof_or_close(&mut raw);
    let (parsed, body) = parse_http_answer(&raw_resp);

    assert_eq!(parsed.status(), StatusCode::FORBIDDEN);
    assert_eq!(parsed.headers()["Connection"], "close");
    assert_eq!(
        parsed.headers()[REFUSAL_HEADER],
        WS_PLAIN_BEYOND_LOOPBACK_REFUSED
    );
    assert!(parsed.headers().contains_key("Content-Length"));
    let text = std::str::from_utf8(body).unwrap();
    assert!(
        !text.is_empty() && !text.starts_with(char::is_whitespace),
        "{text:?}"
    );
    assert!(text.contains(setting_name), "{text:?}");

    let stream = connect(beyond_addr);
    let req = format!("ws://{beyond_addr}/door")
        .into_client_request()
        .unwrap();
    match tungstenite::client(req, stream) {
        Err(HandshakeError::Failure(tungstenite::Error::Http(resp))) => {
            assert_eq!(resp.status(), StatusCode::FORBIDDEN);
            assert_eq!(
                resp.headers()[REFUSAL_HEADER],
                WS_PLAIN_BEYOND_LOOPBACK_REFUSED
            );
        }
        other => panic!("expected HTTP refusal, got {other:?}"),
    }
}

#[test]
fn a_plain_callers_proof_relayed_onto_a_sealed_channel_admits_nobody() {
    let home = rooted_home();
    let door_addr = bind_beyond_loopback(&home);
    let mia = member(&home, &["memory.read"]);
    let mia_key = mia.key();

    let invited = invite_by_link(&home, "Fay", DAY_MS);
    let fay_line_str = text(&invited["invite_line"]);
    let fay_line = InviteLine::parse(fay_line_str).unwrap();
    let initial_roster = roster_count(&home);
    let fay_key = OwnKey::make(&home.file("fay-plain-relay")).unwrap();
    let relay_refusal = |invite: bool| {
        let (addr, done) = relay(door_addr.clone(), Relay::Plain);
        let stream = connect(&addr);
        let uri = format!("ws://{addr}/door");
        let denied = if invite {
            Wire::open_as_invitee(stream, &uri, &fay_key, &fay_line, None).is_err()
        } else {
            Wire::open(stream, &uri, &mia_key, 1024 * 1024).is_err()
        };
        let (reply, binding) = done.join().unwrap();
        assert!(denied, "plain proof admitted over sealed channel");
        unauthorized(&reply);
        assert_eq!(roster_count(&home), initial_roster);
        binding
    };
    let saved_binding = relay_refusal(false);
    relay_refusal(true);

    home.set_machine(KEY_WS_PLAIN_BEYOND_LOOPBACK.as_str(), json!({"Bool": true}));
    for (key, invite) in [(&mia_key, None), (&fay_key, Some(&fay_line))] {
        let mut plain = connect(&door_addr);
        let bytes = read_greeting_line(&mut io::BufReader::new(&plain));
        let challenge = serde_json::from_slice(&bytes).unwrap();
        sealed_upgrade(
            &mut plain,
            &door_addr,
            key,
            invite,
            &challenge,
            &saved_binding,
        );
        unauthorized(&read_http_response(&mut plain));
    }
    home.set_machine(
        KEY_WS_PLAIN_BEYOND_LOOPBACK.as_str(),
        json!({"Bool": false}),
    );

    assert_eq!(roster_count(&home), initial_roster);
    let fay_real_keys = home.file("fay-real-sealed");
    let joined = join_by_invite_line(fay_line_str, &fay_real_keys, Some(&door_addr))
        .expect("waiting invitation must still join cleanly over sealed channel");
    assert_eq!(json!(joined.person), invited["output"]["person"]);
    assert_eq!(roster_count(&home), initial_roster + 1);
}

// Pairing proves the machine before the log arrives. Its callers still have no standing.
fn joining_before_log(
    ws_addr: &str,
    expected_machine: Id,
    caller_key: &OwnKey,
    invitee_key: &OwnKey,
) {
    let probe = probe(expected_machine);
    for (key, invite) in [(caller_key, None), (invitee_key, Some(&probe))] {
        let (mut tls, binding) = SealedStream::connect_tcp(ws_addr, Some(IO_TIMEOUT)).unwrap();
        let greeting: SealedGreeting =
            serde_json::from_slice(&read_greeting_line(&mut tls)).unwrap();
        let proved = greeting.verify(expected_machine, &binding).unwrap();
        assert_eq!(proved.challenge().machine, expected_machine);
        assert_eq!(MachineId::of_key(&proved.door_key()).0, expected_machine);
        assert!(proved.challenge().vault.is_none());
        sealed_upgrade(
            &mut tls,
            ws_addr,
            key,
            invite,
            proved.challenge(),
            proved.binding(),
        );
        let denied = unauthorized(&read_http_response(&mut tls));
        if invite.is_some() {
            assert_eq!(
                denied.headers()[REFUSAL_HEADER],
                "people.invitation_unknown"
            );
        }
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
    let answered_hex = text(&paired["result"]["machine"]);
    let answered_machine =
        Id::from_stored(&core_base::hex::decode_vec_any_case(answered_hex).expect("valid hex"))
            .expect("valid machine Id");
    assert_ne!(
        answered_machine, before_machine,
        "answer_pairing must move the joining copy from its storage id to its key-derived machine id"
    );

    joining_before_log(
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

    joining.restart();
    assert_eq!(joining.status["rooted"], json!(false));
    assert_eq!(joining.status["vault"], home.status["vault"]);
    assert_eq!(joining.machine_id(), answered_machine);
    let ws_addr_after = joining.ws_door();
    joining_before_log(
        &ws_addr_after,
        answered_machine,
        &mia_key,
        &probe_invitee_key,
    );
}
