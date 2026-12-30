//! Two (and three) meshes of real iroh endpoints in one process, over loopback and through a relay server of the
//! test: the four invariants of OF-535 at the transport, each as one test. No public relay, no DNS, no discovery
//! service: every endpoint is built by `Mesh::start` itself, the production path.

use core_machine::MachineId;
use core_replica::path::{
    PURPOSE_PEER_PROOF, PURPOSE_TRANSPORT_BINDING, transport_binding_message,
};
use core_secret::Keystore;
use host_iroh_transport::{
    BindingFault, EndpointBinding, Judgement, Lane, Mesh, MeshConfig, Outcome, PathKind,
    PeerTicket, RelayChoice, Side, TransportIdentity, alpn, words,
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
    if cfg!(debug_assertions) {
        assert!(config.check().is_ok(), "a development build may use them");
    } else if std::env::var_os(host_iroh_transport::PUBLIC_RELAYS_FOR_DEVELOPMENT_VAR).is_none() {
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
    // Each mesh keeps its ticketed peers connected of itself: both dial, with no frame to send.
    turn_until("both connected", &mut [&mut a, &mut b], |n| {
        n[0].mesh.is_connected(mb) && n[1].mesh.is_connected(ma)
    });
    std::thread::sleep(Duration::from_millis(500));
    a.follow();
    b.follow();
    assert!(
        a.mesh.is_connected(mb) && b.mesh.is_connected(ma),
        "one connection stays"
    );
    let lower = ma.min(mb);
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
    // When both dials got through, the connection that stays is the one the lower machine id dialed; when one
    // machine found the other's connection live first, it never dialed and there was no duplicate at all.
    let stays = if lower == ma { &a } else { &b };
    let other = if lower == ma { mb } else { ma };
    let rows = stays.mesh.receipts();
    let duplicated = [&a, &b].iter().any(|n| {
        n.mesh.receipts().iter().any(|r| {
            matches!(
                &r.outcome,
                Outcome::Closed(w) | Outcome::Refused(w) if w == words::DUPLICATE_CONNECTION
            )
        })
    });
    let newest = rows
        .iter()
        .find(|r| r.machine == Some(other) && matches!(r.outcome, Outcome::Connected(_)))
        .unwrap();
    if duplicated {
        assert_eq!(newest.side, Side::Dialed, "{rows:?}");
    }
    send_when_connected(
        "frames still cross",
        &mut a,
        &mut b,
        mb,
        vec![(Lane::Interactive, b"one link".to_vec())],
    );
    assert_eq!(
        take_until("b takes", &mut b, &mut a, 1),
        vec![(ma, b"one link".to_vec())]
    );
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
