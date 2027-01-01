//! One dialling side, one vault. The proxy controls the network independently of the two hosts.

use crate::door_support::{Serving, open, signed};
use crate::tls::TestCa;
use core_base::hex;
use core_gate::open::Start;
use core_machine::{MachineId, PEER_REDIAL_DEFAULT_MS, PURPOSE_WS_DOOR_PROOF};
use core_secret::Keystore;
use host_node::door::ws_client::{
    PEER_PROOF_HEADER, PeerLinkProof, SealedStream, TLS_RECORD_HANDSHAKE, client_tls_config,
    connect_peer_stream, read_and_verify_peer_greeting, refusal_word,
};
use host_node::door::{self, REFUSAL_HEADER, door_in, read_ws_door};
use host_node::outside::pump_lab::{self, LinkDir, LinkIo, PeerLink, PollObserver, PollSnapshot};
use host_node::outside::{DoorPath, Given};
use host_node::{Host, Opening};
use proofs_host::Machine;
use proofs_host::joined::{NetworkJoined, TcpLink};
use proofs_host::program::{Home, PATIENCE, note, output, read, text, wait_for, word, world};
use rustls::client::Resumption;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, Connection, RootCertStore, ServerConnection};
use serde_json::json;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::fd::{AsFd, AsRawFd, RawFd};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex, mpsc};
use std::thread;
use std::time::Duration;
use tungstenite::Message;
use tungstenite::protocol::{Role, WebSocketConfig, WebSocketContext};

const PACKS: [&str; 2] = ["notes", "talk"];

