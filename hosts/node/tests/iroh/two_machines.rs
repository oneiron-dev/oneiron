//! Two machines of one vault (and a third of another vault) on the iroh path (OF-535), each with its own host, its own
//! Gate and its own iroh endpoint on loopback: no door between them, no shared memory, no tailnet, no SSH. The
//! machines are paired the real way (`Vault::pair_a_second_machine`), then each host is opened again on an
//! `IrohPath` alone, and from there only the hosts' own turns move anything: the Gate's units leave through
//! `Port::send`, cross a real QUIC connection admitted by the receiving Gate's roster, and are taken by `Port::take`.

use core_base::fingerprint::{Id, Purpose};
use core_gate::core_body::part_b::machine::MachineArgs;
use core_gate::tick::TickBudget;
use core_machine::MachineId;
use core_rows::scope::Place;
use host_node::outside::SharedPath;
use host_node::outside::iroh::{
    IrohOptions, IrohPath, Judgement, Lane, Mesh, MeshConfig, Outcome, PathKind, Side,
    TransportIdentity, alpn, words,
};
use pack_notes::forms::{CreateArgs, Created, EditArgs, Edited, Overrides};
use pack_notes::{body, declaration, verbs};
use proofs_host::{Build, Vault, owner_call};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.host.iroh"), &[b"home"]))
}

fn loopback() -> IrohOptions {
    let config = MeshConfig {
        listen: vec!["127.0.0.1:0".parse().unwrap()],
        judge_wait: Duration::from_secs(3),
        ..MeshConfig::default()
    };
    IrohOptions {
        config,
        ..IrohOptions::default()
    }
}

fn note(title: &str, text: &str) -> CreateArgs {
    CreateArgs {
        kind: "observation".into(),
        title: title.into(),
        text: text.into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Overrides::default(),
        source: core_rows::memory::Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    }
}

fn notes_vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn machine_of(vault: &mut Vault) -> MachineId {
    MachineId(vault.host().gate().machine())
}

/// Opens the vault's host again on the iroh path alone, and hands the host the path to follow the roster with.
fn on_iroh(vault: &mut Vault, path: &IrohPath) {
    let installed = path.clone();
    vault.build = vault
        .build
        .clone()
        .opening_with(move |opening| opening.path = SharedPath::new(installed.clone()));
    vault.reopen();
    vault.host().follow_roster(Box::new(path.clone()));
}

/// The Owner's machine `a` and its second machine `b` (a full copy), both on iroh; `b` holds `a`'s ticket, as a
/// joining machine holds it from its invite; `a` learns `b` from `b`'s presented binding alone.
struct Pair {
    a: Vault,
    b: Vault,
    ia: IrohPath,
    ib: IrohPath,
    ma: MachineId,
    mb: MachineId,
}

impl Pair {
    fn new() -> Pair {
        let mut a = notes_vault();
        let mut b = a.pair_a_second_machine();
        a.give_a_full_copy(&mut b);
        let (ia, ib) = (
            IrohPath::new(loopback(), None),
            IrohPath::new(loopback(), None),
        );
        on_iroh(&mut a, &ia);
        on_iroh(&mut b, &ib);
        assert!(
            ia.started() && ib.started(),
            "both meshes start at the first follow: {:?} {:?}",
            ia.fault(),
            ib.fault()
        );
        ib.add_peer(ia.ticket().expect("a's ticket"))
            .expect("b takes a's ticket");
        let (ma, mb) = (machine_of(&mut a), machine_of(&mut b));
        let mut pair = Pair {
            a,
            b,
            ia,
            ib,
            ma,
            mb,
        };
        pair.meet();
        pair
    }
    /// `b` meets `a`, the machine of its ticket (`run` meets the machines of its `--iroh-peer`s). `a`, opened again on
    /// iroh, knows `b` from nowhere: it meets `b` when `b`'s link comes up (`Host::follow_roster`).
    fn meet(&mut self) {
        let ma = self.ma;
        self.b.host().meet(ma);
    }
    /// One turn of each host, 20 ms on by the vaults' shared clock.
    fn turn(&mut self) {
        self.a.machine.later(20);
        self.a.host().turn(TickBudget::default());
        self.b.host().turn(TickBudget::default());
        std::thread::sleep(Duration::from_millis(5));
    }
    /// Whether `b`'s closed store holds `text` (the host is closed for the read and opened again on iroh).
    fn b_holds(&mut self, text: &str) -> bool {
        self.b.close();
        let held = self.b.machine.a_stored_row_holds(text.as_bytes())
            || self.b.machine.a_stored_body_holds(text.as_bytes());
        self.b.reopen();
        self.b.host().follow_roster(Box::new(self.ib.clone()));
        self.meet();
        held
    }
    /// Turns until `b` holds `text`, at most 30 seconds.
    fn until_b_holds(&mut self, stage: &str, text: &str) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            for _ in 0..15 {
                self.turn();
            }
            if self.b_holds(text) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "stage {stage}: b does not hold {text:?} within 30 s; a: {:?}; b: {:?}",
                self.ia.receipts(),
                self.ib.receipts()
            );
        }
    }
    fn write(&mut self, title: &str, text: &str) -> Id {
        let made: Created = self
            .a
            .done_by(None, verbs::CREATE, &note(title, text), home());
        made.note
    }
}

