//! Two (and three) meshes of real iroh endpoints in one process, over loopback and through a relay server of the
//! test: the four invariants of OF-535 at the transport, each as one test. No public relay, no DNS, no discovery
//! service: every endpoint is built by `Mesh::start` itself, the production path.

use core_machine::MachineId;
use core_replica::path::{
    PURPOSE_PEER_PROOF, PURPOSE_TRANSPORT_BINDING, transport_binding_message,
};
use core_secret::Keystore;
use host_iroh_transport::{
    BindingFault, BulkOutboundRoom, BulkSendOutcome, EndpointBinding, Judgement, Lane, Mesh,
    MeshConfig, Outcome, PathKind, PeerTicket, RelayChoice, Side, TransportIdentity, alpn, words,
};
use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn identity_in(keystore: &mut Keystore) -> TransportIdentity {
    let handle = keystore.generate();
    let signer = keystore
        .signer_for(&handle, PURPOSE_TRANSPORT_BINDING)
        .expect("the key is kept");
    TransportIdentity::of_machine(&signer).expect("a transport signer binds")
}

fn identity() -> TransportIdentity {
    identity_in(&mut Keystore::in_memory())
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

/// A mesh with the roster the test keeps for it: the machines it admits; any other machine is refused with the
/// word a Gate gives a machine that is not in the vault.
struct Node {
    mesh: Mesh,
    admits: BTreeSet<MachineId>,
}

impl Node {
    fn start(config: MeshConfig, direct: bool) -> Node {
        Node {
            mesh: Mesh::start(&identity(), config, direct).expect("the mesh starts"),
            admits: BTreeSet::new(),
        }
    }
    fn follow(&mut self) -> Vec<MachineId> {
        let admits = self.admits.clone();
        self.mesh.follow(&mut |machine, _key| {
            if admits.contains(&machine) {
                replica_only()
            } else {
                Judgement::Refused("machine.unknown_machine".into())
            }
        })
    }
}

/// Turns both nodes (judging what waits) until `done`, at most 20 seconds: a bounded wait with a stage name, never
/// a bare sleep that a slow machine outruns.
fn turn_until(
    stage: &str,
    nodes: &mut [&mut Node],
    mut done: impl FnMut(&mut [&mut Node]) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        for node in nodes.iter_mut() {
            node.follow();
        }
        if done(nodes) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "stage {stage}: not reached within 20 s"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A holds B's ticket (A dials); B learns A from the binding A presents, as a machine that was dialed does.
fn pair(a: &mut Node, b: &mut Node) -> (MachineId, MachineId) {
    let (ma, mb) = (a.mesh.machine(), b.mesh.machine());
    a.mesh
        .add_peer(b.mesh.ticket())
        .expect("B's ticket is taken");
    a.admits.insert(mb);
    b.admits.insert(ma);
    (ma, mb)
}

/// Sends until the mesh takes the frames (the first sends start the dial and are refused, nothing sent).
fn send_when_connected(
    stage: &str,
    from: &mut Node,
    other: &mut Node,
    to: MachineId,
    frames: Vec<(Lane, Vec<u8>)>,
) {
    turn_until(stage, &mut [from, other], |nodes| {
        nodes[0].mesh.send(to, frames.clone()).is_ok()
    });
}

fn take_until(
    stage: &str,
    at: &mut Node,
    other: &mut Node,
    count: usize,
) -> Vec<(MachineId, Vec<u8>)> {
    let mut got = Vec::new();
    turn_until(stage, &mut [at, other], |nodes| {
        got.extend(nodes[0].mesh.take());
        got.len() >= count
    });
    got
}

#[test]
fn a_transport_identity_is_derived_from_the_machine_key_alone_and_binds_only_its_own_endpoint() {
    let mut keystore = Keystore::in_memory();
    let handle = keystore.generate();
    let signer = keystore
        .signer_for(&handle, PURPOSE_TRANSPORT_BINDING)
        .unwrap();
    let once = TransportIdentity::of_machine(&signer).unwrap();
    let again = TransportIdentity::of_machine(
        &keystore
            .signer_for(&handle, PURPOSE_TRANSPORT_BINDING)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        once.endpoint_id(),
        again.endpoint_id(),
        "the same install has the same endpoint on every open"
    );
    assert_eq!(once.machine(), MachineId::of_key(&signer.public()));
    assert_ne!(
        once.endpoint_id(),
        identity().endpoint_id(),
        "another install has another endpoint"
    );
    assert_ne!(
        once.endpoint_id().as_bytes(),
        signer.public().as_bytes(),
        "the transport key is not the machine key"
    );

    let peer_proof = keystore.signer_for(&handle, PURPOSE_PEER_PROOF).unwrap();
    assert_eq!(
        TransportIdentity::of_machine(&peer_proof).unwrap_err(),
        BindingFault::WrongPurpose
    );

    let mut forged: EndpointBinding = once.binding().clone();
    forged.endpoint = *identity().endpoint_id().as_bytes();
    assert_eq!(
        forged.check().unwrap_err(),
        BindingFault::NotSigned,
        "a binding names the endpoint it was signed for alone"
    );
    let mut stolen = once.binding().clone();
    stolen.machine = identity().machine();
    assert_eq!(
        stolen.check().unwrap_err(),
        BindingFault::NotSigned,
        "a binding names the machine of its key alone"
    );
}

#[test]
fn a_ticket_reads_back_and_a_forged_or_cut_one_is_refused() {
    let node = Node::start(loopback(), true);
    let ticket = node.mesh.ticket();
    assert!(
        ticket.direct.iter().any(|a| a.ip().is_loopback()),
        "a loopback mesh is reached on loopback: {:?}",
        ticket.direct
    );
    assert!(
        ticket.relays.is_empty(),
        "no relay is named when none is configured"
    );
    let text = ticket.to_text();
    assert_eq!(PeerTicket::from_text(&text).unwrap(), ticket);
    assert!(PeerTicket::from_text(&text[..text.len() - 4]).is_err());
    let mut forged = ticket.clone();
    forged.binding.endpoint = *identity().endpoint_id().as_bytes();
    assert!(PeerTicket::from_text(&forged.to_text()).is_err());
}

#[test]
fn a_mixed_ticket_installs_only_the_dialable_loopback_route() {
    let mut a = Node::start(loopback(), true);
    let mut b = Node::start(loopback(), true);
    let (ma, mb) = (a.mesh.machine(), b.mesh.machine());
    let mut ticket = b.mesh.ticket();
    let local = ticket
        .direct
        .iter()
        .copied()
        .find(|addr| addr.ip().is_loopback())
        .expect("loopback listener");
    ticket.direct = vec![
        "169.254.1.2:4242".parse().unwrap(),
        "224.0.0.1:4242".parse().unwrap(),
        local,
        "[fe80::1]:4242".parse().unwrap(),
        "[::ffff:255.255.255.255]:4242".parse().unwrap(),
        local,
    ];
    a.mesh.add_peer(ticket).unwrap();
    assert_eq!(a.mesh.direct_route_count(mb), 1);
    assert_eq!(a.mesh.peer_tickets()[0].direct, [local]);
    a.admits.insert(mb);
    b.admits.insert(ma);
    turn_until("mixed ticket", &mut [&mut a, &mut b], |nodes| {
        nodes[0].mesh.path_to(mb) == Some(PathKind::Direct) && nodes[1].mesh.is_connected(ma)
    });
}

#[test]
fn discovery_is_the_roster_alone_and_nothing_is_dialed_outside_it() {
    let mut a = Node::start(loopback(), true);
    assert_eq!(
        a.mesh.address_lookups(),
        1,
        "one address lookup: the roster's, no DNS, no pkarr"
    );
    let stranger = identity().machine();
    let refused = a
        .mesh
        .send(stranger, vec![(Lane::Interactive, b"x".to_vec())])
        .unwrap_err();
    assert_eq!(refused.word, core_replica::words::PEER_UNREACHABLE);
    a.follow();
    assert_eq!(a.mesh.counts().connections, 0);
    assert!(!a.mesh.has_route(stranger));

    // A machine whose ticket is known but whom the roster does not hold is never dialed.
    let mut b = Node::start(loopback(), true);
    a.mesh.add_peer(b.mesh.ticket()).unwrap();
    a.follow();
    for _ in 0..3 {
        assert!(
            a.mesh
                .send(b.mesh.machine(), vec![(Lane::Interactive, b"x".to_vec())])
                .is_err()
        );
        a.follow();
        b.follow();
    }
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        b.mesh.counts().connections + b.mesh.counts().accepts_refused,
        0,
        "B saw no attempt at all"
    );
    let newest = &a.mesh.receipts()[0];
    assert_eq!(
        newest.outcome,
        Outcome::Refused("machine.unknown_machine".into())
    );
    assert!(
        newest.repeats >= 3,
        "a refusal repeated is one receipt that counts: {newest:?}"
    );
}

#[test]
fn two_machines_of_one_roster_carry_frames_direct_in_order_and_both_keep_a_direct_receipt() {
    let (mut a, mut b) = (Node::start(loopback(), true), Node::start(loopback(), true));
    let (ma, mb) = pair(&mut a, &mut b);
    let frames: Vec<(Lane, Vec<u8>)> = (0..5u8)
        .map(|i| (Lane::Interactive, vec![i; 3]))
        .chain([(Lane::Interactive, vec![9; 3])])
        .collect();
    send_when_connected("a dials b", &mut a, &mut b, mb, frames.clone());
    let got = take_until("b takes", &mut b, &mut a, frames.len());
    assert_eq!(
        got,
        frames
            .iter()
            .map(|(_, f)| (ma, f.clone()))
            .collect::<Vec<_>>(),
        "every frame, in order, from A"
    );
    assert_eq!(a.mesh.path_to(mb), Some(PathKind::Direct));
    let on_a = a.mesh.receipts();
    assert!(
        on_a.iter().any(|r| r.side == Side::Dialed
            && r.machine == Some(mb)
            && r.outcome == Outcome::Connected(PathKind::Direct)),
        "{on_a:?}"
    );
    let on_b = b.mesh.receipts();
    assert!(
        on_b.iter().any(|r| r.side == Side::Accepted
            && r.machine == Some(ma)
            && r.outcome == Outcome::Connected(PathKind::Direct)),
        "{on_b:?}"
    );

    // The connection carries B's frames back to A as well: one connection between two machines.
    send_when_connected(
        "b answers on the same connection",
        &mut b,
        &mut a,
        ma,
        vec![(Lane::Interactive, b"back".to_vec())],
    );
    assert_eq!(
        take_until("a takes", &mut a, &mut b, 1),
        vec![(mb, b"back".to_vec())]
    );
    assert_eq!(a.mesh.counts().connections, 1);
    assert_eq!(b.mesh.counts().connections, 1);
}

#[test]
fn a_known_transport_identity_alone_never_opens_a_stream() {
    // Each attempt is fresh: a machine B never judged (awaiting), one B refuses, one granted another protocol only,
    // and an endpoint no machine bound that dials the replica protocol without presenting anything.
    for (case, judge) in [
        (
            "refused",
            Some(Judgement::Refused("machine.not_standing".into())),
        ),
        (
            "granted another protocol",
            Some(Judgement::Admitted(BTreeSet::from([
                b"oneiron/other/1".to_vec()
            ]))),
        ),
        ("never judged", None),
    ] {
        let mut a = Node::start(loopback(), true);
        let b = Mesh::start(
            &identity(),
            MeshConfig {
                judge_wait: Duration::from_millis(400),
                ..loopback()
            },
            true,
        )
        .unwrap();
        let mb = b.machine();
        a.mesh.add_peer(b.ticket()).unwrap();
        b.add_peer(a.mesh.ticket()).unwrap();
        a.admits.insert(mb);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            a.follow();
            if let Some(judgement) = &judge {
                b.follow(&mut |_, _| judgement.clone());
            }
            let _ = a
                .mesh
                .send(mb, vec![(Lane::Interactive, b"secret".to_vec())]);
            if b.receipts()
                .iter()
                .any(|r| matches!(r.outcome, Outcome::Refused(_)))
                && a.mesh
                    .receipts()
                    .iter()
                    .any(|r| matches!(r.outcome, Outcome::Refused(_)))
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case}: no refusal within 20 s"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let word = match case {
            "refused" => "machine.not_standing",
            "granted another protocol" => words::PROTOCOL_NOT_GRANTED,
            _ => words::AWAITING_JUDGEMENT,
        };
        let refusal = b
            .receipts()
            .into_iter()
            .find(|r| matches!(r.outcome, Outcome::Refused(_)))
            .unwrap();
        assert_eq!(
            refusal.outcome,
            Outcome::Refused(word.into()),
            "case {case}"
        );
        assert_eq!(refusal.side, Side::Accepted);
        assert_eq!(
            refusal.machine,
            Some(a.mesh.machine()),
            "case {case}: the refused machine is named, being bound"
        );
        assert!(
            b.take().is_empty(),
            "case {case}: no byte of A was handed on"
        );
        assert_eq!(
            b.counts().connections,
            0,
            "case {case}: no connection was admitted"
        );
        assert_eq!(
            b.counts().interactive_frames_in,
            0,
            "case {case}: no stream was read"
        );
        assert!(!a.mesh.is_connected(mb));
    }

    // An endpoint bound to no machine, dialing the replica protocol with no binding: refused in on_accepting, and
    // the receipt names no machine (none is made up for it).
    let b = Mesh::start(&identity(), loopback(), true).unwrap();
    let ticket = b.ticket();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let closed = runtime.block_on(async {
        let stranger = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .clear_ip_transports()
            .bind_addr((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .bind()
            .await
            .unwrap();
        let addr = iroh::EndpointAddr::from_parts(
            ticket.binding.check().unwrap(),
            ticket.direct.iter().copied().map(iroh::TransportAddr::Ip),
        );
        let conn = stranger
            .connect(addr, alpn::REPLICA)
            .await
            .expect("the handshake itself completes");
        let reason = conn.closed().await;
        stranger.close().await;
        reason
    });
    assert!(
        format!("{closed:?}").contains(words::ENDPOINT_UNKNOWN),
        "the stranger is told why: {closed:?}"
    );
    let refusal = &b.receipts()[0];
    assert_eq!(
        refusal.outcome,
        Outcome::Refused(words::ENDPOINT_UNKNOWN.into())
    );
    assert_eq!(refusal.machine, None);
    assert!(b.take().is_empty());
}

#[test]
fn interactive_frames_pass_a_held_bulk_frame_on_the_same_connection_and_the_bulk_frame_arrives_whole()
 {
    let (mut a, mut b) = (Node::start(loopback(), true), Node::start(loopback(), true));
    let (ma, mb) = pair(&mut a, &mut b);
    send_when_connected(
        "connect",
        &mut a,
        &mut b,
        mb,
        vec![(Lane::Interactive, b"hello".to_vec())],
    );
    assert_eq!(take_until("hello", &mut b, &mut a, 1).len(), 1);

    // 4 MiB of a repeated binary pattern, four times the stream's window: the sender cannot finish while B holds.
    let artifact: Vec<u8> = (0..(4u32 << 20))
        .map(|i| (i.wrapping_mul(2654435761) >> 24) as u8)
        .collect();
    b.mesh.hold_bulk_receive(true);
    a.mesh
        .send(mb, vec![(Lane::Bulk, artifact.clone())])
        .unwrap();
    turn_until(
        "a prefix of the bulk frame arrived",
        &mut [&mut a, &mut b],
        |n| n[1].mesh.counts().bulk_bytes_in > 0,
    );
    let held_at = b.mesh.counts().bulk_bytes_in;
    assert!(held_at < artifact.len() as u64);

    // Room and note frames under load: B takes them while the bulk frame is still held, on the same connection.
    let room = b"room.posted: lunch at noon?".repeat(20);
    let note = b"note.edited: the plan, version 7".repeat(20);
    a.mesh
        .send(
            mb,
            vec![
                (Lane::Interactive, room.clone()),
                (Lane::Interactive, note.clone()),
            ],
        )
        .unwrap();
    let got = take_until("interactive under a held bulk frame", &mut b, &mut a, 2);
    assert_eq!(got, vec![(ma, room), (ma, note)]);
    let counts = b.mesh.counts();
    assert_eq!(counts.bulk_frames_in, 0, "the bulk frame is still held");
    assert!(counts.bulk_bytes_in < artifact.len() as u64);
    assert_eq!(
        a.mesh.counts().connections,
        1,
        "both lanes ran on one connection"
    );
    let sent = a.mesh.counts();
    assert!(
        sent.interactive_stored_bytes_out < sent.interactive_plain_bytes_out,
        "the interactive lane is compressed: {sent:?}"
    );

    b.mesh.hold_bulk_receive(false);
    let got = take_until("the bulk frame after release", &mut b, &mut a, 1);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, ma);
    assert!(got[0].1 == artifact, "the artifact arrived byte for byte");
}

