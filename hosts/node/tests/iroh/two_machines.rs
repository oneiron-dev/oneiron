//! Real loopback iroh endpoints with no fallback path after pairing.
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

fn on_iroh(vault: &mut Vault, path: &IrohPath) {
    let installed = path.clone();
    vault.build = vault
        .build
        .clone()
        .opening_with(move |opening| opening.path = SharedPath::new(installed.clone()));
    vault.reopen();
    vault.host().follow_roster(Box::new(path.clone()));
}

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
        let [ia, ib] = [(); 2].map(|_| IrohPath::new(loopback(), None));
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

    fn meet(&mut self) {
        let ma = self.ma;
        self.b.host().meet(ma);
    }

    fn turn(&mut self) {
        self.a.machine.later(20);
        self.a.host().turn(TickBudget::default());
        self.b.host().turn(TickBudget::default());
        std::thread::sleep(Duration::from_millis(5));
    }

    fn b_holds(&mut self, text: &str) -> bool {
        self.b.close();
        let held = self.b.machine.a_stored_row_holds(text.as_bytes());
        self.b.reopen();
        self.b.host().follow_roster(Box::new(self.ib.clone()));
        self.meet();
        held
    }

    fn until_b_holds(&mut self, text: &str) {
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
                "b does not hold {text:?} within 30 s; a: {:?}; b: {:?}",
                self.ia.receipts(),
                self.ib.receipts()
            );
        }
    }
    fn copied(&mut self, title: &str, text: &str) -> Id {
        let note = self.write(title, text);
        self.until_b_holds(text);
        note
    }

    fn edit(&mut self, note: Id, text: &str) {
        let args = EditArgs {
            note,
            text: text.into(),
        };
        let _: Edited = self.a.done_by(None, verbs::EDIT, &args, home());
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
    let note = pair.copied("Lunch", "lunch at the harbour at noon");
    let changed = "lunch at the harbour at one";
    pair.edit(note, changed);
    pair.until_b_holds(changed);

    for (path, side, peer) in [
        (&pair.ib, Side::Dialed, pair.ma),
        (&pair.ia, Side::Accepted, pair.mb),
    ] {
        let receipts = path.receipts();
        assert!(
            receipts.iter().any(|r| r.side == side
                && r.machine == Some(peer)
                && r.outcome == Outcome::Connected(PathKind::Direct)),
            "{receipts:?}"
        );
        assert!(
            !receipts
                .iter()
                .any(|r| matches!(r.outcome, Outcome::Refused(_))),
            "{receipts:?}"
        );
    }
    let (sent, got) = (pair.ia.counts(), pair.ib.counts());
    assert!(
        sent.interactive_frames_out > 0 && got.interactive_frames_in > 0,
        "the units crossed on the interactive lane: {sent:?} {got:?}"
    );
}

#[test]
fn edits_made_while_a_machine_is_off_the_network_converge_when_it_comes_back() {
    let mut pair = Pair::new();
    let plan = pair.copied("Plan", "the plan, first draft");
    pair.ia.set_offline(true);
    let changed = "the plan, second draft, written offline";
    let new = "a note written while the machine was offline";
    pair.edit(plan, changed);
    pair.write("Offline", new);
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

    pair.ia.set_offline(false);
    pair.until_b_holds(new);
    pair.until_b_holds(changed);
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
    pair.copied("Before", "written before the removal");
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
    pair.copied(
        "Owner Home",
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
}