#[test]
fn one_sealed_connection_carries_rows_both_ways_and_catches_up_after_a_cut() {
    let pair = NetworkJoined::with(&PACKS);
    let (a, b) = (&pair.first, &pair.second);
    assert_eq!(
        a.setting("machine.peer_redial_ms"),
        json!(PEER_REDIAL_DEFAULT_MS)
    );
    let mia = pair.member("mia");
    let room = a.room(&[&mia]);
    let turns = || {
        let args = json!({"room":room,"after":null,"rows":16});
        let answer = b.call_as(&mia, &b.place, "talk.read.room", args);
        (answer["result"]["answer"] == "done")
            .then(|| answer["result"]["output"]["turns"].to_string())
    };

    let turn_marker = "cobalt-cedar-turn-sentinel-91827364";
    let note_marker = "amber-willow-note-sentinel-46372819";
    for (turn, memo, cut) in [
        (turn_marker, note_marker, false),
        ("Posted at A while cut", "Written at B while cut", true),
    ] {
        if cut {
            pair.cut();
            for home in [a, b] {
                assert_eq!(
                    home.ask("status", json!({}))["result"]["vault"],
                    a.status["vault"]
                );
            }
        }
        a.by(&mia, "talk.turn.post", a.post(&room, turn, json!([])));
        let written = b.by(
            &mia,
            "notes.create",
            note("observation", "Glaze", memo, &[]),
        );
        let view = || {
            a.call_as(
                &mia,
                &a.place,
                "notes.brief.view",
                json!({"note":written["note"]}),
            )
        };
        if cut {
            assert!(!turns().unwrap().contains(turn));
            assert_eq!(word(&view()), "notes.no_such_note");
            pair.mend();
        }
        wait_for("A's post at B", || turns()?.contains(turn).then_some(()));
        wait_for("B's note at A", || {
            let answer = view();
            (answer["result"]["answer"] == "done" && answer["result"]["output"]["text"] == memo)
                .then_some(())
        });
        if cut {
            assert!(pair.link.accepted_count() >= 2);
        } else {
            assert_eq!(pair.link.accepted_count(), 1);
        }
    }

    let wire = pair.link.captured_bytes();
    assert!(wire.len() > 256);
    assert_eq!(wire[0], TLS_RECORD_HANDSHAKE);
    for marker in [
        turn_marker,
        note_marker,
        "Posted at A while cut",
        "Written at B while cut",
    ] {
        let encoded = hex::encode(marker.as_bytes());
        for part in marker.as_bytes().windows(6).chain([encoded.as_bytes()]) {
            assert!(
                !wire.windows(part.len()).any(|w| w == part),
                "visible in transcript: {part:?}"
            );
        }
    }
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

#[test]
fn a_key_that_is_no_machine_of_the_vault_dials_and_is_handed_nothing_and_nothing_of_it_is_taken() {
    let a = Home::with(&PACKS);
    let mia = a.person("mia");
    a.member(&mia);
    let room = a.room(&[&mia]);
    let held_turn = "Vault A turn that no outsider may read.";
    let held_note = "Vault A note that no outsider may read.";
    a.by(&mia, "talk.turn.post", a.post(&room, held_turn, json!([])));
    a.by(
        &mia,
        "notes.create",
        note("observation", "Private", held_note, &[]),
    );
    let machine = MachineId(a.machine_id());
    let addr = a.ws_door();

    let mut store = Keystore::in_memory();
    let key = store.generate();
    let signer = store.signer_for(&key, PURPOSE_WS_DOOR_PROOF).unwrap();
    let dial = || SealedStream::connect_tcp(&addr, Some(PATIENCE)).unwrap();
    let (tls, binding) = dial();
    let error = connect_peer_stream(
        tls,
        binding,
        &format!("wss://{addr}/door"),
        machine,
        &signer,
    )
    .err()
    .expect("an unknown machine must be refused");
    let reason = core_machine::words::UNKNOWN_MACHINE;
    assert_eq!(refusal_word(&error), Some(reason.as_str()));

    // Inspect the entire refusal, including any bytes beyond a declared Content-Length.
    let (mut tls, binding) = dial();
    let (proved, salt) = read_and_verify_peer_greeting(&mut tls, &binding, machine).unwrap();
    let proof = PeerLinkProof::sign(&signer, &binding, &salt, &proved);
    let proof_hex = hex::encode(&serde_json::to_vec(&proof).unwrap());
    write!(
        tls,
        "GET /door HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\n\
             Sec-WebSocket-Version: 13\r\n\
             {PEER_PROOF_HEADER}: {proof_hex}\r\n\r\n"
    )
    .unwrap();
    tls.flush().unwrap();
    let mut raw = String::new();
    if let Err(e) = tls.read_to_string(&mut raw) {
        assert!(
            matches!(
                e.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset
            ),
            "{e}"
        );
    }
    let (headers, body) = raw.split_once("\r\n\r\n").unwrap();
    assert!(headers.starts_with("HTTP/1.1 401 "), "{raw}");
    assert!(
        headers
            .lines()
            .any(|line| line.split_once(':').is_some_and(|(name, value)| {
                name.eq_ignore_ascii_case(REFUSAL_HEADER) && value.trim() == reason.as_str()
            })),
        "{raw}"
    );
    assert!(body.is_empty());
    assert!(!raw.contains(held_turn) && !raw.contains(held_note));

    let proxy = TcpLink::to(addr);
    let mut stranger = Home::of_its_own(&PACKS);
    assert_ne!(stranger.status["vault"], a.status["vault"]);
    let foreign = "stranger-note-must-not-cross-310942";
    stranger.note("observation", "Stranger", foreign, &[]);
    stranger.set_machine("machine.peer_redial_ms", json!({"Int":50}));
    stranger.with_peer(text(&a.status["machine"]), &proxy.addr());
    proxy.wait_for_closed_count(1);
    assert!(proxy.accepted_count() >= 1);
    assert!(
        !a.owner("notes.list", json!({}))
            .to_string()
            .contains(foreign)
    );
    assert!(!a.turns(&room, 16).to_string().contains(foreign));
    let notes = stranger.owner("notes.list", json!({})).to_string();
    assert!(!notes.contains(held_note) && !notes.contains(held_turn));
}

fn notes_host(folder: &Machine, start: Start, path: &DoorPath) -> Host {
    let opening = Opening {
        start,
        first_person: "Ann".into(),
        compiled: vec![pack_notes::declaration()],
        bodies: vec![Arc::new(pack_notes::body())],
        forms: vec![pack_notes::forms],
        ..Opening::on_this_machine(folder.data(), folder.keys())
    };
    open(opening, path.clone()).unwrap()
}

#[test]
fn a_machine_removed_between_its_proof_and_its_link_gets_no_link() {
    let (first, second) = (Machine::new(), Machine::new());
    let (path_a, path_b) = (DoorPath::new(), DoorPath::new());
    let a = Serving::new(
        notes_host(&first, Start::OwnersKey, &path_a),
        door_in(&first.keys()),
        None,
    );
    let status = a.status();
    let machine_a = read(&status["machine"]);
    a.install("notes");
    let owner = a.enrol(&first.folder().join("owner"), &status);
    let proxy = TcpLink::to(wait_for("A's WebSocket door", || {
        read_ws_door(&first.keys()).ok()
    }));
    path_b.peer_addr(machine_a, &proxy.addr()).unwrap();
    let mut host = notes_host(&second, Start::Joining, &path_b);
    host.meet(machine_a);
    let shown = a.send(json!({"verb":"machine.show_link", "args":{
        "reach":"Vault","answer":{"owner":status["first_person"], "class":"Yours"}, "temporary":null,
    }}));
    let raw = hex::decode_vec_any_case(text(&shown["output_raw"])).unwrap();
    let answer = host
        .answer_pairing(&postcard::from_bytes(&raw).unwrap())
        .unwrap();
    let answer_raw = hex::encode(&postcard::to_allocvec(&answer).unwrap());
    a.send(json!({"verb":"machine.redeem","args_raw":answer_raw}));

    let b = Serving::new(host, door_in(&second.keys()), None);
    let machine_b: MachineId = wait_for("B joins A", || {
        let status = b.status();
        (status["joined"] == true && status["rooted"] == true).then(|| read(&status["machine"]))
    });

    let place = world();
    let list = json!({"verb":"notes.list","place":place,"args":{}});
    wait_for("B recognises the owner", || {
        let (ans, _) = door::call_as(&b.door, &owner, &list.to_string()).ok()?;
        (ans["result"]["answer"] == "done").then_some(())
    });
    output(signed(
        &b.door,
        &owner,
        json!({"verb":"setting.set","args":{
            "key":"machine.peer_redial_ms","place":{"Machine":machine_b},"value":{"Int":25}
        }}),
    ));
    proxy.cut();
    proxy.wait_for_closed_count(1);
    wait_for("both disconnected", || {
        (!path_a.given().is_peer_connected(machine_b)
            && !path_b.given().is_peer_connected(machine_a))
        .then_some(())
    });

    let create = |marker: &str| {
        json!({
            "verb":"notes.create","place":place,"args":note("observation",marker,marker,&[])
        })
    };
    let before = "b-note-created-before-removal-race-88412";
    let note_b = output(signed(&b.door, &owner, create(before)));

    // Pause precisely after BindPeer proof, before installing the new link.
    let (entered, held) = mpsc::channel();
    let (release, proceed) = mpsc::channel();
    path_a.given().on_next_peer_install(Box::new(move |peer| {
        entered.send(peer).unwrap();
        let _ = proceed.recv();
    }));
    proxy.mend();
    assert_eq!(held.recv_timeout(PATIENCE).unwrap(), machine_b);
    a.confirm(json!({"verb":"machine.remove","args":{"machine":machine_b}}));
    let after = "a-note-after-removal-race-99217";
    let note_a = a.send(create(after))["output"].take();
    release.send(()).unwrap();
    proxy.wait_for_closed_count(2);
    proxy.cut();
    assert!(!path_a.given().is_peer_connected(machine_b));

    for (host, forbidden, foreign) in [(&a, before, note_b), (&b, after, note_a)] {
        let local = output(signed(&host.door, &owner, list.clone()));
        assert!(!local.to_string().contains(forbidden), "{local}");
        assert!(foreign["note"].is_string());
        let view =
            json!({"verb":"notes.brief.view", "place":place,"args":{"note":foreign["note"]}});
        assert_eq!(
            word(&signed(&host.door, &owner, view)),
            "notes.no_such_note"
        );
    }
    b.stop();
    a.stop();
}

const SMALL_SOCK_BUF: libc::c_int = 4096;

#[allow(unsafe_code)]
fn set_sock_buf(socket: &impl AsFd, opt: libc::c_int, bytes: libc::c_int) {
    assert!(matches!(opt, libc::SO_SNDBUF | libc::SO_RCVBUF));
    // SAFETY: the socket stays borrowed while either buffer-size option reads a live c_int.
    let rc = unsafe {
        libc::setsockopt(
            socket.as_fd().as_raw_fd(),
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
        set_sock_buf(&listener, libc::SO_RCVBUF, bytes);
    }
    let addr = listener.local_addr().expect("local addr");
    let client = TcpStream::connect(addr).expect("connect loopback");
    let (server, _) = listener.accept().expect("accept loopback");
    for sock in [&client, &server] {
        sock.set_nodelay(true).unwrap();
        sock.set_read_timeout(Some(PATIENCE)).expect("read timeout");
        sock.set_write_timeout(Some(PATIENCE))
            .expect("write timeout");
        if let Some(bytes) = small_buf {
            set_sock_buf(sock, libc::SO_SNDBUF, bytes);
            set_sock_buf(sock, libc::SO_RCVBUF, bytes);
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

struct Endpoint<T> {
    tcp: TcpStream,
    inner: T,
    outer: Option<T>,
}

impl<T> Endpoint<T> {
    fn negotiate<D>(mut tcp: TcpStream, mut inner: T, mut outer: Option<T>) -> Self
    where
        T: std::ops::DerefMut<Target = rustls::ConnectionCommon<D>>,
        D: rustls::SideData,
    {
        fn handshake<D: rustls::SideData>(
            conn: &mut rustls::ConnectionCommon<D>,
            io: &mut (impl Read + Write),
        ) {
            while conn.is_handshaking() {
                match conn.complete_io(io) {
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => panic!("TLS handshake: {e}"),
                }
            }
        }
        if let Some(outer) = &mut outer {
            handshake(outer, &mut tcp);
            handshake(&mut inner, &mut rustls::Stream::new(outer, &mut tcp));
        } else {
            handshake(&mut inner, &mut tcp);
        }
        Self { tcp, inner, outer }
    }
}

fn endpoints(
    layered: bool,
    buffer: Option<libc::c_int>,
) -> (Endpoint<ClientConnection>, Endpoint<ServerConnection>) {
    let (client, server) = tcp_pair(buffer);
    let (client_tls, server_tls) = if layered {
        let ca = TestCa::new("127.0.0.1");
        let mut roots = RootCertStore::empty();
        roots.add(ca.root_der.into()).unwrap();
        let mut cfg =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth();
        cfg.resumption = Resumption::disabled();
        let ip = ServerName::try_from("127.0.0.1").unwrap();
        (
            Some(ClientConnection::new(Arc::new(cfg), ip).unwrap()),
            Some(ServerConnection::new(ca.server_config).unwrap()),
        )
    } else {
        (None, None)
    };
    let incoming = thread::spawn(move || {
        let inner = ServerConnection::new(pump_lab::rpk_server_config()).unwrap();
        Endpoint::negotiate(server, inner, server_tls)
    });
    let name = ServerName::try_from("oneiron.door").unwrap();
    let inner = ClientConnection::new(client_tls_config(), name).unwrap();
    (
        Endpoint::negotiate(client, inner, client_tls),
        incoming.join().unwrap(),
    )
}

impl Endpoint<ClientConnection> {
    fn link<I: LinkIo>(self, wrap: impl FnOnce(TcpStream) -> I) -> PeerLink<I> {
        PeerLink::new(
            unlimited_ws(Role::Client),
            Connection::Client(self.inner),
            self.outer,
            wrap(self.tcp),
        )
    }
}

// Draining must never wake the other end with a write. A normal rustls Stream
// may flush queued ciphertext while reading.
struct Incoming<'a>(&'a mut ServerConnection, &'a mut dyn Read);

impl Read for Incoming<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.0.reader().read(buf) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                result => return result,
            }
            match self.0.read_tls(self.1) {
                Ok(0) => return Ok(0),
                Ok(_) => {
                    self.0.process_new_packets().unwrap();
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

impl Write for Incoming<'_> {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        panic!("draining woke the peer")
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Endpoint<ServerConnection> {
    fn expect(&mut self, ws: &mut WebSocketContext, expected: Vec<u8>) {
        let mut outer;
        let source: &mut dyn Read = match &mut self.outer {
            Some(conn) => {
                outer = Incoming(conn, &mut self.tcp);
                &mut outer
            }
            None => &mut self.tcp,
        };
        let Message::Binary(bytes) = ws.read(&mut Incoming(&mut self.inner, source)).unwrap()
        else {
            panic!("expected units")
        };
        assert_eq!(pump_lab::decode_units(&bytes).unwrap(), [expected]);
    }

    fn encrypt(&mut self, ws: &mut WebSocketContext, frame: Vec<u8>) -> Vec<u8> {
        let mut plain = io::Cursor::new(Vec::new());
        let msg = Message::Binary(pump_lab::encode_units(vec![frame]).into());
        ws.write(&mut plain, msg).unwrap();
        ws.flush(&mut plain).unwrap();
        self.inner.writer().write_all(plain.get_ref()).unwrap();
        let mut wire = Vec::new();
        while self.inner.wants_write() {
            self.inner.write_tls(&mut wire).unwrap();
        }
        wire
    }
}

#[derive(Default)]
struct Signal<T> {
    value: Mutex<T>,
    changed: Condvar,
}

impl<T: Copy + std::fmt::Debug> Signal<T> {
    fn update(&self, f: impl FnOnce(&mut T)) {
        f(&mut self.value.lock().unwrap());
        self.changed.notify_all();
    }
    #[track_caller]
    fn until(&self, ready: impl Fn(T) -> bool) -> T {
        let (current, _) = self
            .changed
            .wait_timeout_while(self.value.lock().unwrap(), PATIENCE, |v| !ready(*v))
            .unwrap();
        assert!(ready(*current), "timed out at {current:?}");
        *current
    }
}

type Polls = Signal<Option<PollSnapshot>>;

impl Polls {
    fn observe(self: &Arc<Self>) -> PollObserver {
        let polls = self.clone();
        Arc::new(move |event| polls.update(|s| *s = Some(event)))
    }
    fn after(&self, turn: u64) -> PollSnapshot {
        self.until(|s| s.is_some_and(|p| p.turns > turn)).unwrap()
    }
    fn turns(&self) -> u64 {
        self.value.lock().unwrap().unwrap().turns
    }
    fn blocked(&self, turn: u64, layered: bool) -> Option<PollSnapshot> {
        let status = self.after(turn);
        if !status.poll_out || (layered && !status.outer_wants_write) {
            return None;
        }
        // A delayed ACK can free a loopback write even without a peer read.
        let (parked, _) = self
            .changed
            .wait_timeout_while(
                self.value.lock().unwrap(),
                Duration::from_millis(500),
                |poll| *poll == Some(status),
            )
            .unwrap();
        (*parked == Some(status)).then_some(status)
    }
    fn drained(&self) {
        self.until(|s| {
            s.is_some_and(|p| {
                !p.poll_out && !p.outer_wants_write && !p.inner_wants_write && !p.ws_dirty
            })
        });
    }
}

struct Pump {
    peer: MachineId,
    given: Given,
    received: Arc<Signal<usize>>,
    polls: Arc<Polls>,
    worker: thread::JoinHandle<()>,
}

impl Pump {
    fn start(link: PeerLink<TcpStream>, direction: LinkDir) -> Self {
        let key = door::OwnKey::in_memory().public();
        let peer = MachineId::of_key(&key);
        let given = Given::default();
        let received = Arc::new(Signal::<usize>::default());
        let counter = received.clone();
        given.set_put_observer(Arc::new(move |_, n| counter.update(|count| *count += n)));
        let polls = Arc::new(Polls::default());
        let link = link.with_observer(polls.observe());
        let worker = {
            let given = given.clone();
            thread::spawn(move || pump_lab::run_link(link, peer, key, direction, &given))
        };
        polls.after(0);
        Self {
            given,
            peer,
            received,
            polls,
            worker,
        }
    }
    fn send(&self, payload: Vec<u8>) {
        pump_lab::send_units(&self.given, self.peer, vec![payload]).unwrap();
    }
    fn expect(&self, count: usize, payload: impl Fn(usize) -> Vec<u8>) {
        self.received.until(|n| n >= count);
        let frames = self.given.take();
        assert_eq!(frames.len(), count);
        for (i, (from, bytes)) in frames.into_iter().enumerate() {
            assert_eq!(from, self.peer);
            assert_eq!(bytes, payload(i));
        }
    }
    fn stop(self) {
        pump_lab::disconnect(&self.given, self.peer);
        self.worker.join().unwrap();
    }
}

#[test]
fn both_machines_sending_past_their_send_buffers_at_once_both_drain() {
    const BATCHES: usize = 64;
    let (client, server) = endpoints(false, Some(SMALL_SOCK_BUF));
    let inbound = PeerLink::new(
        unlimited_ws(Role::Server),
        Connection::Server(server.inner),
        None,
        server.tcp,
    );
    let a = Pump::start(client.link(std::convert::identity), LinkDir::Outbound);
    let b = Pump::start(inbound, LinkDir::Inbound);
    let payload = |from, seq| {
        let offset = if from == b'A' { 0 } else { 17 };
        let mut bytes = vec![u8::try_from(seq + offset).unwrap(); 8 * 1024];
        bytes[0] = from;
        bytes[1] = u8::try_from(seq).unwrap();
        bytes
    };
    let start = Barrier::new(2);
    thread::scope(|s| {
        for (side, name) in [(&a, b'A'), (&b, b'B')] {
            let barrier = &start;
            s.spawn(move || {
                barrier.wait();
                for seq in 0..BATCHES {
                    side.send(payload(name, seq));
                }
            });
        }
    });
    a.expect(BATCHES, |i| payload(b'B', i));
    b.expect(BATCHES, |i| payload(b'A', i));
    assert!(a.given.is_peer_connected(a.peer) && b.given.is_peer_connected(b.peer));
    a.stop();
    b.stop();
}

fn stalled(
    layered: bool,
    limit: usize,
    payload: impl Fn(usize) -> Vec<u8>,
) -> (Pump, Endpoint<ServerConnection>, usize, PollSnapshot) {
    let (client, server) = endpoints(layered, Some(SMALL_SOCK_BUF));
    let pump = Pump::start(client.link(std::convert::identity), LinkDir::Outbound);
    for i in 0..limit {
        let turn = pump.polls.turns();
        pump.send(payload(i));
        if let Some(blocked) = pump.polls.blocked(turn, layered) {
            return (pump, server, i + 1, blocked);
        }
    }
    panic!("kernel socket never blocked")
}

#[test]
fn a_link_blocked_on_write_with_bytes_to_read_reads_them_and_does_not_spin() {
    const INBOUND: usize = 8;
    let outgoing = |i: usize| vec![u8::try_from(i % 251).unwrap(); 16 * 1024];
    let incoming = |i: usize| format!("inbound-while-write-blocked-{i}").into_bytes();
    let (pump, mut server, sent, blocked) = stalled(false, 256, outgoing);
    let mut ws = unlimited_ws(Role::Server);
    for i in 0..INBOUND {
        let wire = server.encrypt(&mut ws, incoming(i));
        let send = |socket: &mut TcpStream, bytes: &[u8], complete: bool| {
            let before = pump.polls.turns();
            socket.write_all(bytes).unwrap();
            if complete {
                pump.received.until(|n| n == i + 1);
            }
            let parked = pump.polls.after(before);
            assert!(
                parked.poll_out,
                "inbound {i} (complete: {complete}): {parked:?}"
            );
        };
        if i == 3 {
            let (first, last) = wire.split_at(wire.len() / 2);
            send(&mut server.tcp, first, false);
            send(&mut server.tcp, last, true);
        } else {
            send(&mut server.tcp, &wire, true);
        }
    }
    // Allow two turns for each loopback write, including the split TLS record.
    assert!(pump.polls.turns() - blocked.turns <= 2 * (INBOUND as u64 + 1));
    pump.expect(INBOUND, incoming);
    for i in 0..sent {
        server.expect(&mut ws, outgoing(i));
    }
    pump.stop();
}

#[test]
fn an_outer_tls_record_blocked_on_write_goes_out_when_the_socket_opens() {
    // Keep each batch well below rustls's inner buffer size.
    let payload = |i: usize| {
        let mut frame = vec![u8::try_from(i % 251).unwrap(); 2048];
        frame[0] = b'W';
        frame[1] = u8::try_from(i % 256).unwrap();
        frame
    };
    let (pump, mut server, sent, blocked) = stalled(true, 512, payload);
    assert!(blocked.outer_wants_write && blocked.poll_out);
    assert!(!blocked.inner_wants_write && !blocked.ws_dirty);
    let mut ws = unlimited_ws(Role::Server);
    for i in 0..sent {
        server.expect(&mut ws, payload(i));
    }
    pump.polls.drained();
    pump.stop();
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

#[test]
fn an_interrupted_write_leaves_no_message_in_the_queue() {
    for layered in [false, true] {
        let (client, mut server) = endpoints(layered, None);
        let peer = MachineId::of_key(&door::OwnKey::in_memory().public());
        let remaining = Arc::new(AtomicUsize::new(0));
        let injected = Arc::new(AtomicUsize::new(0));
        let polls = Arc::new(Polls::default());
        let link = client
            .link(|tcp| InterruptWriteIo {
                tcp,
                remaining_eintr: remaining.clone(),
                injected: injected.clone(),
            })
            .with_observer(polls.observe());
        let (ctrl, worker) = pump_lab::prepare_queued(link, peer, Given::default()).unwrap();
        polls.until(|s| s.is_some_and(|p| p.turns >= 1 && !p.poll_out));
        let payloads = (0..5).map(|i| format!("eintr-msg-{i}-outer-{layered}").into_bytes());
        for payload in payloads.clone() {
            ctrl.push_units_silent(vec![payload]).unwrap();
        }
        remaining.store(2, Ordering::SeqCst);
        ctrl.wake_once().unwrap();
        let mut ws = unlimited_ws(Role::Server);
        for payload in payloads {
            server.expect(&mut ws, payload);
        }
        assert_eq!(injected.load(Ordering::SeqCst), 2);
        polls.drained();
        ctrl.stop();
        worker.join().unwrap();
    }
}