#[test]
fn send_bulk_keyed_deduplicates_while_in_flight_and_releases_after_completion() {
    let (mut a, mut b) = (Node::start(loopback(), true), Node::start(loopback(), true));
    let (ma, mb) = pair(&mut a, &mut b);
    turn_until("connected", &mut [&mut a, &mut b], |n| {
        n[0].mesh.is_connected(mb)
    });

    let key = [1; 32];
    let piece = vec![1; 2 << 20];
    b.mesh.hold_bulk_receive(true);
    assert_eq!(
        a.mesh.send_bulk_keyed(mb, key, piece.clone()),
        Ok(BulkSendOutcome::Sent)
    );
    turn_until("held bulk prefix", &mut [&mut a, &mut b], |n| {
        n[1].mesh.counts().bulk_bytes_in > 0
    });
    assert!(a.mesh.is_bulk_in_flight(mb, key));
    let room = a.mesh.bulk_outbound_room(mb);
    assert_eq!(
        a.mesh.send_bulk_keyed(mb, key, vec![9]),
        Ok(BulkSendOutcome::AlreadyInFlight)
    );
    assert_eq!(a.mesh.bulk_outbound_room(mb), room);
    assert_eq!(a.mesh.counts().bulk_frames_out, 0);
    assert_eq!(
        a.mesh.send_bulk_keyed(mb, [2; 32], vec![2]),
        Ok(BulkSendOutcome::Sent)
    );

    b.mesh.hold_bulk_receive(false);
    let mut got = take_until("two distinct keys", &mut b, &mut a, 2);
    got.sort_unstable_by_key(|(_, frame)| frame.len());
    assert!(got == vec![(ma, vec![2]), (ma, piece)]);
    turn_until("writers finished", &mut [&mut a, &mut b], |n| {
        !n[0].mesh.is_bulk_in_flight(mb, key) && !n[0].mesh.is_bulk_in_flight(mb, [2; 32])
    });
    assert_eq!(a.mesh.counts().bulk_frames_out, 2);
    assert_eq!(
        a.mesh.send_bulk_keyed(mb, key, vec![3]),
        Ok(BulkSendOutcome::Sent)
    );
    assert_eq!(
        take_until("same key again", &mut b, &mut a, 1),
        vec![(ma, vec![3])]
    );
}

