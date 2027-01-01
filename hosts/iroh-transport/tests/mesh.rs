//! Production Mesh endpoints on loopback. Only these tests' private relays
//! may carry traffic. No external discovery or public relay is used.
use core_machine::MachineId;
use core_replica::{
    path::{PURPOSE_PEER_PROOF, PURPOSE_TRANSPORT_BINDING, transport_binding_message},
    words::PEER_UNREACHABLE,
};
use core_secret::{Keystore, PurposeSigner};
use host_iroh_transport::{
    BindingFault, BulkOutboundRoom,
    BulkSendOutcome::{AlreadyInFlight, Sent},
    EndpointBinding, Judgement,
    Lane::{self, Bulk, Interactive},
    MAX_DIRECT_ADDRS, MAX_RELAYS, Mesh, MeshConfig,
    Outcome::{Closed, Connected, Refused},
    PUBLIC_RELAYS_FOR_DEVELOPMENT_VAR,
    PathKind::{self, Direct, Relayed},
    PeerTicket, RelayChoice,
    Side::{Accepted, Dialed},
    TransportIdentity, alpn,
    join::{Client, Listener, Step},
    words,
};
use std::{
    collections::BTreeSet,
    net::Ipv4Addr,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

fn signer() -> PurposeSigner {
    let mut store = Keystore::in_memory();
    let key = store.generate();
    store.signer_for(&key, PURPOSE_TRANSPORT_BINDING).unwrap()
}

fn identity() -> TransportIdentity {
    TransportIdentity::of_machine(&signer()).unwrap()
}

fn loopback() -> MeshConfig {
    MeshConfig {
        listen: vec!["127.0.0.1:0".parse().unwrap()],
        judge_wait: Duration::from_secs(3),
        ..MeshConfig::default()
    }
}

fn replica_only() -> Judgement {
    Judgement::Admitted(BTreeSet::from([alpn::REPLICA.to_vec()]))
}

const UNKNOWN: &str = "machine.unknown_machine";

struct Node {
    mesh: Mesh,
    admits: BTreeSet<MachineId>,
}

impl Node {
    fn start(id: &TransportIdentity, config: MeshConfig, direct: bool) -> Self {
        Self {
            mesh: Mesh::start(id, config, direct).unwrap(),
            admits: BTreeSet::new(),
        }
    }

    fn local() -> Self {
        Self::start(&identity(), loopback(), true)
    }

    fn follow(&self) -> Vec<MachineId> {
        self.mesh.follow(&mut |machine, _| {
            if self.admits.contains(&machine) {
                replica_only()
            } else {
                Judgement::Refused(UNKNOWN.into())
            }
        })
    }

    /// Only the dialer gets a ticket. The receiver learns the other binding on arrival.
    fn pair(&mut self, peer: &mut Self) -> (MachineId, MachineId) {
        let me = self.mesh.machine();
        let other = self.mesh.add_peer(peer.mesh.ticket()).unwrap();
        assert_eq!(other, peer.mesh.machine());
        self.admits.insert(other);
        peer.admits.insert(me);
        (me, other)
    }

    fn revoke(&mut self, id: MachineId) {
        assert!(self.admits.remove(&id));
        assert_eq!(self.follow(), [id]);
        assert!(!self.mesh.is_connected(id));
    }

    fn take(&self, peer: &Node, count: usize) -> Vec<(MachineId, Vec<u8>)> {
        let mut got = Vec::new();
        until("receive", &[self, peer], || {
            got.extend(self.mesh.take());
            got.len() >= count
        });
        assert_eq!(got.len(), count);
        got
    }

    fn send(&self, peer: &Node, frames: &[(Lane, Vec<u8>)]) {
        until("send", &[self, peer], || {
            self.mesh.send(peer.mesh.machine(), frames.to_vec()).is_ok()
        });
    }

    /// The first nonempty take must contain the whole batch, in send order.
    fn batch(&self, peer: &Node, bytes: Vec<Vec<u8>>) {
        let frames: Vec<_> = bytes
            .into_iter()
            .map(|frame| (Interactive, frame))
            .collect();
        self.send(peer, &frames);
        let mut got = Vec::new();
        until("atomic delivery", &[self, peer], || {
            got = peer.mesh.take();
            !got.is_empty()
        });
        assert_eq!(got.len(), frames.len());
        for ((from, actual), (_, expected)) in got.into_iter().zip(frames) {
            assert_eq!(from, self.mesh.machine());
            assert!(actual == expected, "frame changed in transit");
        }
    }

    fn wait_connected(&self, peer: &Node) {
        until("both ends connected", &[self, peer], || {
            self.mesh.is_connected(peer.mesh.machine())
                && peer.mesh.is_connected(self.mesh.machine())
        });
    }

    fn held_prefix(&self, sender: &Node) {
        until("held bulk prefix", &[self, sender], || {
            self.mesh.peer_bulk_bytes_in(sender.mesh.machine()) > 0
        });
    }
}

fn wait(stage: &str, seconds: u64, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !done() {
        assert!(
            Instant::now() < deadline,
            "{stage} not reached within {seconds}s"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn until(stage: &str, nodes: &[&Node], mut done: impl FnMut() -> bool) {
    wait(stage, 20, || {
        for n in nodes {
            n.follow();
        }
        done()
    });
}

fn pair(config: MeshConfig) -> (Node, Node, MachineId, MachineId) {
    let mut a = Node::start(&identity(), config.clone(), true);
    let mut b = Node::start(&identity(), config, true);
    let (ma, mb) = a.pair(&mut b);
    (a, b, ma, mb)
}

fn assert_path(a: &Node, b: &Node, kind: PathKind) {
    assert_eq!(a.mesh.path_to(b.mesh.machine()), Some(kind));
    for (node, peer, side) in [(a, b, Dialed), (b, a, Accepted)] {
        let rows = node.mesh.receipts();
        assert!(
            rows.iter().any(|r| r.side == side
                && r.machine == Some(peer.mesh.machine())
                && r.outcome == Connected(kind)),
            "{rows:?}"
        );
    }
}

#[test]
fn a_transport_identity_is_derived_from_the_machine_key_alone_and_binds_only_its_own_endpoint() {
    let mut store = Keystore::in_memory();
    let handle = store.generate();
    let signer = store
        .signer_for(&handle, PURPOSE_TRANSPORT_BINDING)
        .unwrap();
    let own = TransportIdentity::of_machine(&signer).unwrap();
    let reopened = store
        .signer_for(&handle, PURPOSE_TRANSPORT_BINDING)
        .unwrap();
    assert_eq!(
        own.endpoint_id(),
        TransportIdentity::of_machine(&reopened)
            .unwrap()
            .endpoint_id()
    );
    assert_eq!(own.machine(), MachineId::of_key(&signer.public()));
    assert_ne!(own.endpoint_id().as_bytes(), signer.public().as_bytes());
    let other = identity();
    assert_ne!(own.endpoint_id(), other.endpoint_id());
    let peer = store.signer_for(&handle, PURPOSE_PEER_PROOF).unwrap();
    assert_eq!(
        TransportIdentity::of_machine(&peer).unwrap_err(),
        BindingFault::WrongPurpose
    );
    let mut endpoint = own.binding().clone();
    endpoint.endpoint = *other.endpoint_id().as_bytes();
    let mut machine = own.binding().clone();
    machine.machine = other.machine();
    for binding in [endpoint, machine] {
        assert_eq!(binding.check().unwrap_err(), BindingFault::NotSigned);
    }
}

#[test]
fn a_ticket_reads_back_and_a_forged_or_cut_one_is_refused() {
    let mut ticket = Node::local().mesh.ticket();
    assert!(ticket.direct.iter().any(|a| a.ip().is_loopback()));
    assert!(ticket.relays.is_empty());
    let text = ticket.to_text();
    assert_eq!(PeerTicket::from_text(&text).unwrap(), ticket);
    assert!(PeerTicket::from_text(&text[..text.len() - 4]).is_err());
    let mut forged = ticket.clone();
    forged.binding.endpoint = *identity().endpoint_id().as_bytes();
    assert!(PeerTicket::from_text(&forged.to_text()).is_err());

    ticket.direct = vec!["127.0.0.1:4242".parse().unwrap()];
    ticket.relays = vec!["https://relay.example.org".into()];
    assert_eq!(PeerTicket::from_text(&ticket.to_text()).unwrap(), ticket);
    let mut bytes = postcard::to_allocvec(&ticket).unwrap();
    bytes.push(0xaa);
    let body = data_encoding::BASE32_NOPAD
        .encode(&bytes)
        .to_ascii_lowercase();
    assert!(PeerTicket::from_text(&format!("oneiron-peer1:{body}")).is_err());
    for bad in ["127.0.0.1:0", "0.0.0.0:4242"] {
        ticket.direct = vec![bad.parse().unwrap()];
        assert!(PeerTicket::from_text(&ticket.to_text()).is_err());
    }
    ticket.direct = (1..=MAX_DIRECT_ADDRS + 1)
        .map(|p| (Ipv4Addr::LOCALHOST, p as u16).into())
        .collect();
    assert!(PeerTicket::from_text(&ticket.to_text()).is_err());
    ticket.direct.pop();
    ticket.relays = (0..=MAX_RELAYS)
        .map(|i| format!("https://r{i}.example.org"))
        .collect();
    assert!(PeerTicket::from_text(&ticket.to_text()).is_err());
    ticket.relays.pop();
    assert_eq!(PeerTicket::from_text(&ticket.to_text()).unwrap(), ticket);
}

#[test]
fn a_mixed_ticket_installs_only_the_dialable_loopback_route() {
    let (mut a, mut b) = (Node::local(), Node::local());
    let (ma, mb) = (a.mesh.machine(), b.mesh.machine());
    let mut ticket = b.mesh.ticket();
    let local = ticket
        .direct
        .into_iter()
        .find(|a| a.ip().is_loopback())
        .unwrap();
    ticket.direct = [
        "169.254.1.2:4242",
        "224.0.0.1:4242",
        "0.1.2.3:1",
        "169.254.1.2:1",
        "224.0.0.1:1",
        "239.255.255.255:1",
        "240.0.0.1:1",
        "255.255.255.255:1",
        "[fe80::1]:1",
        "[febf::1]:1",
        "[ff02::1]:1",
        "[::ffff:0.1.2.3]:1",
        "[::ffff:169.254.1.2]:1",
        "[::ffff:224.0.0.1]:1",
        "[::ffff:255.255.255.255]:1",
        "[fe80::1]:4242",
        "[::ffff:255.255.255.255]:4242",
    ]
    .map(|addr| addr.parse().unwrap())
    .to_vec();
    ticket.direct.insert(2, local);
    ticket.direct.push(local);
    a.mesh.add_peer(ticket).unwrap();
    assert_eq!(a.mesh.direct_route_count(mb), 1);
    assert_eq!(a.mesh.peer_tickets()[0].direct, [local]);
    a.admits.insert(mb);
    b.admits.insert(ma);
    until("mixed ticket", &[&a, &b], || {
        a.mesh.path_to(mb) == Some(Direct) && b.mesh.is_connected(ma)
    });
}

#[test]
fn discovery_is_the_roster_alone_and_nothing_is_dialed_outside_it() {
    let mut a = Node::local();
    assert_eq!(a.mesh.address_lookups(), 1);
    let stranger = identity().machine();
    let send = |to| {
        a.mesh
            .send(to, vec![(Interactive, b"x".to_vec())])
            .unwrap_err()
    };
    assert_eq!(send(stranger).word, PEER_UNREACHABLE);
    a.follow();
    assert_eq!(a.mesh.counts().connections, 0);
    assert!(!a.mesh.has_route(stranger));

    let b = Node::local();
    let mb = a.mesh.add_peer(b.mesh.ticket()).unwrap();
    a.follow();
    for _ in 0..3 {
        assert_eq!(send(mb).word, PEER_UNREACHABLE);
        a.follow();
        b.follow();
    }
    let attempts = |n: &Node| {
        let counts = n.mesh.counts();
        (counts.connections, counts.accepts_refused)
    };
    thread::sleep(Duration::from_millis(200));
    assert_eq!(attempts(&b), (0, 0));
    let newest = &a.mesh.receipts()[0];
    assert_eq!(newest.outcome, Refused(UNKNOWN.into()));
    assert!(newest.repeats >= 3);

    // Calling dial directly must not bypass either refusal or revocation.
    a.mesh.dial(mb);
    thread::sleep(Duration::from_millis(200));
    b.follow();
    assert_eq!(attempts(&b), (0, 0));
    assert_eq!(a.mesh.receipts()[0].outcome, Refused(UNKNOWN.into()));
    let mut c = Node::local();
    let (_, mc) = a.pair(&mut c);
    a.batch(&c, vec![b"hi".to_vec()]);
    let before = attempts(&c);
    a.revoke(mc);
    a.mesh.add_peer(c.mesh.ticket()).unwrap();
    a.mesh.dial(mc);
    thread::sleep(Duration::from_millis(200));
    a.follow();
    c.follow();
    assert!(!a.mesh.is_connected(mc));
    assert_eq!(attempts(&c), before);
    assert_eq!(
        a.mesh.receipts()[0].outcome,
        Refused(words::MACHINE_REVOKED.into())
    );
}

#[test]
fn ordered_batches_follow_both_limits_and_receipts_identify_the_dialer() {
    let (a, b, _, _) = pair(loopback());
    let frames = [0, 1, 2, 3, 4, 9].map(|i| vec![i; 3]);
    a.batch(&b, frames.to_vec());
    assert_path(&a, &b, Direct);
    b.batch(&a, vec![b"back".to_vec()]);
    assert_eq!(a.mesh.counts().connections, 1);
    assert_eq!(b.mesh.counts().connections, 1);
    a.batch(&b, (0..12).map(|i| vec![i; 1 << 20]).collect());

    let (a, b, _, _) = pair(MeshConfig {
        largest_frame: 64 << 10,
        largest_batch: 512 << 10,
        ..loopback()
    });
    a.batch(&b, vec![vec![0x5A; 64 << 10]]);
    a.batch(&b, (1..=4).map(|i| vec![i; 32 << 10]).collect());
}

#[test]
fn a_known_transport_identity_alone_never_opens_a_stream() {
    let other = Judgement::Admitted(BTreeSet::from([b"oneiron/other/1".to_vec()]));
    let refused = Judgement::Refused("machine.not_standing".into());
    for (judge, word) in [
        (Some(refused), "machine.not_standing"),
        (Some(other), words::PROTOCOL_NOT_GRANTED),
        (None, words::AWAITING_JUDGEMENT),
    ] {
        let mut a = Node::local();
        let b = Mesh::start(
            &identity(),
            MeshConfig {
                judge_wait: Duration::from_millis(400),
                ..loopback()
            },
            true,
        )
        .unwrap();
        let mb = a.mesh.add_peer(b.ticket()).unwrap();
        let ma = b.add_peer(a.mesh.ticket()).unwrap();
        a.admits.insert(mb);
        let refusal = |mesh: &Mesh| {
            mesh.receipts()
                .into_iter()
                .find(|r| matches!(r.outcome, Refused(_)))
        };
        until(word, &[&a], || {
            if let Some(verdict) = &judge {
                b.follow(&mut |_, _| verdict.clone());
            }
            let _ = a.mesh.send(mb, vec![(Interactive, b"secret".to_vec())]);
            refusal(&b).is_some() && refusal(&a.mesh).is_some()
        });
        let row = refusal(&b).unwrap();
        assert_eq!(
            (row.side, row.machine, row.outcome),
            (Accepted, Some(ma), Refused(word.into()))
        );
        assert!(b.take().is_empty());
        assert_eq!(b.counts().connections, 0);
        assert_eq!(b.counts().interactive_frames_in, 0);
        assert!(!a.mesh.is_connected(mb));
    }
    let b = Node::local();
    let closed = present(&b.mesh.ticket(), None);
    assert!(
        format!("{closed:?}").contains(words::ENDPOINT_UNKNOWN),
        "{closed:?}"
    );
    let row = &b.mesh.receipts()[0];
    assert_eq!(row.outcome, Refused(words::ENDPOINT_UNKNOWN.into()));
    assert_eq!(row.machine, None);
    assert!(b.mesh.take().is_empty());
}

#[test]
fn interactive_frames_pass_a_held_bulk_frame_on_the_same_connection_and_the_bulk_frame_arrives_whole()
 {
    let (a, b, ma, mb) = pair(loopback());
    a.batch(&b, vec![b"hello".to_vec()]);
    let artifact: Vec<_> = (0..(4u32 << 20))
        .map(|i| (i.wrapping_mul(2654435761) >> 24) as u8)
        .collect();
    b.mesh.hold_bulk_receive(true);
    a.mesh.send(mb, vec![(Bulk, artifact.clone())]).unwrap();
    b.held_prefix(&a);
    assert!(b.mesh.counts().bulk_bytes_in < artifact.len() as u64);

    let room = b"room.posted: lunch at noon?".repeat(20);
    let note = b"note.edited: the plan, version 7".repeat(20);
    a.mesh
        .send(
            mb,
            vec![(Interactive, room.clone()), (Interactive, note.clone())],
        )
        .unwrap();
    assert_eq!(b.take(&a, 2), [(ma, room), (ma, note)]);
    assert_eq!(b.mesh.counts().bulk_frames_in, 0);
    assert!(b.mesh.counts().bulk_bytes_in < artifact.len() as u64);
    let sent = a.mesh.counts();
    assert_eq!(sent.connections, 1);
    assert!(sent.interactive_stored_bytes_out < sent.interactive_plain_bytes_out);
    b.mesh.hold_bulk_receive(false);
    assert!(b.take(&a, 1) == [(ma, artifact)]);
}

#[test]
fn keyed_bulk_counts_once_until_each_completion() {
    let (a, b, ma, mb) = pair(loopback());
    a.wait_connected(&b);
    let (key, other) = ([1; 32], [2; 32]);
    let send = |key, frame| a.mesh.send_bulk_keyed(mb, key, frame);
    let size = 2 << 20;
    b.mesh.hold_bulk_receive(true);
    assert_eq!(send(key, vec![1; size]), Ok(Sent));
    b.held_prefix(&a);
    assert!(a.mesh.is_bulk_in_flight(mb, key));
    let room = a.mesh.bulk_outbound_room(mb);
    assert_eq!(send(key, vec![9]), Ok(AlreadyInFlight));
    assert_eq!(a.mesh.bulk_outbound_room(mb), room);
    assert_eq!(a.mesh.counts().bulk_frames_out, 0);
    assert_eq!(send(other, vec![2]), Ok(Sent));

    b.mesh.hold_bulk_receive(false);
    let mut got = b.take(&a, 2);
    got.sort_unstable_by_key(|(_, f)| f.len());
    assert!(got == [(ma, vec![2]), (ma, vec![1; size])]);
    until("writers finished", &[&a, &b], || {
        [key, other]
            .iter()
            .all(|&k| !a.mesh.is_bulk_in_flight(mb, k))
    });
    assert_eq!(a.mesh.counts().bulk_frames_out, 2);
    assert_eq!(send(key, vec![3]), Ok(Sent));
    assert_eq!(b.take(&a, 1), [(ma, vec![3])]);
}

#[test]
fn keyed_bulk_reserves_nothing_before_a_grant_or_beyond_the_limit_and_resets_on_reconnect() {
    let limit = 2 << 20;
    let mut a = Node::start(
        &identity(),
        MeshConfig {
            largest_frame: limit,
            ..loopback()
        },
        true,
    );
    let id_b = identity();
    let mut b = Node::start(&id_b, loopback(), true);
    // Only B gets a ticket so A cannot redial the old address after restart.
    let (mb, ma) = b.pair(&mut a);
    let key = [4; 32];
    let refused = b.mesh.send_bulk_keyed(ma, key, vec![1]).unwrap_err();
    assert_eq!(refused.word, PEER_UNREACHABLE);
    assert_eq!(
        b.mesh.receipts()[0].outcome,
        Refused(words::AWAITING_JUDGEMENT.into())
    );
    assert_eq!(b.mesh.bulk_outbound_room(ma), None);
    assert!(!a.mesh.awaits_judgement());
    assert_eq!(a.mesh.counts().connections, 0);

    a.wait_connected(&b);
    let room = a.mesh.bulk_outbound_room(mb).unwrap();
    let oversized = a
        .mesh
        .send_bulk_keyed(mb, key, vec![0; limit + 1])
        .unwrap_err();
    assert_eq!(oversized.word, PEER_UNREACHABLE);
    assert!(!a.mesh.is_bulk_in_flight(mb, key));
    assert_eq!(a.mesh.bulk_outbound_room(mb), Some(room));

    b.mesh.hold_bulk_receive(true);
    assert_eq!(a.mesh.send_bulk_keyed(mb, key, vec![1; limit]), Ok(Sent));
    b.held_prefix(&a);
    assert!(a.mesh.is_bulk_in_flight(mb, key));
    b.revoke(ma);
    until("A sees cut", &[&a, &b], || !a.mesh.is_connected(mb));
    assert!(!a.mesh.is_bulk_in_flight(mb, key));
    assert_eq!(a.mesh.bulk_outbound_room(mb), None);
    b.mesh.close();
    b = Node::start(&id_b, loopback(), true);
    b.pair(&mut a);
    a.wait_connected(&b);
    assert_eq!(a.mesh.bulk_outbound_room(mb), Some(room));
    assert_eq!(a.mesh.send_bulk_keyed(mb, key, vec![2]), Ok(Sent));
    assert_eq!(b.take(&a, 1), [(ma, vec![2])]);
}

#[test]
fn peer_bulk_bytes_in_tracks_progress_per_peer_independently() {
    let (a, mut receiver, ma, to) = pair(loopback());
    let mut b = Node::local();
    let (mb, _) = b.pair(&mut receiver);
    a.wait_connected(&receiver);
    b.wait_connected(&receiver);
    let sizes = [(ma, 128 << 10), (mb, 256 << 10)];
    let progress = |id| receiver.mesh.peer_bulk_bytes_in(id);
    receiver.mesh.hold_bulk_receive(true);
    let mut expected = [0, 0];
    for (i, sender) in [&a, &b].into_iter().enumerate() {
        let (peer, size) = sizes[i];
        sender
            .mesh
            .send(to, vec![(Bulk, vec![i as u8 + 1; size])])
            .unwrap();
        receiver.held_prefix(sender);
        expected[i] = progress(peer);
        assert!(expected[i] < size as u64);
        assert_eq!([progress(ma), progress(mb)], expected);
    }
    assert!(receiver.mesh.take().is_empty());
    receiver.mesh.hold_bulk_receive(false);
    let got = receiver.take(&a, 2);
    for (id, size) in sizes {
        assert!(
            got.iter()
                .any(|(from, frame)| *from == id && frame.len() == size)
        );
        assert_eq!(progress(id), size as u64);
    }
    assert_eq!(progress(identity().machine()), 0);
    assert_eq!(receiver.mesh.counts().bulk_bytes_in, 384 << 10);
}

#[test]
fn bulk_outbound_room_reflects_budget_and_wakes_on_release() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (b, a, mb, _) = pair(loopback());
    a.wait_connected(&b);
    let full = a.mesh.bulk_outbound_room(mb).unwrap();
    assert_eq!(full.available_bytes, full.max_bytes);
    assert_eq!(full.available_frames, full.max_frames);
    let size = 2 << 20;
    b.mesh.hold_bulk_receive(true);
    a.mesh.send(mb, vec![(Bulk, vec![1; size])]).unwrap();
    b.held_prefix(&a);
    let expected = BulkOutboundRoom {
        available_bytes: full.max_bytes - size,
        available_frames: full.max_frames - 1,
        ..full
    };
    assert_eq!(a.mesh.bulk_outbound_room(mb), Some(expected));
    // Re-enter the mesh inside the callback to observe the restored room.
    let sender = Arc::new(a.mesh);
    let weak = Arc::downgrade(&sender);
    let woke = Arc::new(AtomicBool::new(false));
    let seen = woke.clone();
    sender.set_wake(Arc::new(move || {
        if weak
            .upgrade()
            .is_some_and(|mesh| mesh.bulk_outbound_room(mb) == Some(full))
        {
            seen.store(true, Ordering::Relaxed);
        }
    }));
    b.mesh.hold_bulk_receive(false);
    until("sender woke", &[&b], || {
        woke.load(Ordering::Relaxed) && b.mesh.counts().bulk_frames_in == 1
    });
    assert_eq!(sender.bulk_outbound_room(mb), Some(full));
}

#[test]
fn revocation_cuts_the_live_connection_drops_a_partial_frame_and_refuses_the_redial() {
    let (a, mut b, ma, mb) = pair(loopback());
    a.batch(&b, vec![b"before".to_vec()]);
    b.mesh.hold_bulk_receive(true);
    a.mesh.send(mb, vec![(Bulk, vec![5; 4 << 20])]).unwrap();
    b.held_prefix(&a);
    b.revoke(ma);
    b.mesh.hold_bulk_receive(false);
    until("A sees the cut", &[&a, &b], || !a.mesh.is_connected(mb));
    thread::sleep(Duration::from_millis(200));
    b.follow();
    assert!(b.mesh.take().is_empty());
    assert_eq!(b.mesh.counts().bulk_frames_in, 0);
    let closed = a
        .mesh
        .receipts()
        .into_iter()
        .find(|r| matches!(r.outcome, Closed(_)))
        .unwrap();
    assert_eq!(closed.outcome, Closed(words::MACHINE_REVOKED.into()));

    until("refused redial", &[&a, &b], || {
        if matches!(b.mesh.receipts()[0].outcome, Refused(_)) {
            return true;
        }
        let _ = a.mesh.send(mb, vec![(Interactive, b"after".to_vec())]);
        false
    });
    let rows = b.mesh.receipts();
    assert_eq!(rows[0].outcome, Refused(words::MACHINE_REVOKED.into()));
    assert!(rows[1..].iter().any(|r| r.outcome == Connected(Direct)));
    assert!(rows.windows(2).all(|w| w[0].seq > w[1].seq));
    assert!(b.mesh.take().is_empty());
    assert!(!a.mesh.is_connected(mb));
}

#[test]
fn both_simultaneous_dialers_keep_the_same_connection() {
    let (a, b, ma, mb) = pair(loopback());
    b.mesh.add_peer(a.mesh.ticket()).unwrap();
    let barrier = &std::sync::Barrier::new(2);
    thread::scope(|scope| {
        for (node, peer) in [(&a, mb), (&b, ma)] {
            scope.spawn(move || {
                barrier.wait();
                node.follow();
                node.mesh.dial(peer);
            });
        }
    });

    // During the race each side may briefly report a different link. Require
    // the same receipts and opposite surviving sides for 300 ms continuously.
    let sides = |node: &Node, peer| {
        let rows = node.mesh.receipts();
        let mut live = rows
            .iter()
            .filter(|r| matches!(r.outcome, Connected(_)) && r.machine == Some(peer));
        let duplicates = rows
            .iter()
            .filter(|r| matches!(&r.outcome,Closed(w)|Refused(w) if w==words::DUPLICATE_CONNECTION))
            .count();
        (live.next().map(|r| r.side), live.count(), duplicates)
    };
    let mut last = None;
    let mut since = Instant::now();
    until("link settled", &[&a, &b], || {
        let seq = (a.mesh.receipts_seq(), b.mesh.receipts_seq());
        let (left, _, da) = sides(&a, mb);
        let (right, _, db) = sides(&b, ma);
        let consistent = matches!((left,right),
            (Some(Dialed),Some(Accepted)) if da+db==0 || ma<mb
        ) || matches!((left,right),
            (Some(Accepted),Some(Dialed)) if da+db==0 || mb<ma
        );
        if last.replace(seq) != Some(seq)
            || !consistent
            || !a.mesh.is_connected(mb)
            || !b.mesh.is_connected(ma)
        {
            since = Instant::now();
        }
        since.elapsed() >= Duration::from_millis(300)
    });
    for (node, peer) in [(&a, mb), (&b, ma)] {
        let (side, extra, closed) = sides(node, peer);
        assert!(
            node.mesh.is_connected(peer) && side.is_some() && extra <= closed,
            "{:?}",
            node.mesh.receipts()
        );
    }
    a.batch(&b, vec![b"one link a->b".to_vec()]);
    b.batch(&a, vec![b"one link b->a".to_vec()]);
}

#[test]
fn stalled_interactive_writes_refuse_a_mixed_send_then_accept_a_maximum_frame() {
    let max = 65 << 20;
    let (a, b, ma, mb) = pair(MeshConfig {
        largest_frame: max,
        largest_batch: max,
        ..loopback()
    });
    a.wait_connected(&b);
    let blocks = (0..8).map(|_| (Interactive, vec![0; 8 << 20])).collect();
    a.mesh.send(mb, blocks).unwrap();
    until("whole batch", &[&a, &b], || {
        b.mesh.counts().interactive_frames_in == 8
    });
    let plain = a.mesh.counts().interactive_plain_bytes_out;
    // PNG bypasses compression and fills the one-MiB window before B drains.
    let mut blocked = vec![0; 2 << 20];
    blocked[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    a.mesh.send(mb, vec![(Interactive, blocked)]).unwrap();
    until("writer started", &[&a, &b], || {
        a.mesh.counts().interactive_plain_bytes_out > plain
    });
    let mixed = vec![(Interactive, vec![0; 63 << 20]), (Bulk, vec![1])];
    assert_eq!(a.mesh.send(mb, mixed).unwrap_err().word, PEER_UNREACHABLE);
    assert_eq!(b.mesh.take().len(), 8);
    assert_eq!(b.take(&a, 1)[0].1.len(), 2 << 20);
    a.mesh.send(mb, vec![(Interactive, vec![0; max])]).unwrap();
    let last = b.take(&a, 1);
    assert_eq!((last[0].0, last[0].1.len()), (ma, max));
    assert_eq!(a.mesh.counts().bulk_frames_out, 0);
}

#[test]
fn bulk_byte_pressure_is_atomic_and_revoking_an_oversized_read_frees_other_peers() {
    let (a, mut b, ma, mb) = pair(loopback());
    let mut c = Node::local();
    let (mc, _) = c.pair(&mut b);
    a.wait_connected(&b);
    c.wait_connected(&b);
    b.mesh.hold_bulk_receive(true);
    a.mesh.send(mb, vec![(Bulk, vec![0; 2 << 20])]).unwrap();
    b.held_prefix(&a);
    let mixed = vec![(Interactive, vec![1]), (Bulk, vec![0; 63 << 20])];
    assert_eq!(a.mesh.send(mb, mixed).unwrap_err().word, PEER_UNREACHABLE);
    assert_eq!(a.mesh.counts().interactive_frames_out, 0);
    b.mesh.hold_bulk_receive(false);
    assert_eq!(b.take(&a, 1)[0].1.len(), 2 << 20);

    b.mesh.hold_bulk_receive(true);
    a.mesh.send(mb, vec![(Bulk, vec![0; 65 << 20])]).unwrap();
    until("oversize prefix", &[&a, &b], || {
        b.mesh.counts().bulk_bytes_in > 2 << 20
    });
    c.mesh.send(mb, vec![(Interactive, vec![3])]).unwrap();
    until("other writer", &[&b, &c], || {
        c.mesh.counts().interactive_plain_bytes_out > 0
    });
    assert!(b.mesh.take().is_empty());
    b.revoke(ma);
    assert_eq!(b.take(&c, 1), [(mc, vec![3])]);
    assert_eq!(b.mesh.counts().bulk_frames_in, 1);
}

fn present(
    target: &PeerTicket,
    binding: Option<(iroh::SecretKey, EndpointBinding)>,
) -> iroh::endpoint::ConnectionError {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let builder = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .clear_ip_transports()
            .bind_addr((Ipv4Addr::LOCALHOST, 0))
            .unwrap();
        let (client, protocol, body) = match binding {
            None => (builder, alpn::REPLICA, None),
            Some((key, proof)) => (builder.secret_key(key), alpn::BIND, Some(proof)),
        };
        let client = client.bind().await.unwrap();
        let addr = iroh::EndpointAddr::from_parts(
            target.binding.check().unwrap(),
            target.direct.iter().copied().map(iroh::TransportAddr::Ip),
        );
        let conn = client.connect(addr, protocol).await.unwrap();
        if let Some(proof) = body {
            let mut send = conn.open_uni().await.unwrap();
            send.write_all(&postcard::to_allocvec(&proof).unwrap())
                .await
                .unwrap();
            let _ = send.finish();
        }
        let reason = conn.closed().await;
        client.close().await;
        reason
    })
}

fn rotation(
    signer: &PurposeSigner,
    id: &TransportIdentity,
    seed: u8,
) -> (iroh::SecretKey, EndpointBinding) {
    let machine = id.machine();
    let secret = iroh::SecretKey::from_bytes(&[seed; 32]);
    assert_ne!(secret.public(), id.endpoint_id());
    let endpoint = *secret.public().as_bytes();
    let proof = EndpointBinding {
        machine,
        endpoint,
        key: signer.public(),
        signature: signer.sign(&transport_binding_message(machine, &endpoint)),
    };
    (secret, proof)
}

#[test]
fn a_revoked_machine_cannot_bypass_revocation_by_presenting_a_fresh_endpoint_binding() {
    let signer = signer();
    let id = TransportIdentity::of_machine(&signer).unwrap();
    let mut peer = Node::start(&id, loopback(), true);
    let mut owner = Node::local();
    let (machine, _) = peer.pair(&mut owner);
    peer.batch(&owner, vec![b"before".to_vec()]);
    owner.revoke(machine);
    let closed = present(&owner.mesh.ticket(), Some(rotation(&signer, &id, 99)));
    assert!(
        format!("{closed:?}").contains(words::MACHINE_REVOKED),
        "{closed:?}"
    );
    assert_eq!(
        owner.mesh.receipts()[0].outcome,
        Refused(words::MACHINE_REVOKED.into())
    );
}

#[test]
fn endpoint_rotation_while_admitted_cannot_bypass_revocation_and_ma2() {
    let revoked = words::MACHINE_REVOKED;
    let signer = signer();
    let id = TransportIdentity::of_machine(&signer).unwrap();
    let mut peer = Node::start(&id, loopback(), true);
    let mut owner = Node::local();
    let ticket = owner.mesh.ticket();
    let (local, machine) = owner.pair(&mut peer);
    owner.batch(&peer, vec![b"initial".to_vec()]);
    let before = owner.mesh.counts().interactive_frames_in;
    peer.send(&owner, &[(Interactive, b"unread-before-rotation".to_vec())]);
    until("unread frame", &[&owner, &peer], || {
        owner.mesh.counts().interactive_frames_in > before
    });
    assert!(owner.mesh.is_connected(machine));
    assert!(!owner.mesh.awaits_judgement());
    for (seed, awaiting_review) in [(71, true), (73, false)] {
        let before = owner.mesh.receipts_seq();
        let (secret, binding) = rotation(&signer, &id, seed);
        let endpoint = secret.public().fmt_short().to_string();
        let closed = thread::scope(|scope| {
            let request = scope.spawn(|| present(&ticket, Some((secret, binding))));
            if awaiting_review {
                wait("rotated binding waiting", 20, || {
                    owner.mesh.awaits_judgement()
                });
                assert!(owner.mesh.is_connected(machine));
                owner.admits.remove(&machine);
                let lost = owner.mesh.follow(&mut |id, _| {
                    if id == machine {
                        Judgement::Refused(revoked.into())
                    } else {
                        replica_only()
                    }
                });
                assert_eq!(lost, [machine]);
                assert!(!owner.mesh.is_connected(machine));
                assert!(
                    owner
                        .mesh
                        .receipts()
                        .iter()
                        .any(|r| r.machine == Some(machine) && r.outcome == Closed(revoked.into()))
                );
            }
            request.join().unwrap()
        });
        assert!(
            matches!(closed, iroh::endpoint::ConnectionError::Reset)
                || format!("{closed:?}").contains(revoked),
            "{closed:?}"
        );
        assert!(!owner.mesh.awaits_judgement());
        wait("rotated endpoint refused", 5, || {
            owner.mesh.receipts_seq() > before
                && owner.mesh.receipts().iter().any(|r| {
                    r.seq > before
                        && r.machine == Some(machine)
                        && r.endpoint == endpoint
                        && r.protocol == "oneiron/bind/1"
                        && r.outcome == Refused(revoked.into())
                })
        });
        if awaiting_review {
            until("peer sees revoked", &[&peer], || {
                !peer.mesh.is_connected(local)
                    && peer
                        .mesh
                        .receipts()
                        .iter()
                        .any(|r| r.outcome == Closed(revoked.into()))
            });
            assert!(owner.mesh.take().is_empty());
        }
    }
    assert!(owner.mesh.follow(&mut |_, _| replica_only()).is_empty());
    let refused = owner
        .mesh
        .send(machine, vec![(Interactive, b"after-revocation".to_vec())])
        .unwrap_err();
    assert!(refused.why.contains(revoked), "{refused:?}");
}

/// A relay server of this test on loopback, with a self-signed certificate handed to the meshes as their private
/// relay's root: no public relay is reached.
struct LocalRelay {
    url: String,
    root: Vec<u8>,
    _server: iroh_relay::server::Server,
    _runtime: tokio::runtime::Runtime,
}

fn local_relay() -> LocalRelay {
    use iroh_relay::server::{CertConfig, RelayConfig, Server, ServerConfig, TlsConfig};
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let cert =
        rcgen::generate_simple_self_signed(vec!["localhost".to_string(), "127.0.0.1".to_string()])
            .expect("a certificate");
    let key = rustls::pki_types::PrivateKeyDer::from(rustls::pki_types::PrivatePkcs8KeyDer::from(
        cert.signing_key.serialize_der(),
    ));
    let certs = vec![cert.cert.der().clone()];
    let server_config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("ring's protocol versions")
    .with_no_client_auth()
    .with_single_cert(certs.clone(), key)
    .expect("the certificate and its key");
    let server = runtime.block_on(async {
        let mut relay = RelayConfig::new((Ipv4Addr::LOCALHOST, 0));
        relay.tls = Some(TlsConfig::new(
            (Ipv4Addr::LOCALHOST, 0),
            CertConfig::Manual { server_config },
        ));
        relay.access = Arc::new(iroh_relay::server::AllowAll);
        let mut config = ServerConfig::default();
        config.relay = Some(relay);
        Server::spawn(config).await.expect("the relay starts")
    });
    let url = format!("https://{}", server.https_addr().unwrap());
    LocalRelay {
        url,
        root: certs[0].to_vec(),
        _server: server,
        _runtime: runtime,
    }
}

#[test]
fn join_completes_three_step_exchange_with_matching_binding_without_installing_a_link() {
    let (wake, pending) = std::sync::mpsc::channel();
    let listener = Listener::new(Arc::new(move || wake.send(()).unwrap()));
    let config = loopback();
    let mesh =
        Mesh::start_with_join(&identity(), config.clone(), true, Some(listener.clone())).unwrap();
    let mut client = Client::connect(&mesh.ticket(), &config, true).unwrap();
    let binding = client.binding().unwrap();
    let server = thread::spawn(move || {
        let wait = || pending.recv_timeout(Duration::from_secs(10)).unwrap();
        for (step, body, reply) in [
            (Step::Hello, "", "hello"),
            (Step::Prove, "proof", "admitted"),
            (Step::Confirm, "", "confirmed"),
        ] {
            wait();
            let req = listener.take().expect("wake after join request");
            assert_eq!(req.step, step);
            assert_eq!(req.binding, binding);
            assert_eq!(req.body, body.as_bytes());
            assert!(!req.abandoned());
            req.answer(true, reply.as_bytes().to_vec());
        }
        wait(); // The final wake announces the receipt.
    });
    assert_eq!(client.exchange(&[], false).unwrap(), b"hello");
    assert_eq!(client.exchange(b"proof", false).unwrap(), b"admitted");
    assert_eq!(client.exchange(&[], true).unwrap(), b"confirmed");
    drop(client);
    server.join().unwrap();
    assert!(mesh.receipts().iter().any(
        |r| r.protocol == "oneiron/join/1" && r.outcome == Closed("path.join_answered".into())
    ));
    assert_eq!(mesh.counts().connections, 0);
}

#[test]
fn relay_policy_requires_explicit_private_origins_or_a_development_build() {
    let mut config = MeshConfig {
        relay: RelayChoice::PublicForDevelopment,
        ..loopback()
    };
    for debug in [false, true] {
        for enabled in [false, true] {
            let result = config.check_for_build(debug, enabled);
            assert_eq!(result.is_ok(), debug || enabled);
            if let Err(why) = result {
                assert!(why.contains("development"));
            }
        }
    }
    let dev = cfg!(debug_assertions)
        || std::env::var_os(PUBLIC_RELAYS_FOR_DEVELOPMENT_VAR).is_some_and(|v| v == "1");
    assert_eq!(config.check().is_ok(), dev);
    if !dev {
        assert!(config.check().unwrap_err().contains("development"));
    }
    let check = |origins: Vec<String>| {
        MeshConfig {
            relay: RelayChoice::Private(origins),
            ..loopback()
        }
        .check()
    };
    assert!(check(vec![]).is_err());
    assert!(check(vec!["https://relay.example.org".into()]).is_ok());
    for bad in [
        "http://r.invalid",
        "https://owner@r.invalid",
        "https://r.invalid/path",
        "https://r.invalid/path/..",
        "https:///r.invalid",
        "https://r.invalid/?token=x",
        "https://r.invalid/#frag",
        "https://r.invalid:0",
    ] {
        assert!(check(vec![bad.into()]).is_err(), "{bad}");
    }
    for alias in ["https://r.invalid:443/", "https://R.invalid."] {
        assert!(check(vec!["https://r.invalid".into(), alias.into()]).is_err());
    }
    for n in [4, 5] {
        let origins = (1..=n).map(|i| format!("https://r{i}.invalid")).collect();
        assert_eq!(check(origins).is_ok(), n == 4);
    }
    config.relay = RelayChoice::Disabled;
    config.relay_roots = vec![vec![0x30]];
    assert!(config.check().is_err());
    assert!(Mesh::start(&identity(), loopback(), false).is_err());

    let a = Node::local();
    let mut ticket = Node::local().mesh.ticket();
    ticket.relays = vec!["https://not-configured.invalid".into(); MAX_RELAYS + 1];
    assert!(a.mesh.add_peer(ticket.clone()).is_err());
    ticket.relays.truncate(1);
    a.mesh.add_peer(ticket.clone()).unwrap();
    assert!(a.mesh.peer_tickets()[0].relays.is_empty());

    // Join does not inherit relay permission from a ticket or a development mesh.
    ticket.direct.clear();
    config.relay_roots.clear();
    for direct in [false, true] {
        assert_eq!(
            Client::connect(&ticket, &config, direct).err().as_deref(),
            Some("no join route")
        );
    }
    config.relay = RelayChoice::PublicForDevelopment;
    assert!(Client::connect(&ticket, &config, false).is_err());
}

#[test]
fn a_relay_only_machine_uses_its_private_home_for_both_directions() {
    let relay = local_relay();
    let config = MeshConfig {
        relay: RelayChoice::Private(vec![relay.url.clone()]),
        relay_roots: vec![relay.root.clone()],
        ..loopback()
    };
    let mut a = Node::start(&identity(), config.clone(), false);
    let mut b = Node::start(&identity(), config, true);
    a.pair(&mut b);
    assert!(a.mesh.ticket().direct.is_empty());
    assert_eq!(a.mesh.ticket().relays, [relay.url.clone()]);
    a.batch(&b, vec![b"through the relay".to_vec()]);
    assert_path(&a, &b, Relayed);
    b.batch(&a, vec![b"back".to_vec()]);
}

#[test]
fn both_relay_only_endpoints_recover_after_the_inviter_loses_its_home() {
    let (r1, r2) = (local_relay(), local_relay());
    let urls = vec![r1.url.clone(), r2.url.clone()];
    let config = MeshConfig {
        relay: RelayChoice::Private(urls.clone()),
        relay_roots: vec![r1.root.clone(), r2.root.clone()],
        ..loopback()
    };
    let mut a = Node::start(&identity(), config.clone(), false);
    let mut b = Node::start(&identity(), config, false);
    let (ma, mb) = (a.mesh.machine(), b.mesh.machine());
    let mut ticket = b.mesh.ticket();
    assert_eq!(ticket.relays, urls);
    ticket.relays[1] = "https://untrusted.invalid".into();
    a.mesh.add_peer(ticket).unwrap();
    assert_eq!(a.mesh.peer_tickets()[0].relays, urls);
    a.admits.insert(mb);
    b.admits.insert(ma);
    a.batch(&b, vec![vec![1]]);
    let home = |node: &Node| {
        node.mesh
            .relay_health()
            .into_iter()
            .find(|r| r.state == "connected")
            .and_then(|r| r.relay)
    };
    until("home observed", &[&a, &b], || home(&b).is_some());
    let lost = home(&b).unwrap();
    let (failed, _survivor) = if lost == 1 { (r1, r2) } else { (r2, r1) };
    failed._runtime.block_on(failed._server.shutdown()).unwrap();
    let end = Instant::now() + Duration::from_secs(180);
    loop {
        a.follow();
        b.follow();
        if home(&a) == Some(3 - lost) && home(&b) == Some(3 - lost) {
            let _ = a.mesh.send(mb, vec![(Interactive, vec![2])]);
            if b.mesh.take().contains(&(ma, vec![2])) {
                break;
            }
        }
        assert!(
            Instant::now() < end,
            "lost={lost}, connected=({}, {}), health={:?} / {:?}, receipts={:?} / {:?}",
            a.mesh.is_connected(mb),
            b.mesh.is_connected(ma),
            a.mesh.relay_health(),
            b.mesh.relay_health(),
            a.mesh.receipts().iter().take(6).collect::<Vec<_>>(),
            b.mesh.receipts().iter().take(6).collect::<Vec<_>>()
        );
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(a.mesh.path_to(mb), Some(Relayed));
}