#[test]
fn two_machines_of_one_vault_carry_notes_over_iroh_alone_and_both_receipts_say_direct() {
    let mut pair = Pair::new();
    let note = pair.write("Lunch", "lunch at the harbour at noon");
    pair.until_b_holds("a note crosses", "lunch at the harbour at noon");
    let _: Edited = pair.a.done_by(
        None,
        verbs::EDIT,
        &EditArgs {
            note,
            text: "lunch at the harbour at one".into(),
        },
        home(),
    );
    pair.until_b_holds("its edit crosses", "lunch at the harbour at one");

    let (ma, mb) = (pair.ma, pair.mb);
    let dialed = pair.ib.receipts();
    assert!(
        dialed.iter().any(|r| r.side == Side::Dialed
            && r.machine == Some(ma)
            && r.outcome == Outcome::Connected(PathKind::Direct)),
        "{dialed:?}"
    );
    let accepted = pair.ia.receipts();
    assert!(
        accepted.iter().any(|r| r.side == Side::Accepted
            && r.machine == Some(mb)
            && r.outcome == Outcome::Connected(PathKind::Direct)),
        "{accepted:?}"
    );
    assert!(
        !accepted
            .iter()
            .any(|r| matches!(r.outcome, Outcome::Refused(_))),
        "nothing of a machine of the vault was refused: {accepted:?}"
    );
    let (sent, got) = (pair.ia.counts(), pair.ib.counts());
    assert!(
        sent.interactive_frames_out > 0 && got.interactive_frames_in > 0,
        "the units crossed on the interactive lane: {sent:?} {got:?}"
    );
}

#[test]
fn edits_made_while_a_machine_is_off_the_network_converge_when_it_comes_back() {
    let mut pair = Pair::new();
    let plan = pair.write("Plan", "the plan, first draft");
    pair.until_b_holds("before", "the plan, first draft");

    // `a` leaves the network: its endpoint closes; it goes on writing.
    pair.ia.set_offline(true);
    let _: Edited = pair.a.done_by(
        None,
        verbs::EDIT,
        &EditArgs {
            note: plan,
            text: "the plan, second draft, written offline".into(),
        },
        home(),
    );
    pair.write("Offline", "a note written while the machine was offline");
    for _ in 0..40 {
        pair.turn();
    }
    assert!(
        !pair.b_holds("written while the machine was offline"),
        "nothing crosses while a is off the network"
    );
    assert!(
        pair.a.host().send_to(pair.mb).is_err(),
        "a's path refuses while it is off the network"
    );

    // Back on the network, on the same addresses and with the same identity: b redials it and both converge.
    pair.ia.set_offline(false);
    pair.until_b_holds(
        "after the return",
        "a note written while the machine was offline",
    );
    pair.until_b_holds(
        "the offline edit",
        "the plan, second draft, written offline",
    );
    let connected = pair
        .ib
        .receipts()
        .iter()
        .filter(|r| r.machine == Some(pair.ma) && matches!(r.outcome, Outcome::Connected(_)))
        .count();
    assert!(
        connected >= 2,
        "b connected again after the return: {:?}",
        pair.ib.receipts()
    );
}