#[test]
fn send_bulk_keyed_refuses_unadmitted_oversized_and_releases_on_disconnect() {
    let limit = 2 << 20;
    let mut a = Node::start(
        MeshConfig {
            largest_frame: limit,
            ..loopback()
        },
        true,
    );
    let id_b = identity();
    let mut b = Node {
        mesh: Mesh::start(&id_b, loopback(), true).unwrap(),
        admits: BTreeSet::new(),
    };
    // Only B has a ticket, so A cannot redial the old address when B restarts.
    let (mb, ma) = pair(&mut b, &mut a);
    let key = [4; 32];
    let refused = b.mesh.send_bulk_keyed(ma, key, vec![1]).unwrap_err();
    assert_eq!(refused.word, core_replica::words::PEER_UNREACHABLE);
    assert_eq!(
        b.mesh.receipts()[0].outcome,
        Outcome::Refused(words::AWAITING_JUDGEMENT.into())
    );
    assert_eq!(b.mesh.bulk_outbound_room(ma), None);
    assert!(!a.mesh.awaits_judgement());
    assert_eq!(a.mesh.counts().connections, 0);

    turn_until("B dials A", &mut [&mut a, &mut b], |n| {
        n[1].mesh.is_connected(ma)
    });
    let room = a.mesh.bulk_outbound_room(mb);
    let oversized = a
        .mesh
        .send_bulk_keyed(mb, key, vec![0; limit + 1])
        .unwrap_err();
    assert_eq!(oversized.word, core_replica::words::PEER_UNREACHABLE);
    assert!(!a.mesh.is_bulk_in_flight(mb, key));
    assert_eq!(a.mesh.bulk_outbound_room(mb), room);

    b.mesh.hold_bulk_receive(true);
    assert_eq!(
        a.mesh.send_bulk_keyed(mb, key, vec![1; limit]),
        Ok(BulkSendOutcome::Sent)
    );
    turn_until("held before revocation", &mut [&mut a, &mut b], |n| {
        n[1].mesh.counts().bulk_bytes_in > 0
    });
    assert!(a.mesh.is_bulk_in_flight(mb, key));
    b.admits.remove(&ma);
    assert_eq!(b.follow(), vec![ma]);
    turn_until("A sees the cut", &mut [&mut a, &mut b], |n| {
        !n[0].mesh.is_connected(mb)
    });
    assert!(!a.mesh.is_bulk_in_flight(mb, key));
    assert_eq!(a.mesh.bulk_outbound_room(mb), None);

    b.mesh.close();
    b.mesh = Mesh::start(&id_b, loopback(), true).unwrap();
    pair(&mut b, &mut a);
    turn_until("B reconnects", &mut [&mut a, &mut b], |n| {
        n[1].mesh.is_connected(ma)
    });
    assert_eq!(a.mesh.bulk_outbound_room(mb), room);
    assert_eq!(
        a.mesh.send_bulk_keyed(mb, key, vec![2]),
        Ok(BulkSendOutcome::Sent)
    );
    assert_eq!(
        take_until("new link", &mut b, &mut a, 1),
        vec![(ma, vec![2])]
    );
}

