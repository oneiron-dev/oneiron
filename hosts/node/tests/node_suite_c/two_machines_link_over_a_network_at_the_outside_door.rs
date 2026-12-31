//! End-to-end proofs of row `two-machines-link-over-a-network-at-the-outside-door`: two hosts of
//! one vault linked over loopback TCP through the outside WebSocket door, only ONE given the
//! other's address, the kit owning the order with no sleeps.

use core_machine::{MachineId, PEER_REDIAL_DEFAULT_MS, PURPOSE_WS_DOOR_PROOF};
use core_secret::Keystore;
use host_node::door::REFUSAL_HEADER;
use host_node::door::ws_client::{
    MAX_GREETING_BYTES, PEER_PROOF_HEADER, PeerLinkProof, SealedGreeting, SealedStream,
    TLS_RECORD_HANDSHAKE, connect_peer_stream, read_and_verify_peer_greeting, refusal_word,
};
use proofs_host::joined::{NetworkJoined, TcpLink};
use proofs_host::program::{Home, PATIENCE, note, text, wait_for, word};
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};

const PACKS: [&str; 2] = ["notes", "talk"];

fn room_read(room: &Value) -> Value {
    json!({"room": room, "after": null, "rows": 16})
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

/// (a) A turn posted at A is read at B and a note written at B is read at A, over ONE dialled TCP
/// connection (only B was given A's address; A has no `--peer` flag).
#[test]
fn a_turn_at_a_is_read_at_b_and_a_note_at_b_is_read_at_a_over_one_dialled_connection() {
    let pair = NetworkJoined::with(&PACKS);
    let mia = pair.member("mia");
    let (a, b) = (&pair.first, &pair.second);

    // Direction A -> B: a turn posted at A is read at B.
    let room = a.room(&[&mia]);
    let turn_words = "The kiln is lit over the outside door.";
    let turn = a.post(&room, turn_words, json!([]));
    a.by(&mia, "talk.turn.post", turn);
    wait_for("the turn posted at A to be read at B", || {
        let answer = b.call_as(&mia, &b.place, "talk.read.room", room_read(&room));
        answer["result"]["output"]["turns"]
            .to_string()
            .contains(turn_words)
            .then_some(())
    });

    // Direction B -> A: a note written at B is read at A.
    let note_words = "The blue glaze held cleanly on B.";
    let written = b.by(
        &mia,
        "notes.create",
        note("observation", "Glaze", note_words, &[]),
    );
    let view = json!({"note": written["note"]});
    let read_at_a = wait_for("the note written at B to be read at A", || {
        let answer = a.call_as(&mia, &a.place, "notes.brief.view", view.clone());
        (answer["result"]["answer"] == "done").then_some(answer)
    });
    assert_eq!(read_at_a["result"]["output"]["text"], note_words);

    // Exactly ONE dialled TCP connection carried the entire join and both directions.
    assert_eq!(
        pair.link.accepted_count(),
        1,
        "expected exactly one dialled TCP connection for both directions"
    );
}

#[test]
fn a_late_client_hello_reaches_the_sealed_door_on_the_first_connection() {
    let home = Home::with(&PACKS);
    let owner = home.owner_key("owner");
    let addr = home.ws_door();
    let link = TcpLink::to(addr.clone());
    let client = std::net::TcpStream::connect(link.addr()).expect("dial the link");
    client.set_read_timeout(Some(PATIENCE)).unwrap();
    client.set_write_timeout(Some(PATIENCE)).unwrap();
    wait_for("the link to accept the silent client", || {
        (link.accepted_count() == 1).then_some(())
    });

    // Withhold ClientHello until this very door has waited out its client-first window and
    // issued a plain challenge on a later, independent connection. No sleep or TLS retry.
    let _plain = home.connect_ws(&owner, &addr, None);
    let (mut tls, binding) = SealedStream::connect(client).expect("seal the original connection");
    read_and_verify_peer_greeting(&mut tls, &binding, MachineId(home.machine_id()))
        .expect("the expected door proved itself on that connection");
    assert_eq!(link.accepted_count(), 1);
}

/// (b) A key that is no machine of the vault dials: it is handed nothing, nothing of it is taken,
/// and the closed refusal word is asserted.
#[test]
fn a_key_that_is_no_machine_of_the_vault_dials_and_is_handed_nothing_and_nothing_of_it_is_taken() {
    let a = Home::with(&PACKS);
    let mia = a.person("mia");
    a.member(&mia);
    let room = a.room(&[&mia]);
    let held_turn = "Vault A turn that no outsider may read.";
    let held_note = "Vault A note that no outsider may read.";
    let turn = a.post(&room, held_turn, json!([]));
    a.by(&mia, "talk.turn.post", turn);
    a.by(
        &mia,
        "notes.create",
        note("observation", "Private", held_note, &[]),
    );
    let a_machine = MachineId(a.machine_id());
    let a_ws_addr = a.ws_door();

    // 1. Direct dial by a freshly generated key that is no machine of vault A:
    //    must be refused with `machine.unknown_machine` before switching protocols.
    let mut ks = Keystore::in_memory();
    let outsider_handle = ks.generate();
    let outsider_signer = ks
        .signer_for(&outsider_handle, PURPOSE_WS_DOOR_PROOF)
        .expect("outsider signer");
    let (tls, binding) = SealedStream::connect_tcp(&a_ws_addr, Some(PATIENCE)).expect("tls dial");
    let err = match connect_peer_stream(
        tls,
        binding,
        &format!("wss://{a_ws_addr}/door"),
        a_machine,
        &outsider_signer,
    ) {
        Err(err) => err,
        Ok(_) => panic!("outsider machine must be refused"),
    };
    assert_eq!(
        refusal_word(&err),
        Some(core_machine::words::UNKNOWN_MACHINE.as_str()),
        "unexpected refusal word for outsider machine: {err}"
    );

    // 2. Verify raw HTTP refusal response carries the refusal word and hands ZERO vault bytes.
    let (mut tls, binding) =
        SealedStream::connect_tcp(&a_ws_addr, Some(PATIENCE)).expect("raw tls dial");
    let mut greeting_line = Vec::new();
    (&mut tls)
        .take(MAX_GREETING_BYTES as u64)
        .read_until(b'\n', &mut greeting_line)
        .expect("read sealed greeting");
    let greeting: SealedGreeting = serde_json::from_slice(&greeting_line).expect("parse greeting");
    let proved_door = greeting
        .verify(a_machine.0, &binding)
        .expect("door proves itself");
    let proof = PeerLinkProof::sign(&outsider_signer, &binding, &greeting.salt, &proved_door);
    let proof_hex = core_base::hex::encode(&serde_json::to_vec(&proof).expect("encode proof"));
    let ws_key = format!("{}==", "A".repeat(22));
    let upgrade_req = format!(
        "GET /door HTTP/1.1\r\n\
         Host: {a_ws_addr}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {ws_key}\r\n\
         Sec-WebSocket-Version: 13\r\n\
         {PEER_PROOF_HEADER}: {proof_hex}\r\n\
         \r\n"
    );
    tls.write_all(upgrade_req.as_bytes())
        .expect("write upgrade");
    tls.flush().expect("flush upgrade");
    let mut raw_resp = Vec::new();
    let _ = tls.read_to_end(&mut raw_resp);
    let resp_text = String::from_utf8_lossy(&raw_resp);
    assert!(
        resp_text.starts_with("HTTP/1.1 401 "),
        "expected HTTP 401 refusal, got: {resp_text}"
    );
    assert!(
        resp_text.contains(&format!(
            "{REFUSAL_HEADER}: {}",
            core_machine::words::UNKNOWN_MACHINE.as_str()
        )) || resp_text.to_ascii_lowercase().contains(&format!(
            "{}: {}",
            REFUSAL_HEADER.to_ascii_lowercase(),
            core_machine::words::UNKNOWN_MACHINE.as_str()
        )),
        "expected refusal word header in HTTP 401: {resp_text}"
    );
    assert!(
        !contains_bytes(&raw_resp, held_turn.as_bytes())
            && !contains_bytes(&raw_resp, held_note.as_bytes()),
        "outsider received vault content"
    );
    let (_, body) = resp_text
        .split_once("\r\n\r\n")
        .expect("HTTP response header/body split");
    assert!(
        body.is_empty(),
        "refused outsider must be handed zero body bytes, got: {body:?}"
    );

    // 3. A second real host of ANOTHER vault dials A through a proxy: A refuses it, hands it
    //    nothing, and takes none of its rows.
    let proxy = TcpLink::to(a_ws_addr);
    let mut stranger = Home::of_its_own(&PACKS);
    assert_ne!(
        stranger.status["vault"], a.status["vault"],
        "stranger must belong to a separate vault"
    );
    let stranger_note = "stranger-note-must-not-cross-310942";
    stranger.note("observation", "Stranger", stranger_note, &[]);
    stranger.set_machine("machine.peer_redial_ms", json!({"Int": 50}));
    let a_id = text(&a.status["machine"]).to_owned();
    stranger.with_peer(&a_id, &proxy.addr());

    // Wait for stranger's dialled connection to reach A and be closed on refusal (zero sleep).
    proxy.wait_for_closed_count(1);
    assert!(
        proxy.accepted_count() >= 1,
        "stranger host must have dialled A"
    );

    // Nothing of stranger was taken by A; nothing of A reached stranger.
    let a_notes = a.owner("notes.list", json!({}));
    assert!(
        !a_notes.to_string().contains(stranger_note),
        "A took a note from a machine not in its vault: {a_notes}"
    );
    let a_turns = a.turns(&room, 16);
    assert!(
        !a_turns.to_string().contains(stranger_note),
        "A took turn data from a machine not in its vault: {a_turns}"
    );
    let stranger_notes = stranger.owner("notes.list", json!({}));
    assert!(
        !stranger_notes.to_string().contains(held_note)
            && !stranger_notes.to_string().contains(held_turn),
        "stranger was handed rows of vault A: {stranger_notes}"
    );
}

/// (c) The connection is cut: both doors still answer meanwhile; after automatic redial (paced by
/// `machine.peer_redial_ms`, with no act of a person), the missing rows reach both machines.
#[test]
fn a_cut_connection_is_dialled_again_and_the_missing_rows_reach_both() {
    let pair = NetworkJoined::with(&PACKS);
    assert_eq!(
        pair.first.setting("machine.peer_redial_ms"),
        json!(PEER_REDIAL_DEFAULT_MS),
        "machine.peer_redial_ms must hold its default"
    );
    let mia = pair.member("mia");
    let (a, b) = (&pair.first, &pair.second);
    let room = a.room(&[&mia]);

    // Confirm initial turn crosses on connection #1.
    let before_cut = "Before the cut: the kiln is warm.";
    let turn1 = a.post(&room, before_cut, json!([]));
    a.by(&mia, "talk.turn.post", turn1);
    wait_for("initial turn at B before cut", || {
        let answer = b.call_as(&mia, &b.place, "talk.read.room", room_read(&room));
        answer["result"]["output"]["turns"]
            .to_string()
            .contains(before_cut)
            .then_some(())
    });
    assert_eq!(pair.link.accepted_count(), 1);

    // Cut the TCP connection deterministically.
    pair.cut();

    // Both machines still answer their own doors while cut.
    let status_a = a.ask("status", json!({}))["result"].clone();
    let status_b = b.ask("status", json!({}))["result"].clone();
    assert_eq!(status_a["vault"], status_b["vault"]);

    let turn_while_cut = "Posted at A while the connection was cut.";
    let turn2 = a.post(&room, turn_while_cut, json!([]));
    a.by(&mia, "talk.turn.post", turn2);

    let note_while_cut = "Written at B while the connection was cut.";
    let written = b.by(
        &mia,
        "notes.create",
        note("observation", "CutNote", note_while_cut, &[]),
    );
    let view = json!({"note": written["note"]});

    // Neither row has crossed while cut.
    let b_turns_cut = b.call_as(&mia, &b.place, "talk.read.room", room_read(&room));
    assert!(
        !b_turns_cut["result"]["output"]["turns"]
            .to_string()
            .contains(turn_while_cut),
        "turn crossed while connection was cut"
    );
    let a_note_cut = a.call_as(&mia, &a.place, "notes.brief.view", view.clone());
    assert_eq!(word(&a_note_cut), "notes.no_such_note");

    // Mend the network with NO act on A or B: B redials automatically and both missing rows arrive.
    pair.mend();
    wait_for("missing turn from A reaches B after redial", || {
        let answer = b.call_as(&mia, &b.place, "talk.read.room", room_read(&room));
        answer["result"]["output"]["turns"]
            .to_string()
            .contains(turn_while_cut)
            .then_some(())
    });
    let read_at_a = wait_for("missing note from B reaches A after redial", || {
        let answer = a.call_as(&mia, &a.place, "notes.brief.view", view.clone());
        (answer["result"]["answer"] == "done").then_some(answer)
    });
    assert_eq!(read_at_a["result"]["output"]["text"], note_while_cut);
    assert!(
        pair.link.accepted_count() >= 2,
        "expected automatic redial after cut, saw {} connection(s)",
        pair.link.accepted_count()
    );
}

/// (d) The raw bytes of a linked connection, captured on the wire in the test, hold no part of
/// either marker text that crossed in either direction.
#[test]
fn the_bytes_of_a_linked_connection_hold_no_part_of_a_marker_that_crossed() {
    let pair = NetworkJoined::with(&PACKS);
    let mia = pair.member("mia");
    let (a, b) = (&pair.first, &pair.second);
    let room = a.room(&[&mia]);

    let turn_marker = "cobalt-cedar-turn-sentinel-91827364";
    let note_marker = "amber-willow-note-sentinel-46372819";

    let turn = a.post(&room, turn_marker, json!([]));
    a.by(&mia, "talk.turn.post", turn);
    wait_for("turn marker crosses A -> B", || {
        let answer = b.call_as(&mia, &b.place, "talk.read.room", room_read(&room));
        answer["result"]["output"]["turns"]
            .to_string()
            .contains(turn_marker)
            .then_some(())
    });

    let written = b.by(
        &mia,
        "notes.create",
        note("observation", "MarkerNote", note_marker, &[]),
    );
    let view = json!({"note": written["note"]});
    let read_at_a = wait_for("note marker crosses B -> A", || {
        let answer = a.call_as(&mia, &a.place, "notes.brief.view", view.clone());
        (answer["result"]["answer"] == "done").then_some(answer)
    });
    assert_eq!(read_at_a["result"]["output"]["text"], note_marker);

    let wire = pair.link.captured_bytes();
    assert!(
        wire.len() > 256,
        "expected real wire bytes on linked connection, got {} bytes",
        wire.len()
    );
    assert_eq!(
        wire[0], TLS_RECORD_HANDSHAKE,
        "linked connection must begin with TLS 1.3 handshake record"
    );
    assert_eq!(
        pair.link.accepted_count(),
        1,
        "expected a single sealed TCP connection"
    );

    // Neither marker, nor any 6-byte part or hex encoding of either marker, appears on the wire.
    for marker in [turn_marker, note_marker] {
        assert!(
            !contains_bytes(&wire, marker.as_bytes()),
            "wire bytes leaked full marker {marker}"
        );
        for part in marker.as_bytes().windows(6) {
            assert!(
                !contains_bytes(&wire, part),
                "wire bytes leaked 6-byte part {:?} of marker {marker}",
                String::from_utf8_lossy(part)
            );
        }
        let hex_lower = core_base::hex::encode(marker.as_bytes());
        assert!(
            !contains_bytes(&wire, hex_lower.as_bytes()),
            "wire bytes leaked hex encoding of marker {marker}"
        );
    }
}

// --- Fix-hold tests (C1: explicit two-layer nonblocking TLS pump; C2: atomic standing install) ---

mod fix_hold {
    use super::*;
    use core_gate::open::Start;
    use core_secret::PublicKey;
    use host_node::door::ws_client::client_tls_config;
    use host_node::door::{
        OwnKey, ask, call_as, door_in, fresh_name, new_world_place, read_ws_door,
    };
    use host_node::outside::pump_lab::{
        self, LinkDir, LinkIo, PeerLink, PollObserver, PollSnapshot,
    };
    use host_node::outside::{DoorPath, Given, SharedPath};
    use host_node::{Host, Opening};
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, IsCa, Issuer as CaIssuer, KeyPair,
        KeyUsagePurpose,
    };
    use rustls::client::Resumption;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
    use rustls::{
        ClientConfig, ClientConnection, Connection, RootCertStore, ServerConfig, ServerConnection,
        StreamOwned,
    };
    use std::io;
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::os::fd::{AsRawFd, RawFd};
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier, Condvar, Mutex, mpsc};
    use std::thread;
    use std::time::{Duration, Instant};
    use tungstenite::Message;
    use tungstenite::protocol::{Role, WebSocketConfig, WebSocketContext};

    const SMALL_SOCK_BUF: libc::c_int = 4096;

    #[allow(unsafe_code)] // standard POSIX setsockopt for SO_SNDBUF / SO_RCVBUF on a valid fd
    fn set_sock_buf(fd: RawFd, opt: libc::c_int, bytes: libc::c_int) {
        // SAFETY: both buffer-size options read one c_int; bytes lives through the call.
        let rc = unsafe {
            libc::setsockopt(
                fd,
                libc::SOL_SOCKET,
                opt,
                (&raw const bytes).cast::<libc::c_void>(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        assert_eq!(rc, 0, "setsockopt failed: {}", io::Error::last_os_error());
    }

    fn tcp_pair(small_buf: Option<libc::c_int>) -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        if let Some(bytes) = small_buf {
            set_sock_buf(listener.as_raw_fd(), libc::SO_RCVBUF, bytes);
        }
        let addr = listener.local_addr().expect("local addr");
        let client = TcpStream::connect(addr).expect("connect loopback");
        let (server, _) = listener.accept().expect("accept loopback");
        for sock in [&client, &server] {
            let _ = sock.set_nodelay(true);
            sock.set_read_timeout(Some(PATIENCE)).expect("read timeout");
            sock.set_write_timeout(Some(PATIENCE))
                .expect("write timeout");
            if let Some(bytes) = small_buf {
                set_sock_buf(sock.as_raw_fd(), libc::SO_SNDBUF, bytes);
                set_sock_buf(sock.as_raw_fd(), libc::SO_RCVBUF, bytes);
            }
        }
        (client, server)
    }

    fn unlimited_ws(role: Role) -> WebSocketContext {
        let cfg = WebSocketConfig::default()
            .max_frame_size(None)
            .max_message_size(None);
        WebSocketContext::new(role, Some(cfg))
    }

    fn fresh_machine() -> (MachineId, PublicKey) {
        let mut ks = Keystore::in_memory();
        let handle = ks.generate();
        let key = ks.public(&handle).expect("public key");
        (MachineId::of_key(&key), key)
    }

    fn handshake_rpk_pair(
        mut client_tcp: TcpStream,
        mut server_tcp: TcpStream,
    ) -> ((ClientConnection, TcpStream), (ServerConnection, TcpStream)) {
        let server_cfg = pump_lab::rpk_server_config();
        let server_thread = thread::spawn(move || {
            let mut conn = ServerConnection::new(server_cfg).expect("server tls");
            while conn.is_handshaking() {
                match conn.complete_io(&mut server_tcp) {
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => panic!("server RPK handshake failed: {e}"),
                }
            }
            (conn, server_tcp)
        });
        let server_name = ServerName::try_from("oneiron.door").expect("dns name");
        let mut client_conn =
            ClientConnection::new(client_tls_config(), server_name).expect("client tls");
        while client_conn.is_handshaking() {
            match client_conn.complete_io(&mut client_tcp) {
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => panic!("client RPK handshake failed: {e}"),
            }
        }
        let server = server_thread.join().expect("server handshake thread");
        ((client_conn, client_tcp), server)
    }

    fn build_outer_tls_configs() -> (Arc<ClientConfig>, Arc<ServerConfig>) {
        let ca_key = KeyPair::generate().expect("ca key");
        let mut ca_params = CertificateParams::new(Vec::<String>::new()).expect("ca params");
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        ca_params
            .distinguished_name
            .push(DnType::CommonName, "fix-hold-outer-ca");
        let root_der = ca_params.self_signed(&ca_key).unwrap().der().to_vec();
        let issuer = CaIssuer::new(ca_params, ca_key);

        let leaf_key = KeyPair::generate().expect("leaf key");
        let leaf_params = CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap();
        let leaf_der = leaf_params
            .signed_by(&leaf_key, &issuer)
            .unwrap()
            .der()
            .to_vec();

        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let server_cfg = Arc::new(
            ServerConfig::builder_with_provider(Arc::clone(&provider))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![CertificateDer::from(leaf_der)],
                    PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
                )
                .unwrap(),
        );
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from(root_der)).unwrap();
        let mut client_cfg = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        client_cfg.resumption = Resumption::disabled();
        (Arc::new(client_cfg), server_cfg)
    }

    #[allow(clippy::type_complexity)]
    fn handshake_wss_pair(
        mut client_tcp: TcpStream,
        mut server_tcp: TcpStream,
    ) -> (
        (ClientConnection, ClientConnection, TcpStream),
        (ServerConnection, ServerConnection, TcpStream),
    ) {
        let (outer_client_cfg, outer_server_cfg) = build_outer_tls_configs();
        let inner_server_cfg = pump_lab::rpk_server_config();

        let server_thread = thread::spawn(move || {
            let mut outer = ServerConnection::new(outer_server_cfg).expect("outer server");
            while outer.is_handshaking() {
                match outer.complete_io(&mut server_tcp) {
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => panic!("outer server handshake failed: {e}"),
                }
            }
            let mut outer_stream = StreamOwned::new(outer, server_tcp);
            let mut inner = ServerConnection::new(inner_server_cfg).expect("inner server");
            while inner.is_handshaking() {
                match inner.complete_io(&mut outer_stream) {
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => panic!("inner server handshake failed: {e}"),
                }
            }
            let (outer, server_tcp) = outer_stream.into_parts();
            (inner, outer, server_tcp)
        });

        let outer_name = ServerName::try_from("127.0.0.1".to_string()).expect("ip server name");
        let mut outer = ClientConnection::new(outer_client_cfg, outer_name).expect("outer client");
        while outer.is_handshaking() {
            match outer.complete_io(&mut client_tcp) {
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => panic!("outer client handshake failed: {e}"),
            }
        }
        let mut outer_stream = StreamOwned::new(outer, client_tcp);
        let inner_name = ServerName::try_from("oneiron.door").expect("inner server name");
        let mut inner =
            ClientConnection::new(client_tls_config(), inner_name).expect("inner client");
        while inner.is_handshaking() {
            match inner.complete_io(&mut outer_stream) {
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => panic!("inner client handshake failed: {e}"),
            }
        }
        let (outer, client_tcp) = outer_stream.into_parts();
        let server = server_thread.join().expect("server wss handshake thread");
        ((inner, outer, client_tcp), server)
    }

    type PollSignal = Arc<(Mutex<Option<PollSnapshot>>, Condvar)>;

    fn make_poll_signal() -> (PollSignal, PollObserver) {
        let state: PollSignal = Arc::new((Mutex::new(None), Condvar::new()));
        let bg = Arc::clone(&state);
        let observer: PollObserver = Arc::new(move |snap| {
            let (lock, cvar) = &*bg;
            *lock.lock().unwrap() = Some(snap);
            cvar.notify_all();
        });
        (state, observer)
    }

    fn wait_poll(
        state: &PollSignal,
        pred: impl Fn(PollSnapshot) -> bool,
        label: &str,
    ) -> PollSnapshot {
        let (lock, cvar) = &**state;
        let deadline = Instant::now() + PATIENCE;
        let mut guard = lock.lock().unwrap();
        loop {
            if let Some(snap) = *guard
                && pred(snap)
            {
                return snap;
            }
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .unwrap_or_else(|| panic!("timed out waiting for poll state: {label}"));
            let (next, _) = cvar.wait_timeout(guard, remaining).unwrap();
            guard = next;
        }
    }

    fn latest_turns(state: &PollSignal) -> u64 {
        state.0.lock().unwrap().map_or(0, |s| s.turns)
    }

    type CountSignal = Arc<(Mutex<usize>, Condvar)>;

    fn attach_put_counter(given: &Given) -> CountSignal {
        let sig: CountSignal = Arc::new((Mutex::new(0), Condvar::new()));
        let bg = Arc::clone(&sig);
        given.set_put_observer(Arc::new(move |_, n| {
            let (lock, cvar) = &*bg;
            *lock.lock().unwrap() += n;
            cvar.notify_all();
        }));
        sig
    }

    fn wait_count(sig: &CountSignal, target: usize, label: &str) {
        let (lock, cvar) = &**sig;
        let deadline = Instant::now() + PATIENCE;
        let mut count = lock.lock().unwrap();
        while *count < target {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .unwrap_or_else(|| {
                    panic!("timed out waiting for {label}: saw {} of {target}", *count)
                });
            let (next, _) = cvar.wait_timeout(count, remaining).unwrap();
            count = next;
        }
    }

    /// Plaintext adapter for manual server-side test peers (no `StreamOwned` write-before-read).
    struct ConnPlain<'a, C>(&'a mut C);

    impl Read for ConnPlain<'_, ServerConnection> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.reader().read(buf)
        }
    }

    impl Write for ConnPlain<'_, ServerConnection> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.writer().write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.writer().flush()
        }
    }

    /// Encrypts one `PeerWireMsg::Units` message through `server_ws` -> `server_tls` into raw
    /// TLS ciphertext bytes without reading from the socket.
    fn encode_server_units_ciphertext(
        server_ws: &mut WebSocketContext,
        server_tls: &mut ServerConnection,
        frames: Vec<Vec<u8>>,
    ) -> Vec<u8> {
        let msg = Message::Binary(pump_lab::encode_units(frames).into());
        server_ws
            .write(&mut ConnPlain(server_tls), msg)
            .expect("peer ws write");
        server_ws
            .flush(&mut ConnPlain(server_tls))
            .expect("peer ws flush");
        let mut wire = Vec::new();
        while server_tls.wants_write() {
            server_tls.write_tls(&mut wire).expect("peer write_tls");
        }
        wire
    }

    /// Reads one complete `PeerWireMsg::Units` frame from a single-layer RPK server end.
    fn read_rpk_units(
        ws: &mut WebSocketContext,
        tls: &mut ServerConnection,
        tcp: &mut TcpStream,
    ) -> Vec<Vec<u8>> {
        loop {
            match ws.read(&mut ConnPlain(tls)) {
                Ok(Message::Binary(bytes)) => {
                    return pump_lab::decode_units(&bytes).expect("decode PeerWireMsg::Units");
                }
                Ok(Message::Ping(_) | Message::Pong(_)) => continue,
                Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => loop {
                    match tls.read_tls(tcp) {
                        Ok(0) => panic!("unexpected EOF reading RPK units"),
                        Ok(_) => {
                            tls.process_new_packets().expect("process RPK packets");
                            break;
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) => panic!("read_tls failed: {e}"),
                    }
                },
                other => panic!("unexpected ws.read result: {other:?}"),
            }
        }
    }

    /// Reads one complete `PeerWireMsg::Units` frame from a two-layer `wss://` server end
    /// (`tcp` -> `outer` -> `inner` -> `ws`).
    fn read_wss_units(
        ws: &mut WebSocketContext,
        inner: &mut ServerConnection,
        outer: &mut ServerConnection,
        tcp: &mut TcpStream,
    ) -> Vec<Vec<u8>> {
        loop {
            match ws.read(&mut ConnPlain(inner)) {
                Ok(Message::Binary(bytes)) => {
                    return pump_lab::decode_units(&bytes).expect("decode PeerWireMsg::Units");
                }
                Ok(Message::Ping(_) | Message::Pong(_)) => continue,
                Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
                other => panic!("unexpected wss ws.read result: {other:?}"),
            }
            let mut progressed = false;
            while inner.wants_read() {
                match inner.read_tls(&mut ConnPlain(outer)) {
                    Ok(0) => panic!("unexpected outer EOF reading wss units"),
                    Ok(_) => {
                        let st = inner.process_new_packets().expect("inner process packets");
                        progressed = true;
                        if st.plaintext_bytes_to_read() > 0 {
                            break;
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => panic!("inner read_tls from outer failed: {e}"),
                }
            }
            if progressed {
                continue;
            }
            loop {
                match outer.read_tls(tcp) {
                    Ok(0) => panic!("unexpected TCP EOF reading wss units"),
                    Ok(_) => {
                        outer.process_new_packets().expect("outer process packets");
                        break;
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => panic!("outer read_tls failed: {e}"),
                }
            }
        }
    }

    /// Socket wrapper that injects a configured number of `EINTR` errors on `Write::write`.
    struct InterruptWriteIo {
        tcp: TcpStream,
        remaining_eintr: Arc<AtomicUsize>,
        injected: Arc<AtomicUsize>,
    }

    impl Read for InterruptWriteIo {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.tcp.read(buf)
        }
    }

    impl Write for InterruptWriteIo {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let take = self
                .remaining_eintr
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_ok();
            if take {
                self.injected.fetch_add(1, Ordering::SeqCst);
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            self.tcp.write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.tcp.flush()
        }
    }

    impl LinkIo for InterruptWriteIo {
        fn raw_fd(&self) -> RawFd {
            self.tcp.as_raw_fd()
        }

        fn set_nonblocking(&self, on: bool) -> io::Result<()> {
            self.tcp.set_nonblocking(on)
        }

        fn set_timeouts(&self, timeout: Option<Duration>) -> io::Result<()> {
            self.tcp.set_read_timeout(timeout)?;
            self.tcp.set_write_timeout(timeout)
        }

        fn shutdown_handle(&self) -> io::Result<Arc<dyn Fn() + Send + Sync>> {
            let clone = self.tcp.try_clone()?;
            Ok(Arc::new(move || {
                let _ = clone.shutdown(Shutdown::Both);
            }))
        }
    }

    fn open_notes_host(data: &Path, keys: &Path, start: Start, path: DoorPath) -> Host {
        let mut opening = Opening::on_this_machine(data.to_path_buf(), keys.to_path_buf());
        opening.start = start;
        opening.first_person = "Ann".into();
        opening.compiled = vec![pack_notes::declaration()];
        opening.bodies = vec![Arc::new(pack_notes::body())];
        opening.forms = vec![pack_notes::forms];
        opening.ports.peer_fetch = Some(Arc::new(path.clone()));
        opening.path = SharedPath::new(path.clone());
        let mut host = Host::open(opening).expect("open host");
        host.hear_at_door(path.given());
        host.use_door_path(path);
        host
    }

    fn owner_act_door(door: &Path, verb: &str, place: Value, args: Value) -> Value {
        let params = json!({"verb": verb, "place": place, "args": args, "call": fresh_name()});
        for _ in 0..20 {
            let answer = ask(door, "call", &params).expect("door answers");
            match answer["result"]["answer"].as_str() {
                Some("done") => return answer["result"]["output"].clone(),
                Some("held") => {
                    let asks =
                        ask(door, "call", &json!({"verb": "checkin.open_asks"})).expect("asks");
                    for open in asks["result"]["output"].as_array().expect("asks array") {
                        let yes = json!({
                            "ask": open["ask"],
                            "reply": "ApproveOnce",
                            "proof": "ConfirmByHand",
                            "effect": open["effect"],
                        });
                        ask(
                            door,
                            "call",
                            &json!({"verb": "checkin.answer", "args": yes}),
                        )
                        .expect("confirm");
                    }
                }
                _ => panic!("{verb}: {answer}"),
            }
        }
        panic!("{verb}: never done");
    }

    pub(super) fn run_both_drain() {
        const BATCHES: usize = 64;
        const FRAME_BYTES: usize = 8 * 1024; // 512 KiB each direction simultaneously

        let (tcp_a, tcp_b) = tcp_pair(Some(SMALL_SOCK_BUF));
        let ((client_tls, tcp_a), (server_tls, tcp_b)) = handshake_rpk_pair(tcp_a, tcp_b);
        let (machine_a, key_a) = fresh_machine();
        let (machine_b, key_b) = fresh_machine();

        let given_a = Given::default();
        let given_b = Given::default();
        let got_a = attach_put_counter(&given_a);
        let got_b = attach_put_counter(&given_b);
        let (poll_a, obs_a) = make_poll_signal();
        let (poll_b, obs_b) = make_poll_signal();

        let link_a = PeerLink::new(
            unlimited_ws(Role::Client),
            Connection::Client(client_tls),
            None,
            tcp_a,
        )
        .with_observer(obs_a);
        let link_b = PeerLink::new(
            unlimited_ws(Role::Server),
            Connection::Server(server_tls),
            None,
            tcp_b,
        )
        .with_observer(obs_b);

        let given_a_bg = given_a.clone();
        let thread_a = thread::spawn(move || {
            pump_lab::run_link(link_a, machine_b, key_b, LinkDir::Outbound, &given_a_bg);
        });
        let given_b_bg = given_b.clone();
        let thread_b = thread::spawn(move || {
            pump_lab::run_link(link_b, machine_a, key_a, LinkDir::Inbound, &given_b_bg);
        });

        wait_poll(&poll_a, |s| s.turns >= 1, "link A installed");
        wait_poll(&poll_b, |s| s.turns >= 1, "link B installed");

        let start_together = Arc::new(Barrier::new(2));
        let send_a = {
            let g = given_a.clone();
            let b = Arc::clone(&start_together);
            thread::spawn(move || {
                b.wait();
                for seq in 0..BATCHES {
                    let mut frame = vec![u8::try_from(seq % 251).unwrap(); FRAME_BYTES];
                    frame[0] = b'A';
                    frame[1] = u8::try_from(seq).unwrap();
                    pump_lab::send_units(&g, machine_b, vec![frame]).expect("A sends batch");
                }
            })
        };
        let send_b = {
            let g = given_b.clone();
            let b = Arc::clone(&start_together);
            thread::spawn(move || {
                b.wait();
                for seq in 0..BATCHES {
                    let mut frame = vec![u8::try_from((seq + 17) % 251).unwrap(); FRAME_BYTES];
                    frame[0] = b'B';
                    frame[1] = u8::try_from(seq).unwrap();
                    pump_lab::send_units(&g, machine_a, vec![frame]).expect("B sends batch");
                }
            })
        };
        send_a.join().expect("feeder A");
        send_b.join().expect("feeder B");

        wait_count(&got_a, BATCHES, "all batches from B to arrive at A");
        wait_count(&got_b, BATCHES, "all batches from A to arrive at B");

        assert!(
            given_a.is_peer_connected(machine_b) && given_b.is_peer_connected(machine_a),
            "single peer connection must stay alive across bidirectional backpressure"
        );

        let at_a = given_a.take();
        let at_b = given_b.take();
        assert_eq!(at_a.len(), BATCHES);
        assert_eq!(at_b.len(), BATCHES);
        for (seq, (from, bytes)) in at_a.iter().enumerate() {
            assert_eq!(*from, machine_b);
            assert_eq!(bytes.len(), FRAME_BYTES);
            assert_eq!(bytes[0], b'B');
            assert_eq!(bytes[1], u8::try_from(seq).unwrap());
        }
        for (seq, (from, bytes)) in at_b.iter().enumerate() {
            assert_eq!(*from, machine_a);
            assert_eq!(bytes.len(), FRAME_BYTES);
            assert_eq!(bytes[0], b'A');
            assert_eq!(bytes[1], u8::try_from(seq).unwrap());
        }

        pump_lab::disconnect(&given_a, machine_b);
        pump_lab::disconnect(&given_b, machine_a);
        thread_a.join().expect("link A joins");
        thread_b.join().expect("link B joins");
    }

    pub(super) fn run_blocked_write_reads_without_spin() {
        let (tcp_client, tcp_server) = tcp_pair(Some(SMALL_SOCK_BUF));
        let ((client_tls, tcp_client), (mut server_tls, mut tcp_server)) =
            handshake_rpk_pair(tcp_client, tcp_server);
        let (machine_server, key_server) = fresh_machine();

        let given = Given::default();
        let got_inbound = attach_put_counter(&given);
        let (poll_sig, poll_obs) = make_poll_signal();
        let link = PeerLink::new(
            unlimited_ws(Role::Client),
            Connection::Client(client_tls),
            None,
            tcp_client,
        )
        .with_observer(poll_obs);

        let given_bg = given.clone();
        let link_thread = thread::spawn(move || {
            pump_lab::run_link(
                link,
                machine_server,
                key_server,
                LinkDir::Outbound,
                &given_bg,
            );
        });
        wait_poll(&poll_sig, |s| s.turns >= 1, "link installed");

        // Phase 1: peer stops reading. Send 16 KiB batches one at a time until kernel TCP returns
        // WouldBlock and the pump parks in poll_link with POLLOUT armed.
        let mut sent_outbound = 0usize;
        let blocked_snap = loop {
            let prev = latest_turns(&poll_sig);
            let payload = vec![u8::try_from(sent_outbound % 251).unwrap(); 16 * 1024];
            pump_lab::send_units(&given, machine_server, vec![payload]).expect("send outbound");
            sent_outbound += 1;
            let snap = wait_poll(&poll_sig, |s| s.turns > prev, "outbound pump turn");
            if snap.poll_out {
                break snap;
            }
            assert!(sent_outbound < 256, "socket send buffer never blocked");
        };
        let turns_before = blocked_snap.turns;

        // Phase 2: peer STILL reads nothing and sends N inbound messages (message #3 split into
        // two writes to also prove a partial TLS record does not spin).
        const INBOUND_N: usize = 8;
        let mut server_ws = unlimited_ws(Role::Server);
        for i in 0..INBOUND_N {
            let wire = encode_server_units_ciphertext(
                &mut server_ws,
                &mut server_tls,
                vec![format!("inbound-while-write-blocked-{i}").into_bytes()],
            );
            if i == 3 {
                let mid = wire.len() / 2;
                let before_half = latest_turns(&poll_sig);
                tcp_server
                    .write_all(&wire[..mid])
                    .expect("write first half");
                tcp_server.flush().expect("flush first half");
                let half_snap = wait_poll(
                    &poll_sig,
                    |s| s.turns > before_half,
                    "partial TLS record turn",
                );
                assert!(half_snap.poll_out, "still write-blocked on partial record");
                let before_rest = half_snap.turns;
                tcp_server
                    .write_all(&wire[mid..])
                    .expect("write second half");
                tcp_server.flush().expect("flush second half");
                wait_count(&got_inbound, i + 1, "split inbound message delivered");
                let full_snap = wait_poll(
                    &poll_sig,
                    |s| s.turns > before_rest,
                    "completed split record turn",
                );
                assert!(full_snap.poll_out, "still write-blocked after split record");
            } else {
                let prev = latest_turns(&poll_sig);
                tcp_server.write_all(&wire).expect("write inbound");
                tcp_server.flush().expect("flush inbound");
                wait_count(&got_inbound, i + 1, "inbound message delivered");
                let snap = wait_poll(&poll_sig, |s| s.turns > prev, "inbound turn parked");
                assert!(snap.poll_out, "still write-blocked after inbound message");
            }
        }

        // Code-derived turn bound (no clock): each of the 7 single-write messages takes 1 turn
        // (at most 2 if loopback splits one write), and the 1 split message takes 2 turns (at most
        // 3). Any spin while blocked on write exceeds this immediately.
        let turns_after = latest_turns(&poll_sig);
        let delta_turns = turns_after - turns_before;
        let max_turns_from_code: u64 = (2 * INBOUND_N + 2) as u64;
        assert!(
            delta_turns <= max_turns_from_code,
            "pump spun while write-blocked: {delta_turns} turns for {INBOUND_N} inbound messages \
             (bound from code: <= {max_turns_from_code})"
        );

        let received = given.take();
        assert_eq!(received.len(), INBOUND_N);
        for (i, (from, bytes)) in received.iter().enumerate() {
            assert_eq!(*from, machine_server);
            assert_eq!(bytes, format!("inbound-while-write-blocked-{i}").as_bytes());
        }

        // Phase 3: peer resumes reading; every blocked outbound batch drains cleanly.
        for i in 0..sent_outbound {
            let frames = read_rpk_units(&mut server_ws, &mut server_tls, &mut tcp_server);
            assert_eq!(frames.len(), 1);
            assert_eq!(frames[0].len(), 16 * 1024);
            assert_eq!(frames[0][0], u8::try_from(i % 251).unwrap());
        }

        pump_lab::disconnect(&given, machine_server);
        link_thread.join().expect("link joins");
    }

    pub(super) fn run_outer_tls_wouldblock_drains() {
        let (tcp_client, tcp_server) = tcp_pair(Some(SMALL_SOCK_BUF));
        let ((inner_c, outer_c, tcp_c), (mut inner_s, mut outer_s, mut tcp_s)) =
            handshake_wss_pair(tcp_client, tcp_server);
        let (machine_server, key_server) = fresh_machine();

        let given = Given::default();
        let (poll_sig, poll_obs) = make_poll_signal();
        let link = PeerLink::new(
            unlimited_ws(Role::Client),
            Connection::Client(inner_c),
            Some(outer_c),
            tcp_c,
        )
        .with_observer(poll_obs);

        let given_bg = given.clone();
        let link_thread = thread::spawn(move || {
            pump_lab::run_link(
                link,
                machine_server,
                key_server,
                LinkDir::Outbound,
                &given_bg,
            );
        });
        wait_poll(&poll_sig, |s| s.turns >= 1, "wss link installed");

        // Server does not read. Send 2 KiB batches one-by-one (far below inner TLS's 64 KiB
        // buffer limit) until the outer TLS record hits real kernel WouldBlock.
        let mut sent = 0usize;
        let blocked = loop {
            let prev = latest_turns(&poll_sig);
            let mut payload = vec![u8::try_from(sent % 251).unwrap(); 2048];
            payload[0] = b'W';
            payload[1] = u8::try_from(sent % 256).unwrap();
            pump_lab::send_units(&given, machine_server, vec![payload]).expect("send wss batch");
            sent += 1;
            let snap = wait_poll(&poll_sig, |s| s.turns > prev, "wss outbound turn");
            if snap.outer_wants_write {
                break snap;
            }
            assert!(sent < 512, "outer TLS write never hit WouldBlock");
        };

        assert!(
            blocked.outer_wants_write,
            "outer TLS layer must hold blocked ciphertext"
        );
        assert!(
            !blocked.inner_wants_write && !blocked.ws_dirty,
            "inner TLS and WebSocket already flushed into outer TLS: {blocked:?}"
        );
        assert!(
            blocked.poll_out,
            "pump must poll POLLOUT while outer TLS wants write"
        );

        // Open the socket simply by having the server read — NO other wake, NO further writes,
        // NO inbound traffic from the server.
        let mut server_ws = unlimited_ws(Role::Server);
        for i in 0..sent {
            let frames = read_wss_units(&mut server_ws, &mut inner_s, &mut outer_s, &mut tcp_s);
            assert_eq!(frames.len(), 1);
            assert_eq!(frames[0].len(), 2048);
            assert_eq!(frames[0][0], b'W');
            assert_eq!(frames[0][1], u8::try_from(i % 256).unwrap());
        }

        wait_poll(
            &poll_sig,
            |s| !s.poll_out && !s.outer_wants_write && !s.inner_wants_write && !s.ws_dirty,
            "outer TLS completely drained",
        );

        pump_lab::disconnect(&given, machine_server);
        link_thread.join().expect("wss link joins");
    }

    pub(super) fn run_removed_between_proof_and_install() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data_a = dir.path().join("a-data");
        let keys_a = dir.path().join("a-keys");
        let door_a = door_in(&keys_a);
        let path_a = DoorPath::new();
        let mut host_a = open_notes_host(&data_a, &keys_a, Start::OwnersKey, path_a.clone());
        let door_a_bg = door_a.clone();
        let thread_a = thread::spawn(move || {
            host_a.serve(&door_a_bg).expect("serve A");
        });

        let status_a = wait_for("host A door serves", || {
            ask(&door_a, "status", &json!({}))
                .ok()
                .and_then(|v| v.get("result").cloned())
        });
        let machine_a: MachineId =
            serde_json::from_value(status_a["machine"].clone()).expect("machine A id");
        let ws_a = wait_for("host A publishes ws-door", || read_ws_door(&keys_a).ok());

        let linked = ask(&door_a, "linked", &json!({})).expect("linked");
        let notes_decl_raw = linked["result"]["packs"]
            .as_array()
            .expect("packs array")
            .iter()
            .find(|p| p["name"] == "notes")
            .and_then(|p| p["declaration_raw"].as_str())
            .expect("notes declaration_raw")
            .to_owned();
        let installed = ask(
            &door_a,
            "call",
            &json!({"verb": "pack.install", "args_raw": notes_decl_raw, "call": fresh_name()}),
        )
        .expect("install notes");
        assert_eq!(installed["result"]["answer"], json!("done"), "{installed}");

        let world_place: Value =
            serde_json::from_str(&new_world_place()).expect("world place json");
        let owner_key = OwnKey::make(&dir.path().join("owner_key")).expect("owner key");
        let vault_id = serde_json::from_value(status_a["vault"].clone()).unwrap();
        let owner_person = serde_json::from_value(status_a["first_person"].clone()).unwrap();
        owner_act_door(
            &door_a,
            "people.enrol_key",
            Value::Null,
            json!(owner_key.enrol_args(vault_id, owner_person)),
        );

        let proxy = TcpLink::to(ws_a);
        let data_b = dir.path().join("b-data");
        let keys_b = dir.path().join("b-keys");
        let door_b = door_in(&keys_b);
        let path_b = DoorPath::new();
        path_b
            .peer_addr(machine_a, &proxy.addr())
            .expect("peer addr");
        let mut host_b = open_notes_host(&data_b, &keys_b, Start::Joining, path_b.clone());
        host_b.meet(machine_a);

        let offer_resp = ask(
            &door_a,
            "call",
            &json!({
                "verb": "machine.show_link",
                "args": {
                    "reach": "Vault",
                    "answer": {"owner": status_a["first_person"], "class": "Yours"},
                    "temporary": null,
                },
                "call": fresh_name(),
            }),
        )
        .expect("show_link");
        assert_eq!(
            offer_resp["result"]["answer"],
            json!("done"),
            "{offer_resp}"
        );
        let offer_bytes = core_base::hex::decode_vec_any_case(
            offer_resp["result"]["output_raw"]
                .as_str()
                .expect("offer_raw"),
        )
        .expect("decode offer_raw");
        let offer: core_machine::pairing::ChallengeBoundPin =
            postcard::from_bytes(&offer_bytes).expect("decode offer");
        let answer = host_b.answer_pairing(&offer).expect("B answers pairing");
        let answer_raw =
            core_base::hex::encode(&postcard::to_allocvec(&answer).expect("encode answer"));
        let redeem = ask(
            &door_a,
            "call",
            &json!({
                "verb": "machine.redeem",
                "args_raw": answer_raw,
                "call": fresh_name(),
            }),
        )
        .expect("redeem");
        assert_eq!(redeem["result"]["answer"], json!("done"), "{redeem}");

        let door_b_bg = door_b.clone();
        let thread_b = thread::spawn(move || {
            host_b.serve(&door_b_bg).expect("serve B");
        });
        wait_for("host B door serves", || {
            ask(&door_b, "status", &json!({})).ok().map(|_| ())
        });

        let status_b = wait_for("B joins A", || {
            let st = ask(&door_b, "status", &json!({})).ok()?["result"].clone();
            (st["joined"] == json!(true) && st["rooted"] == json!(true)).then_some(st)
        });
        let machine_b: MachineId =
            serde_json::from_value(status_b["machine"].clone()).expect("machine B id");

        wait_for("B answers notes.list for owner key", || {
            let params = json!({
                "verb": "notes.list",
                "place": world_place,
                "args": {},
                "call": fresh_name(),
            })
            .to_string();
            let (ans, _) = call_as(&door_b, &owner_key, &params).ok()?;
            (ans["result"]["answer"] == json!("done")).then_some(())
        });

        // Fast redial for B so mend immediately triggers the redial under test.
        let redial_params = json!({
            "verb": "setting.set",
            "place": Value::Null,
            "args": {
                "key": "machine.peer_redial_ms",
                "place": {"Machine": status_b["machine"]},
                "value": {"Int": 25},
            },
            "call": fresh_name(),
        })
        .to_string();
        let (set_res, _) = call_as(&door_b, &owner_key, &redial_params).expect("set redial");
        assert_eq!(set_res["result"]["answer"], json!("done"), "{set_res}");

        // Cut the connection and wait until both sides observe it closed.
        proxy.cut();
        proxy.wait_for_closed_count(1);
        wait_for("A observes disconnect", || {
            (!path_a.given().is_peer_connected(machine_b)).then_some(())
        });
        wait_for("B observes disconnect", || {
            (!path_b.given().is_peer_connected(machine_a)).then_some(())
        });

        // While cut, B creates a real signed note that MUST NOT be taken by A after B's removal.
        let b_secret_note = "b-note-created-before-removal-race-88412";
        let b_create_params = json!({
            "verb": "notes.create",
            "place": world_place,
            "args": note("observation", b_secret_note, b_secret_note, &[]),
            "call": fresh_name(),
        })
        .to_string();
        let (b_created, _) =
            call_as(&door_b, &owner_key, &b_create_params).expect("B creates note");
        assert_eq!(b_created["result"]["answer"], json!("done"), "{b_created}");
        let b_note_id = b_created["result"]["output"]["note"].clone();

        // Hold A's next peer-link installation right between WsAuth::BindPeer proof and install.
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        path_a.given().on_next_peer_install(Box::new(move |peer| {
            let _ = entered_tx.send(peer);
            let _ = release_rx.recv();
        }));

        // Mend the proxy: B redials, passes WsAuth::BindPeer while still standing, and parks at
        // the exact proof-to-install window on A.
        proxy.mend();
        let held_peer = entered_rx
            .recv_timeout(PATIENCE)
            .expect("B reached A's proof-to-install window");
        assert_eq!(held_peer, machine_b);

        // Commit `machine.remove(B)` on A while the link install is paused at the window, and
        // write a post-removal note on A that MUST NOT reach B (L1).
        owner_act_door(
            &door_a,
            "machine.remove",
            Value::Null,
            json!({"machine": machine_b}),
        );
        let a_secret_note = "a-note-after-removal-race-99217";
        let a_created = owner_act_door(
            &door_a,
            "notes.create",
            world_place.clone(),
            note("observation", a_secret_note, a_secret_note, &[]),
        );
        let a_note_id = a_created["note"].clone();

        // Release the install: A's atomic standing check must refuse installation and close the
        // connection immediately.
        release_tx.send(()).expect("release install hook");
        proxy.wait_for_closed_count(2);
        proxy.cut();

        assert!(
            !path_a.given().is_peer_connected(machine_b),
            "removed machine must have no open link on A after proof-to-install race"
        );

        // Verify L2 (no unit of B was taken by A) and L1 (no row of A reached B).
        let a_notes = owner_act_door(&door_a, "notes.list", world_place.clone(), json!({}));
        assert!(
            !a_notes.to_string().contains(b_secret_note),
            "A took a note from the removed machine (L2 violated): {a_notes}"
        );
        let a_view_b = ask(
            &door_a,
            "call",
            &json!({
                "verb": "notes.brief.view",
                "place": world_place,
                "args": {"note": b_note_id},
                "call": fresh_name(),
            }),
        )
        .expect("A views B note");
        assert_eq!(word(&a_view_b), "notes.no_such_note");

        let b_list_params = json!({
            "verb": "notes.list",
            "place": world_place,
            "args": {},
            "call": fresh_name(),
        })
        .to_string();
        let (b_notes, _) = call_as(&door_b, &owner_key, &b_list_params).expect("B lists notes");
        assert!(
            !b_notes.to_string().contains(a_secret_note),
            "removed machine B received a post-removal note from A (L1 violated): {b_notes}"
        );
        let b_view_a_params = json!({
            "verb": "notes.brief.view",
            "place": world_place,
            "args": {"note": a_note_id},
            "call": fresh_name(),
        })
        .to_string();
        let (b_view_a, _) = call_as(&door_b, &owner_key, &b_view_a_params).expect("B views A note");
        assert_eq!(word(&b_view_a), "notes.no_such_note");

        let _ = ask(&door_b, "stop", &json!({}));
        let _ = ask(&door_a, "stop", &json!({}));
        thread_b.join().expect("thread B joins");
        thread_a.join().expect("thread A joins");
    }

    pub(super) fn run_interrupted_write() {
        prove_interrupted_write_on_layer(false);
        prove_interrupted_write_on_layer(true);
    }

    fn prove_interrupted_write_on_layer(use_outer_tls: bool) {
        let (tcp_client, tcp_server) = tcp_pair(None);
        let (peer_id, _) = fresh_machine();
        let remaining_eintr = Arc::new(AtomicUsize::new(0));
        let injected = Arc::new(AtomicUsize::new(0));
        let (poll_sig, poll_obs) = make_poll_signal();

        let (link, mut server_inner, mut server_outer, mut tcp_server) = if use_outer_tls {
            let ((inner_c, outer_c, tcp_c), (inner_s, outer_s, tcp_s)) =
                handshake_wss_pair(tcp_client, tcp_server);
            let io = InterruptWriteIo {
                tcp: tcp_c,
                remaining_eintr: Arc::clone(&remaining_eintr),
                injected: Arc::clone(&injected),
            };
            let link = PeerLink::new(
                unlimited_ws(Role::Client),
                Connection::Client(inner_c),
                Some(outer_c),
                io,
            )
            .with_observer(poll_obs);
            (link, inner_s, Some(outer_s), tcp_s)
        } else {
            let ((inner_c, tcp_c), (inner_s, tcp_s)) = handshake_rpk_pair(tcp_client, tcp_server);
            let io = InterruptWriteIo {
                tcp: tcp_c,
                remaining_eintr: Arc::clone(&remaining_eintr),
                injected: Arc::clone(&injected),
            };
            let link = PeerLink::new(
                unlimited_ws(Role::Client),
                Connection::Client(inner_c),
                None,
                io,
            )
            .with_observer(poll_obs);
            (link, inner_s, None, tcp_s)
        };

        let (ctrl, handle) =
            pump_lab::prepare_queued(link, peer_id, Given::default()).expect("prepare_queued");
        // Wait until the pump is parked in poll_link before queueing.
        wait_poll(
            &poll_sig,
            |s| s.turns >= 1 && !s.poll_out,
            "initial idle poll",
        );

        const COUNT: usize = 5;
        for i in 0..COUNT {
            let payload = format!("eintr-msg-{i}-outer-{use_outer_tls}").into_bytes();
            ctrl.push_units_silent(vec![payload])
                .expect("push queued message");
        }
        // Arm two EINTR errors on the write path, then send EXACTLY ONE wake byte.
        remaining_eintr.store(2, Ordering::SeqCst);
        ctrl.wake_once().expect("single wake");

        let mut server_ws = unlimited_ws(Role::Server);
        for i in 0..COUNT {
            let frames = match server_outer.as_mut() {
                Some(outer) => {
                    read_wss_units(&mut server_ws, &mut server_inner, outer, &mut tcp_server)
                }
                None => read_rpk_units(&mut server_ws, &mut server_inner, &mut tcp_server),
            };
            assert_eq!(
                frames,
                vec![format!("eintr-msg-{i}-outer-{use_outer_tls}").into_bytes()],
                "message {i} must arrive intact with no second wake"
            );
        }
        assert_eq!(
            injected.load(Ordering::SeqCst),
            2,
            "both EINTR write interruptions must have fired"
        );
        wait_poll(
            &poll_sig,
            |s| !s.poll_out && !s.inner_wants_write && !s.outer_wants_write && !s.ws_dirty,
            "drained after EINTR",
        );

        ctrl.stop();
        handle.join().expect("pump thread joins cleanly");
    }
}