#[test]
fn a_machine_removed_from_the_vault_is_cut_at_once_and_its_redial_is_refused() {
    let mut pair = Pair::new();
    pair.write("Before", "written before the removal");
    pair.until_b_holds("before", "written before the removal");
    assert!(pair.ia.is_connected(pair.mb));

    owner_call(
        pair.a.host(),
        "remove b",
        "machine.remove",
        &MachineArgs { machine: pair.mb },
    );
    pair.a.host().turn(TickBudget::default());
    assert!(
        !pair.ia.is_connected(pair.mb),
        "the turn after the removal's commit cuts b"
    );
    pair.write("After", "written after the removal");
    let deadline = Instant::now() + Duration::from_secs(30);
    while !pair
        .ia
        .receipts()
        .first()
        .is_some_and(|r| r.outcome == Outcome::Refused(words::MACHINE_REVOKED.into()))
    {
        pair.turn();
        assert!(
            Instant::now() < deadline,
            "b's redial is not refused within 30 s: {:?}",
            pair.ia.receipts()
        );
    }
    let on_b = pair.ib.receipts();
    assert!(
        on_b.iter()
            .any(|r| r.outcome == Outcome::Closed(words::MACHINE_REVOKED.into())),
        "b is told it was cut: {on_b:?}"
    );
    for _ in 0..20 {
        pair.turn();
    }
    assert!(
        !pair.b_holds("written after the removal"),
        "a removed machine is handed nothing more"
    );
    assert!(pair.b_holds("written before the removal"));
}

#[test]
fn a_machine_of_another_vault_is_refused_at_the_handshake_and_is_handed_nothing() {
    let mut pair = Pair::new();
    pair.write(
        "Owner Home",
        "Owner Home: only this vault's machines read it",
    );
    pair.until_b_holds(
        "the vault's own machine",
        "Owner Home: only this vault's machines read it",
    );

    // A machine of another vault, whose own roster does not hold `a`, would never dial it: the honest path refuses
    // first. So the dialer here is a rogue one: the other machine's real transport identity (derived from its own
    // key, its binding validly signed) on a mesh whose judge admits everyone, and which holds `a`'s ticket.
    let mut other = notes_vault();
    let signer = other
        .host()
        .gate()
        .transport_binding_signer()
        .expect("the other vault's machine key");
    let rogue = Mesh::start(
        &TransportIdentity::of_machine(&signer).unwrap(),
        loopback().config,
        true,
    )
    .unwrap();
    rogue.add_peer(pair.ia.ticket().unwrap()).unwrap();
    let (mo, ma) = (machine_of(&mut other), pair.ma);
    let everyone = BTreeSet::from([alpn::REPLICA.to_vec()]);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        rogue.follow(&mut |_, _| Judgement::Admitted(everyone.clone()));
        let _ = rogue.send(
            ma,
            vec![(Lane::Interactive, b"a frame of another vault".to_vec())],
        );
        pair.turn();
        if pair
            .ia
            .receipts()
            .iter()
            .any(|r| r.machine == Some(mo) && matches!(r.outcome, Outcome::Refused(_)))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the other vault's machine is not refused within 30 s: {:?}",
            pair.ia.receipts()
        );
    }
    let refusal = pair
        .ia
        .receipts()
        .into_iter()
        .find(|r| r.machine == Some(mo))
        .unwrap();
    assert_eq!(refusal.side, Side::Accepted);
    assert_eq!(
        refusal.outcome,
        Outcome::Refused(core_machine::words::UNKNOWN_MACHINE.as_str().into()),
        "the Gate's own word for a machine not in the vault"
    );
    assert_eq!(rogue.counts().connections, 0, "it never held a connection");
    assert_eq!(
        rogue.counts().interactive_frames_in,
        0,
        "and was handed no frame"
    );
    assert!(rogue.take().is_empty());
    assert!(
        !pair
            .ia
            .receipts()
            .iter()
            .any(|r| r.machine == Some(mo) && matches!(r.outcome, Outcome::Connected(_)))
    );
    other.close();
    assert!(
        !other.machine.a_stored_row_holds(b"Owner Home"),
        "no row of the vault reached it"
    );
    assert!(!other.machine.a_stored_body_holds(b"Owner Home"));
}