#[test]
fn peer_bulk_bytes_in_tracks_progress_per_peer_independently() {
    let (mut a, mut b) = (Node::start(loopback(), true), Node::start(loopback(), true));
    let mut receiver = Node::start(loopback(), true);
    let (ma, to) = pair(&mut a, &mut receiver);
    let (mb, _) = pair(&mut b, &mut receiver);
    turn_until("both senders", &mut [&mut a, &mut b, &mut receiver], |n| {
        n[0].mesh.is_connected(to) && n[1].mesh.is_connected(to)
    });

    let size_a = 128 << 10;
    let size_b = 256 << 10;
    receiver.mesh.hold_bulk_receive(true);
    a.mesh
        .send(to, vec![(Lane::Bulk, vec![1; size_a])])
        .unwrap();
    turn_until("A prefix", &mut [&mut receiver, &mut a], |n| {
        n[0].mesh.peer_bulk_bytes_in(ma) > 0
    });
    let prefix = receiver.mesh.peer_bulk_bytes_in(ma);
    assert!(prefix < size_a as u64);
    assert_eq!(receiver.mesh.peer_bulk_bytes_in(mb), 0);
    b.mesh
        .send(to, vec![(Lane::Bulk, vec![2; size_b])])
        .unwrap();
    turn_until("B prefix", &mut [&mut receiver, &mut b], |n| {
        n[0].mesh.peer_bulk_bytes_in(mb) > 0
    });
    assert!(receiver.mesh.peer_bulk_bytes_in(mb) < size_b as u64);
    assert_eq!(receiver.mesh.peer_bulk_bytes_in(ma), prefix);
    assert!(receiver.mesh.take().is_empty());

    receiver.mesh.hold_bulk_receive(false);
    let got = take_until("both frames", &mut receiver, &mut a, 2);
    for (peer, size) in [(ma, size_a), (mb, size_b)] {
        assert!(
            got.iter()
                .any(|(from, frame)| *from == peer && frame.len() == size)
        );
        assert_eq!(receiver.mesh.peer_bulk_bytes_in(peer), size as u64);
    }
    assert_eq!(receiver.mesh.peer_bulk_bytes_in(identity().machine()), 0);
    assert_eq!(
        receiver.mesh.counts().bulk_bytes_in,
        (size_a + size_b) as u64
    );
}

#[test]
fn bulk_outbound_room_reflects_budget_and_wakes_on_release() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (mut a, mut b) = (Node::start(loopback(), true), Node::start(loopback(), true));
    let (mb, ma) = pair(&mut b, &mut a);
    turn_until("connected", &mut [&mut a, &mut b], |n| {
        n[1].mesh.is_connected(ma)
    });
    let full = a.mesh.bulk_outbound_room(mb).unwrap();
    assert_eq!(full.available_bytes, full.max_bytes);
    assert_eq!(full.available_frames, full.max_frames);
    let size = 2 << 20;
    b.mesh.hold_bulk_receive(true);
    a.mesh.send(mb, vec![(Lane::Bulk, vec![1; size])]).unwrap();
    turn_until("bulk writer blocked", &mut [&mut a, &mut b], |n| {
        n[1].mesh.counts().bulk_bytes_in > 0
    });
    assert_eq!(
        a.mesh.bulk_outbound_room(mb),
        Some(BulkOutboundRoom {
            available_bytes: full.max_bytes - size,
            available_frames: full.max_frames - 1,
            ..full
        })
    );

    // Re-enter the mesh from the callback: only count wakes that already see the room returned.
    let sender = Arc::new(a.mesh);
    let weak = Arc::downgrade(&sender);
    let wakes = Arc::new(AtomicUsize::new(0));
    let count = wakes.clone();
    sender.set_wake(Arc::new(move || {
        if let Some(mesh) = weak.upgrade()
            && mesh.bulk_outbound_room(mb) == Some(full)
        {
            count.fetch_add(1, Ordering::Relaxed);
        }
    }));
    b.mesh.hold_bulk_receive(false);
    turn_until("room released and sender woken", &mut [&mut b], |n| {
        wakes.load(Ordering::Relaxed) > 0 && n[0].mesh.counts().bulk_frames_in == 1
    });
    assert_eq!(sender.bulk_outbound_room(mb), Some(full));
}