/// (a) Two machines over one small-buffer connection both send past their send buffers and
/// rustls's 64 KB buffer limit at the same time; every unit arrives both ways under an
/// event-bounded wait with no deadlock and no connection reset.
#[test]
fn both_machines_sending_past_their_send_buffers_at_once_both_drain() {
    fix_hold::run_both_drain();
}

/// (b) When the peer stops reading and the link is blocked on write (`POLLOUT`), the link still
/// takes every inbound unit (including a split TLS record) and its loop-turn count stays strictly
/// within the code-derived bound (no spin).
#[test]
fn a_link_blocked_on_write_with_bytes_to_read_reads_them_and_does_not_spin() {
    fix_hold::run_blocked_write_reads_without_spin();
}

/// (c) Over two-layer `wss://` (inner TLS 1.3 RPK inside outer WebPKI TLS), a write whose outer
/// TLS record meets kernel `WouldBlock` while inner TLS and WebSocket are already empty polls
/// `POLLOUT` and drains when the socket opens with NO other wake or event.
#[test]
fn an_outer_tls_record_blocked_on_write_goes_out_when_the_socket_opens() {
    fix_hold::run_outer_tls_wouldblock_drains();
}

/// (d) Holds peer-link installation at the exact window between proof (`WsAuth::BindPeer`) and
/// install, commits `machine.remove` on the door loop there, and releases install: no link is
/// open afterward, no row of A reaches B (L1), and no unit of B is taken by A (L2).
#[test]
fn a_machine_removed_between_its_proof_and_its_link_gets_no_link() {
    fix_hold::run_removed_between_proof_and_install();
}

/// (e) An `Interrupted` (`EINTR`) on the write path while more messages are queued retries in place
/// and sends every queued message with no second wake (proved on both direct TLS 1.3 RPK and
/// two-layer `wss://`).
#[test]
fn an_interrupted_write_leaves_no_message_in_the_queue() {
    fix_hold::run_interrupted_write();
}