#[test]
fn revocation_cuts_the_live_connection_drops_a_partial_frame_and_refuses_the_redial() {
    let (mut a, mut b) = (Node::start(loopback(), true), Node::start(loopback(), true));
    let (ma, mb) = pair(&mut a, &mut b);
    send_when_connected(
        "connect",
        &mut a,
        &mut b,
        mb,
        vec![(Lane::Interactive, b"before".to_vec())],
    );
    assert_eq!(take_until("before", &mut b, &mut a, 1).len(), 1);

    b.mesh.hold_bulk_receive(true);
    a.mesh
        .send(mb, vec![(Lane::Bulk, vec![5u8; 4 << 20])])
        .unwrap();
    turn_until("partial bulk", &mut [&mut a, &mut b], |n| {
        n[1].mesh.counts().bulk_bytes_in > 0
    });

    b.admits.remove(&ma);
    assert_eq!(b.follow(), vec![ma], "the follow that judges A out cuts it");
    assert!(!b.mesh.is_connected(ma));
    b.mesh.hold_bulk_receive(false);
    turn_until("A sees the cut", &mut [&mut a, &mut b], |n| {
        !n[0].mesh.is_connected(mb)
    });
    std::thread::sleep(Duration::from_millis(200));
    b.follow();
    assert!(
        b.mesh.take().is_empty(),
        "no part of the held frame was handed on"
    );
    assert_eq!(b.mesh.counts().bulk_frames_in, 0);
    let closed = a
        .mesh
        .receipts()
        .into_iter()
        .find(|r| matches!(r.outcome, Outcome::Closed(_)))
        .unwrap();
    assert_eq!(
        closed.outcome,
        Outcome::Closed(words::MACHINE_REVOKED.into()),
        "A is told it was revoked"
    );

    // A redials with its old view of the roster: refused by B's live judgement, newest receipt first.
    let deadline = Instant::now() + Duration::from_secs(20);
    while !b.mesh.receipts()[0].outcome.word().eq("refused") {
        let _ = a
            .mesh
            .send(mb, vec![(Lane::Interactive, b"after".to_vec())]);
        a.follow();
        b.follow();
        assert!(Instant::now() < deadline, "no refused redial within 20 s");
        std::thread::sleep(Duration::from_millis(20));
    }
    let on_b = b.mesh.receipts();
    assert_eq!(
        on_b[0].outcome,
        Outcome::Refused(words::MACHINE_REVOKED.into())
    );
    let connected = on_b
        .iter()
        .position(|r| r.outcome == Outcome::Connected(PathKind::Direct))
        .unwrap();
    assert!(
        connected > 0,
        "the refusal reads before the earlier connection: {on_b:?}"
    );
    assert!(
        on_b.windows(2).all(|w| w[0].seq > w[1].seq),
        "newest first, by a growing order key"
    );
    assert!(b.mesh.take().is_empty());
    assert!(!a.mesh.is_connected(mb));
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
fn a_machine_without_direct_paths_reaches_its_peer_relayed_through_a_private_relay() {
    let relay = local_relay();
    let config = || MeshConfig {
        relay: RelayChoice::Private(vec![relay.url.clone()]),
        relay_roots: vec![relay.root.clone()],
        ..loopback()
    };
    // A has no IP path at all: everything it sends goes through the relay, which forwards what it cannot read.
    let (mut a, mut b) = (Node::start(config(), false), Node::start(config(), true));
    let (ma, mb) = pair(&mut a, &mut b);
    assert!(a.mesh.ticket().direct.is_empty());
    assert_eq!(
        a.mesh.ticket().relays.len(),
        1,
        "the relay-only machine is reached at its home relay"
    );
    send_when_connected(
        "a dials b through the relay",
        &mut a,
        &mut b,
        mb,
        vec![(Lane::Interactive, b"through the relay".to_vec())],
    );
    assert_eq!(
        take_until("b takes", &mut b, &mut a, 1),
        vec![(ma, b"through the relay".to_vec())]
    );
    assert_eq!(a.mesh.path_to(mb), Some(PathKind::Relayed));
    assert!(
        a.mesh
            .receipts()
            .iter()
            .any(|r| r.side == Side::Dialed && r.outcome == Outcome::Connected(PathKind::Relayed))
    );
    assert!(b.mesh.receipts().iter().any(|r| r.side == Side::Accepted
        && r.machine == Some(ma)
        && r.outcome == Outcome::Connected(PathKind::Relayed)));
}

#[test]
fn n0s_public_relays_are_refused_without_the_development_switch_in_a_release_build() {
    let config = MeshConfig {
        relay: RelayChoice::PublicForDevelopment,
        ..MeshConfig::default()
    };
    let refused = config.check_for_build(false, false).expect_err(
        "a release build must refuse n0's public relays without the development switch",
    );
    assert!(refused.contains("development"), "{refused}");
    assert!(
        config.check_for_build(false, true).is_ok(),
        "a release build allows n0's public relays when the development switch is set"
    );
    assert!(
        config.check_for_build(true, false).is_ok(),
        "a debug build allows n0's public relays without the development switch"
    );
    if cfg!(debug_assertions) {
        assert!(config.check().is_ok(), "a development build may use them");
    } else if std::env::var_os(host_iroh_transport::PUBLIC_RELAYS_FOR_DEVELOPMENT_VAR)
        .is_none_or(|v| v != "1")
    {
        assert!(config.check().unwrap_err().contains("development"));
    }
    assert!(
        MeshConfig {
            relay: RelayChoice::Private(Vec::new()),
            ..MeshConfig::default()
        }
        .check()
        .is_err()
    );
    assert!(
        MeshConfig {
            relay: RelayChoice::Private(vec!["https://relay.example.org".into()]),
            ..MeshConfig::default()
        }
        .check()
        .is_ok()
    );
}

#[test]
fn two_machines_that_dial_each_other_at_once_keep_one_connection_and_say_which_they_closed() {
    let (mut a, mut b) = (Node::start(loopback(), true), Node::start(loopback(), true));
    let (ma, mb) = pair(&mut a, &mut b);
    b.mesh.add_peer(a.mesh.ticket()).unwrap();
    // Admit and dial concurrently from both sides at a barrier so both dials race together.
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let barrier = &barrier;
        let a_node = &mut a;
        let b_node = &mut b;
        scope.spawn(move || {
            barrier.wait();
            a_node.follow();
            a_node.mesh.dial(mb);
        });
        scope.spawn(move || {
            barrier.wait();
            b_node.follow();
            b_node.mesh.dial(ma);
        });
    });
    let lower = ma.min(mb);
    let mut last_seq = None;
    let mut quiet_since = Instant::now();
    turn_until(
        "one surviving connection settled",
        &mut [&mut a, &mut b],
        |n| {
            let seq = (n[0].mesh.receipts_seq(), n[1].mesh.receipts_seq());
            if last_seq != Some(seq) {
                last_seq = Some(seq);
                quiet_since = Instant::now();
            }
            if !n[0].mesh.is_connected(mb) || !n[1].mesh.is_connected(ma) {
                quiet_since = Instant::now();
                return false;
            }
            let (stays, stays_peer, higher, higher_peer) = if lower == ma {
                (&*n[0], mb, &*n[1], ma)
            } else {
                (&*n[1], ma, &*n[0], mb)
            };
            let stays_rows = stays.mesh.receipts();
            let higher_rows = higher.mesh.receipts();
            let stays_side = stays_rows
                .iter()
                .find(|r| {
                    r.machine == Some(stays_peer) && matches!(r.outcome, Outcome::Connected(_))
                })
                .map(|r| r.side);
            let higher_side = higher_rows
                .iter()
                .find(|r| {
                    r.machine == Some(higher_peer) && matches!(r.outcome, Outcome::Connected(_))
                })
                .map(|r| r.side);
            let duplicated = [&stays_rows, &higher_rows].iter().any(|rows| {
                rows.iter().any(|r| {
                    matches!(
                        &r.outcome,
                        Outcome::Closed(w) | Outcome::Refused(w) if w == words::DUPLICATE_CONNECTION
                    )
                })
            });
            let consistent = match (stays_side, higher_side) {
                (Some(s), Some(h)) if s != h => {
                    !duplicated || (s == Side::Dialed && h == Side::Accepted)
                }
                _ => false,
            };
            if !consistent {
                quiet_since = Instant::now();
                return false;
            }
            quiet_since.elapsed() >= Duration::from_millis(300)
        },
    );
    assert!(
        a.mesh.is_connected(mb) && b.mesh.is_connected(ma),
        "one connection stays"
    );
    for node in [&a, &b] {
        let rows = node.mesh.receipts();
        let connected = rows
            .iter()
            .filter(|r| matches!(r.outcome, Outcome::Connected(_)))
            .count();
        let duplicate = rows
            .iter()
            .filter(|r| matches!(&r.outcome, Outcome::Closed(w) | Outcome::Refused(w) if w == words::DUPLICATE_CONNECTION))
            .count();
        assert!(
            connected >= 1 && connected <= 1 + duplicate,
            "every connection but the one that stays is said closed: {rows:?}"
        );
    }
    let (stays, stays_peer, higher, higher_peer) = if lower == ma {
        (&a, mb, &b, ma)
    } else {
        (&b, ma, &a, mb)
    };
    let stays_rows = stays.mesh.receipts();
    let higher_rows = higher.mesh.receipts();
    let stays_newest = stays_rows
        .iter()
        .find(|r| r.machine == Some(stays_peer) && matches!(r.outcome, Outcome::Connected(_)))
        .unwrap();
    let higher_newest = higher_rows
        .iter()
        .find(|r| r.machine == Some(higher_peer) && matches!(r.outcome, Outcome::Connected(_)))
        .unwrap();
    assert_ne!(
        stays_newest.side, higher_newest.side,
        "one surviving connection must have opposite sides on its two peers"
    );
    let duplicated = [&stays_rows, &higher_rows].iter().any(|rows| {
        rows.iter().any(|r| {
            matches!(
                &r.outcome,
                Outcome::Closed(w) | Outcome::Refused(w) if w == words::DUPLICATE_CONNECTION
            )
        })
    });
    if duplicated {
        assert_eq!(stays_newest.side, Side::Dialed, "{stays_rows:?}");
        assert_eq!(higher_newest.side, Side::Accepted, "{higher_rows:?}");
    }
    send_when_connected(
        "a sends on surviving link",
        &mut a,
        &mut b,
        mb,
        vec![(Lane::Interactive, b"one link a->b".to_vec())],
    );
    assert_eq!(
        take_until("b takes from a", &mut b, &mut a, 1),
        vec![(ma, b"one link a->b".to_vec())]
    );
    send_when_connected(
        "b sends on surviving link",
        &mut b,
        &mut a,
        ma,
        vec![(Lane::Interactive, b"one link b->a".to_vec())],
    );
    assert_eq!(
        take_until("a takes from b", &mut a, &mut b, 1),
        vec![(mb, b"one link b->a".to_vec())]
    );
}

#[test]
fn stalled_interactive_writes_refuse_a_mixed_send_then_accept_a_maximum_frame() {
    let max = 65 << 20;
    let config = MeshConfig {
        largest_frame: max,
        largest_batch: max,
        ..loopback()
    };
    let (mut a, mut b) = (Node::start(config.clone(), true), Node::start(config, true));
    let (ma, mb) = pair(&mut a, &mut b);
    turn_until("connected", &mut [&mut a, &mut b], |n| {
        n[0].mesh.is_connected(mb)
    });

    // One compressed multi-block send crosses the watermark. Leave it unread at B.
    let blocks = (0..8)
        .map(|_| (Lane::Interactive, vec![0; 8 << 20]))
        .collect();
    a.mesh.send(mb, blocks).unwrap();
    turn_until("whole batch", &mut [&mut a, &mut b], |n| {
        n[1].mesh.counts().interactive_frames_in == 8
    });
    let plain = a.mesh.counts().interactive_plain_bytes_out;
    // A PNG signature skips compression. The writer cannot fit this in B's one-MiB window.
    let mut blocked = vec![0; 2 << 20];
    blocked[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    a.mesh.send(mb, vec![(Lane::Interactive, blocked)]).unwrap();
    turn_until("writer took the batch", &mut [&mut a, &mut b], |n| {
        n[0].mesh.counts().interactive_plain_bytes_out > plain
    });
    let refused = a
        .mesh
        .send(
            mb,
            vec![
                (Lane::Interactive, vec![0; 63 << 20]),
                (Lane::Bulk, vec![1]),
            ],
        )
        .unwrap_err();
    assert_eq!(refused.word, core_replica::words::PEER_UNREACHABLE);
    assert_eq!(b.mesh.take().len(), 8);
    let next = take_until("stalled batch", &mut b, &mut a, 1);
    assert_eq!(next[0].1.len(), 2 << 20);
    a.mesh
        .send(mb, vec![(Lane::Interactive, vec![0; max])])
        .unwrap();
    let last = take_until("full-size frame", &mut b, &mut a, 1);
    assert_eq!(last[0].0, ma);
    assert_eq!(last[0].1.len(), max);
    assert_eq!(a.mesh.counts().bulk_frames_out, 0);
}

#[test]
fn bulk_byte_pressure_is_atomic_and_revoking_an_oversized_read_frees_other_peers() {
    let (mut a, mut b) = (Node::start(loopback(), true), Node::start(loopback(), true));
    let mut c = Node::start(loopback(), true);
    let (ma, mb) = pair(&mut a, &mut b);
    let (mc, _) = pair(&mut c, &mut b);
    turn_until("both links", &mut [&mut a, &mut b, &mut c], |n| {
        n[0].mesh.is_connected(mb) && n[2].mesh.is_connected(mb)
    });
    b.mesh.hold_bulk_receive(true);
    a.mesh
        .send(mb, vec![(Lane::Bulk, vec![0; 2 << 20])])
        .unwrap();
    turn_until("bulk prefix", &mut [&mut a, &mut b], |n| {
        n[1].mesh.counts().bulk_bytes_in > 0
    });
    let refused = a
        .mesh
        .send(
            mb,
            vec![
                (Lane::Interactive, vec![1]),
                (Lane::Bulk, vec![0; 63 << 20]),
            ],
        )
        .unwrap_err();
    assert_eq!(refused.word, core_replica::words::PEER_UNREACHABLE);
    assert_eq!(a.mesh.counts().interactive_frames_out, 0);
    b.mesh.hold_bulk_receive(false);
    let first = take_until("bulk drained", &mut b, &mut a, 1);
    assert_eq!(first[0].1.len(), 2 << 20);

    b.mesh.hold_bulk_receive(true);
    a.mesh
        .send(mb, vec![(Lane::Bulk, vec![0; 65 << 20])])
        .unwrap();
    turn_until("oversize bulk prefix", &mut [&mut a, &mut b], |n| {
        n[1].mesh.counts().bulk_bytes_in > 2 << 20
    });
    c.mesh.send(mb, vec![(Lane::Interactive, vec![3])]).unwrap();
    turn_until("other writer", &mut [&mut b, &mut c], |n| {
        n[1].mesh.counts().interactive_plain_bytes_out > 0
    });
    assert!(b.mesh.take().is_empty());
    b.admits.remove(&ma);
    assert_eq!(b.follow(), vec![ma]);
    assert_eq!(
        take_until("other peer after revocation", &mut b, &mut c, 1),
        vec![(mc, vec![3])]
    );
    assert_eq!(b.mesh.counts().bulk_frames_in, 1);
}

#[test]
fn a_send_larger_than_a_block_arrives_whole_as_one_batch() {
    let (mut a, mut b) = (Node::start(loopback(), true), Node::start(loopback(), true));
    let (ma, mb) = pair(&mut a, &mut b);
    // 12 frames of 1 MiB: two blocks of the 8 MiB budget; the receiver hands all twelve on at once.
    let frames: Vec<(Lane, Vec<u8>)> = (0..12u8)
        .map(|i| (Lane::Interactive, vec![i; 1 << 20]))
        .collect();
    send_when_connected("a large send", &mut a, &mut b, mb, frames.clone());
    let deadline = Instant::now() + Duration::from_secs(20);
    let got = loop {
        a.follow();
        b.follow();
        let got = b.mesh.take();
        if !got.is_empty() {
            break got;
        }
        assert!(Instant::now() < deadline, "the batch did not arrive");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(got.len(), 12, "the whole batch in one take, never a prefix");
    assert!(
        got.iter()
            .zip(&frames)
            .all(|((from, f), (_, sent))| *from == ma && f == sent)
    );
}

#[test]
fn a_revoked_machine_cannot_bypass_revocation_by_presenting_a_fresh_endpoint_binding() {
    let mut keystore = Keystore::in_memory();
    let handle = keystore.generate();
    let signer = keystore
        .signer_for(&handle, PURPOSE_TRANSPORT_BINDING)
        .unwrap();
    let id_a = TransportIdentity::of_machine(&signer).unwrap();
    let mut a = Node {
        mesh: Mesh::start(&id_a, loopback(), true).unwrap(),
        admits: BTreeSet::new(),
    };
    let mut b = Node::start(loopback(), true);
    let (ma, mb) = pair(&mut a, &mut b);

    send_when_connected(
        "initial connect",
        &mut a,
        &mut b,
        mb,
        vec![(Lane::Interactive, b"before".to_vec())],
    );
    assert_eq!(take_until("before", &mut b, &mut a, 1).len(), 1);

    // Revoke A on B.
    b.admits.remove(&ma);
    assert_eq!(b.follow(), vec![ma]);
    assert!(!b.mesh.is_connected(ma));

    // A signs a brand-new random iroh endpoint id with its machine key and presents it on alpn::BIND.
    let alt_secret = iroh::SecretKey::from_bytes(&[99u8; 32]);
    let alt_endpoint = *alt_secret.public().as_bytes();
    let alt_sig = signer.sign(&transport_binding_message(ma, &alt_endpoint));
    let alt_binding = EndpointBinding {
        machine: ma,
        key: signer.public(),
        endpoint: alt_endpoint,
        signature: alt_sig,
    };
    let b_ticket = b.mesh.ticket();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let closed = runtime.block_on(async {
        let rogue = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .secret_key(alt_secret)
            .clear_ip_transports()
            .bind_addr((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .bind()
            .await
            .unwrap();
        let addr = iroh::EndpointAddr::from_parts(
            b_ticket.binding.check().unwrap(),
            b_ticket.direct.iter().copied().map(iroh::TransportAddr::Ip),
        );
        let conn = rogue
            .connect(addr, alpn::BIND)
            .await
            .expect("bind handshake completes");
        let mut send = conn.open_uni().await.unwrap();
        let bytes = postcard::to_allocvec(&alt_binding).unwrap();
        send.write_all(&bytes).await.unwrap();
        let _ = send.finish();
        let reason = conn.closed().await;
        rogue.close().await;
        reason
    });
    assert!(
        format!("{closed:?}").contains(words::MACHINE_REVOKED),
        "rotated endpoint must still be refused as revoked: {closed:?}"
    );
    assert_eq!(
        b.mesh.receipts()[0].outcome,
        Outcome::Refused(words::MACHINE_REVOKED.into())
    );
}

fn present_binding_over_bind(
    target: &PeerTicket,
    secret: iroh::SecretKey,
    binding: &EndpointBinding,
) -> iroh::endpoint::ConnectionError {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let client = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .secret_key(secret)
            .clear_ip_transports()
            .bind_addr((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .bind()
            .await
            .unwrap();
        let addr = iroh::EndpointAddr::from_parts(
            target.binding.check().unwrap(),
            target.direct.iter().copied().map(iroh::TransportAddr::Ip),
        );
        let conn = client
            .connect(addr, alpn::BIND)
            .await
            .expect("bind handshake completes");
        let mut send = conn.open_uni().await.unwrap();
        let bytes = postcard::to_allocvec(binding).unwrap();
        send.write_all(&bytes).await.unwrap();
        let _ = send.finish();
        let reason = conn.closed().await;
        client.close().await;
        reason
    })
}

#[test]
fn endpoint_rotation_while_admitted_cannot_bypass_revocation_and_ma2() {
    let mut keystore = Keystore::in_memory();
    let handle = keystore.generate();
    let signer_b = keystore
        .signer_for(&handle, PURPOSE_TRANSPORT_BINDING)
        .unwrap();
    let id_b = TransportIdentity::of_machine(&signer_b).unwrap();
    let mut a = Node::start(loopback(), true);
    let mut b = Node {
        mesh: Mesh::start(&id_b, loopback(), true).unwrap(),
        admits: BTreeSet::new(),
    };
    let (ma, mb) = pair(&mut a, &mut b);

    // 1. Admit B and establish a live QUIC connection.
    send_when_connected(
        "connect a and b",
        &mut a,
        &mut b,
        mb,
        vec![(Lane::Interactive, b"initial".to_vec())],
    );
    assert_eq!(
        take_until("b takes initial", &mut b, &mut a, 1),
        vec![(ma, b"initial".to_vec())]
    );

    // 2. Send a frame from B to A without A calling take() yet so it sits unread in A's inbound queue.
    let before_in = a.mesh.counts().interactive_frames_in;
    send_when_connected(
        "b sends unread frame to a",
        &mut b,
        &mut a,
        ma,
        vec![(Lane::Interactive, b"unread-before-rotation".to_vec())],
    );
    turn_until("a queues unread frame from b", &mut [&mut a, &mut b], |n| {
        n[0].mesh.counts().interactive_frames_in > before_in
    });
    assert!(a.mesh.is_connected(mb));
    assert!(!a.mesh.awaits_judgement());

    // 3. While admitted, B presents a freshly signed binding for endpoint2 != endpoint1 on alpn::BIND,
    // moving B's standing on A from Admitted to Waiting before removal.
    let alt_secret2 = iroh::SecretKey::from_bytes(&[71u8; 32]);
    let alt_secret2_id = alt_secret2.public();
    assert_ne!(alt_secret2_id, id_b.endpoint_id());
    let alt_endpoint2 = *alt_secret2.public().as_bytes();
    let binding2 = EndpointBinding {
        machine: mb,
        key: signer_b.public(),
        endpoint: alt_endpoint2,
        signature: signer_b.sign(&transport_binding_message(mb, &alt_endpoint2)),
    };
    let a_ticket = a.mesh.ticket();
    let a_ticket_for_bind2 = a_ticket.clone();
    let bind2_thread = std::thread::spawn(move || {
        present_binding_over_bind(&a_ticket_for_bind2, alt_secret2, &binding2)
    });

    let deadline = Instant::now() + Duration::from_secs(20);
    while !a.mesh.awaits_judgement() {
        assert!(
            Instant::now() < deadline,
            "endpoint2 BIND presentation did not move B to Standing::Waiting"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        a.mesh.is_connected(mb),
        "live connection stays open while rotated endpoint waits for judgement"
    );

    // 4. Remove B from A's vault judgement and follow().
    a.admits.remove(&mb);
    let lost = a.mesh.follow(&mut |machine, _| {
        if machine == mb {
            Judgement::Refused(words::MACHINE_REVOKED.into())
        } else {
            replica_only()
        }
    });
    assert_eq!(
        lost,
        vec![mb],
        "endpoint rotation while admitted must not prevent B from being returned in lost"
    );
    assert!(
        !a.mesh.is_connected(mb),
        "A must close B's live QUIC connection on revocation"
    );
    assert!(
        a.mesh.receipts().iter().any(|r| r.machine == Some(mb)
            && r.outcome == Outcome::Closed(words::MACHINE_REVOKED.into())),
        "A must record a MACHINE_REVOKED close receipt: {:?}",
        a.mesh.receipts()
    );
    let bind2_closed = bind2_thread.join().unwrap();
    assert!(
        matches!(bind2_closed, iroh::endpoint::ConnectionError::Reset)
            || format!("{bind2_closed:?}").contains(words::MACHINE_REVOKED),
        "endpoint2 BIND must be refused with MACHINE_REVOKED: {bind2_closed:?}"
    );
    let bind2_short = alt_secret2_id.fmt_short().to_string();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !a.mesh.receipts().iter().any(|r| {
        r.machine == Some(mb)
            && r.endpoint == bind2_short
            && r.protocol == "oneiron/bind/1"
            && r.outcome == Outcome::Refused(words::MACHINE_REVOKED.into())
    }) {
        assert!(
            Instant::now() < deadline,
            "missing MACHINE_REVOKED refusal receipt for endpoint2: {:?}",
            a.mesh.receipts()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    turn_until("b observes revoked close", &mut [&mut b], |n| {
        !n[0].mesh.is_connected(ma)
            && n[0]
                .mesh
                .receipts()
                .iter()
                .any(|r| r.outcome == Outcome::Closed(words::MACHINE_REVOKED.into()))
    });
    assert!(
        a.mesh.take().is_empty(),
        "B's unread inbound frame must be purged on revocation"
    );

    // 5. A third rotated endpoint from B must be immediately refused as Revoked without re-entering Waiting (MA-2).
    let alt_secret3 = iroh::SecretKey::from_bytes(&[73u8; 32]);
    let alt_secret3_id = alt_secret3.public();
    assert_ne!(alt_secret3_id, id_b.endpoint_id());
    let alt_endpoint3 = *alt_secret3_id.as_bytes();
    let binding3 = EndpointBinding {
        machine: mb,
        key: signer_b.public(),
        endpoint: alt_endpoint3,
        signature: signer_b.sign(&transport_binding_message(mb, &alt_endpoint3)),
    };
    let seq_before_bind3 = a.mesh.receipts_seq();
    let bind3_closed = present_binding_over_bind(&a_ticket, alt_secret3, &binding3);
    assert!(
        matches!(bind3_closed, iroh::endpoint::ConnectionError::Reset)
            || format!("{bind3_closed:?}").contains(words::MACHINE_REVOKED),
        "third rotated endpoint must stay permanently revoked: {bind3_closed:?}"
    );
    assert!(
        !a.mesh.awaits_judgement(),
        "a revoked machine's rotated endpoint must not move standing back to Waiting"
    );
    let bind3_short = alt_secret3_id.fmt_short().to_string();
    let deadline = Instant::now() + Duration::from_secs(5);
    while a.mesh.receipts_seq() <= seq_before_bind3
        || !a.mesh.receipts().iter().any(|r| {
            r.seq > seq_before_bind3
                && r.machine == Some(mb)
                && r.endpoint == bind3_short
                && r.protocol == "oneiron/bind/1"
                && r.outcome == Outcome::Refused(words::MACHINE_REVOKED.into())
        })
    {
        assert!(
            Instant::now() < deadline,
            "missing MACHINE_REVOKED refusal receipt for endpoint3: {:?}",
            a.mesh.receipts()
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // Even if the host judge later returns Admitted for B, MA-2 keeps B permanently revoked.
    assert!(a.mesh.follow(&mut |_, _| replica_only()).is_empty());
    let refused = a
        .mesh
        .send(mb, vec![(Lane::Interactive, b"after-revocation".to_vec())])
        .unwrap_err();
    assert!(
        refused.why.contains(words::MACHINE_REVOKED),
        "MA-2 must refuse re-admission after revocation: {refused:?}"
    );
}

#[test]
fn a_frame_at_largest_frame_and_multi_block_split_under_small_limit_cross_cleanly() {
    let small_limit = || MeshConfig {
        largest_frame: 64 << 10,
        largest_batch: 512 << 10,
        ..loopback()
    };
    let (mut a, mut b) = (
        Node::start(small_limit(), true),
        Node::start(small_limit(), true),
    );
    let (ma, mb) = pair(&mut a, &mut b);

    // A single interactive frame of exact `largest_frame` bytes (plain = largest_frame + 4).
    let exact_max = vec![0x5Au8; 64 << 10];
    send_when_connected(
        "exact largest_frame",
        &mut a,
        &mut b,
        mb,
        vec![(Lane::Interactive, exact_max.clone())],
    );
    assert_eq!(
        take_until("takes exact largest_frame", &mut b, &mut a, 1),
        vec![(ma, exact_max)]
    );

    // Four 32 KiB frames (128 KiB total > largest_frame = 64 KiB, <= largest_batch = 512 KiB):
    // must split at `largest_frame` rather than 8 MiB BLOCK_BUDGET, and still arrive whole as one batch.
    let frames: Vec<(Lane, Vec<u8>)> = (0..4u8)
        .map(|i| (Lane::Interactive, vec![i.wrapping_add(1); 32 << 10]))
        .collect();
    send_when_connected(
        "multi-block under small largest_frame",
        &mut a,
        &mut b,
        mb,
        frames.clone(),
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    let got = loop {
        a.follow();
        b.follow();
        let got = b.mesh.take();
        if !got.is_empty() {
            break got;
        }
        assert!(Instant::now() < deadline, "the split batch did not arrive");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(got.len(), 4, "all four frames arrive whole as one batch");
    assert!(
        got.iter()
            .zip(&frames)
            .all(|((from, f), (_, sent))| *from == ma && f == sent)
    );
}

#[test]
fn outbound_direct_dial_fails_closed_for_refused_and_revoked_machines() {
    // 1. A refused machine whose ticket is known is never dialed, even via direct Mesh::dial.
    let mut a = Node::start(loopback(), true);
    let mut b = Node::start(loopback(), true);
    let mb = b.mesh.machine();
    a.mesh.add_peer(b.mesh.ticket()).unwrap();
    a.follow();
    a.mesh.dial(mb);
    std::thread::sleep(Duration::from_millis(200));
    b.follow();
    assert_eq!(
        b.mesh.counts().connections + b.mesh.counts().accepts_refused,
        0,
        "refused peer must see zero inbound dial attempts"
    );
    assert_eq!(
        a.mesh.receipts()[0].outcome,
        Outcome::Refused("machine.unknown_machine".into())
    );

    // 2. A revoked machine is never dialed again even after add_peer + direct Mesh::dial.
    let mut c = Node::start(loopback(), true);
    let (ma, mc) = pair(&mut a, &mut c);
    send_when_connected(
        "connect a to c",
        &mut a,
        &mut c,
        mc,
        vec![(Lane::Interactive, b"hi".to_vec())],
    );
    assert_eq!(
        take_until("c takes hi", &mut c, &mut a, 1),
        vec![(ma, b"hi".to_vec())]
    );
    let before_conns = c.mesh.counts().connections;
    let before_refused = c.mesh.counts().accepts_refused;

    a.admits.remove(&mc);
    assert_eq!(a.follow(), vec![mc]);
    assert!(!a.mesh.is_connected(mc));

    a.mesh.add_peer(c.mesh.ticket()).unwrap();
    a.mesh.dial(mc);
    std::thread::sleep(Duration::from_millis(200));
    a.follow();
    c.follow();
    assert!(!a.mesh.is_connected(mc));
    assert_eq!(c.mesh.counts().connections, before_conns);
    assert_eq!(
        c.mesh.counts().accepts_refused,
        before_refused,
        "revoked peer must not be redialed after add_peer + dial"
    );
    assert_eq!(
        a.mesh.receipts()[0].outcome,
        Outcome::Refused(words::MACHINE_REVOKED.into())
    );
}

#[test]
fn private_origins_are_distinct_and_not_controlled_by_tickets() {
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
        assert!(
            MeshConfig {
                relay: RelayChoice::Private(vec![bad.into()]),
                ..loopback()
            }
            .check()
            .is_err()
        );
    }
    for alias in ["https://r.invalid:443/", "https://R.invalid."] {
        assert!(
            MeshConfig {
                relay: RelayChoice::Private(vec!["https://r.invalid".into(), alias.into()]),
                ..loopback()
            }
            .check()
            .is_err()
        );
    }
    assert!(
        MeshConfig {
            relay: RelayChoice::Private((1..=5).map(|i| format!("https://r{i}.invalid")).collect()),
            ..loopback()
        }
        .check()
        .is_err(),
        "private relay map accepts at most 4 origins"
    );
    assert!(
        MeshConfig {
            relay: RelayChoice::Disabled,
            relay_roots: vec![vec![0x30]],
            ..loopback()
        }
        .check()
        .is_err(),
        "extra relay roots require a private relay map"
    );
    assert!(
        Mesh::start(&identity(), loopback(), false).is_err(),
        "relay-only requires at least one relay"
    );
    let a = Node::start(loopback(), true);
    let b = Node::start(loopback(), true);
    let mut ticket = b.mesh.ticket();
    ticket.relays =
        vec!["https://not-configured.invalid".into(); host_iroh_transport::MAX_RELAYS + 1];
    assert!(a.mesh.add_peer(ticket.clone()).is_err());
    ticket.relays.truncate(1);
    a.mesh.add_peer(ticket).unwrap();
    assert!(a.mesh.peer_tickets()[0].relays.is_empty());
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
    let (mut a, mut b) = (
        Node::start(config.clone(), false),
        Node::start(config, false),
    );
    let (ma, mb) = (a.mesh.machine(), b.mesh.machine());
    let mut old = b.mesh.ticket();
    assert_eq!(old.relays, urls);
    old.relays.truncate(1);
    old.relays.push("https://untrusted.invalid".into());
    a.mesh.add_peer(old).unwrap();
    assert_eq!(a.mesh.peer_tickets()[0].relays, urls);
    a.admits.insert(mb);
    b.admits.insert(ma);
    send_when_connected(
        "before outage",
        &mut a,
        &mut b,
        mb,
        vec![(Lane::Interactive, vec![1])],
    );
    assert_eq!(take_until("before", &mut b, &mut a, 1), vec![(ma, vec![1])]);
    let home = |node: &Node| {
        node.mesh
            .relay_health()
            .into_iter()
            .find(|row| row.state == "connected")
            .and_then(|row| row.relay)
    };
    turn_until("home observed", &mut [&mut a, &mut b], |n| {
        home(n[1]).is_some()
    });
    let lost = home(&b).unwrap();
    let (failed, _survivor) = if lost == 1 { (r1, r2) } else { (r2, r1) };
    failed._runtime.block_on(failed._server.shutdown()).unwrap();
    let end = Instant::now() + Duration::from_secs(180);
    loop {
        a.follow();
        b.follow();
        if home(&a) == Some(3 - lost) && home(&b) == Some(3 - lost) {
            let _ = a.mesh.send(mb, vec![(Lane::Interactive, vec![2])]);
            if b.mesh.take().contains(&(ma, vec![2])) {
                break;
            }
        }
        assert!(
            Instant::now() < end,
            "no delivery through surviving relay; lost={lost}, connected=({}, {}), health={:?} / {:?}, receipts={:?} / {:?}",
            a.mesh.is_connected(mb),
            b.mesh.is_connected(ma),
            a.mesh.relay_health(),
            b.mesh.relay_health(),
            a.mesh.receipts().iter().take(6).collect::<Vec<_>>(),
            b.mesh.receipts().iter().take(6).collect::<Vec<_>>(),
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(a.mesh.path_to(mb), Some(PathKind::Relayed));
}
