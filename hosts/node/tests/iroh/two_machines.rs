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
use pack_notes::forms::{CreateArgs, Created, EditArgs, Edited};
use pack_notes::{body, declaration, verbs};
use proofs_host::{
    Build, Vault, owner_call,
    program::{note, read, wait_within},
};
use std::collections::BTreeSet;
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(30);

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
        b.host().meet(ma);
        Pair {
            a,
            b,
            ia,
            ib,
            ma,
            mb,
        }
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
        self.b.host().meet(self.ma);
        held
    }

    fn until_b_holds(&mut self, text: &str) {
        wait_within(WAIT, text, || {
            for _ in 0..15 {
                self.turn();
            }
            self.b_holds(text).then_some(())
        });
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
        let _: Edited = self.a.owner(verbs::EDIT, &args, home());
    }

    fn write(&mut self, title: &str, text: &str) -> Id {
        let args: CreateArgs = read(&note("observation", title, text, &[]));
        let made: Created = self.a.owner(verbs::CREATE, &args, home());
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

    pair.ia.set_offline(true);
    let changed = "lunch moved to two while offline";
    let new = "a note written while the machine was offline";
    pair.edit(note, changed);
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
    wait_within(WAIT, "revoked machine's redial refused", || {
        pair.turn();
        pair.ia
            .receipts()
            .first()
            .filter(|r| r.outcome == Outcome::Refused(words::MACHINE_REVOKED.into()))
            .map(|_| ())
    });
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

    // An honest dialer checks its own roster first. Admit every dial here to exercise the receiver's check.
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
    let refusal = wait_within(WAIT, "another vault's machine refused", || {
        rogue.follow(&mut |_, _| Judgement::Admitted(everyone.clone()));
        let _ = rogue.send(
            ma,
            vec![(Lane::Interactive, b"a frame of another vault".to_vec())],
        );
        pair.turn();
        pair.ia
            .receipts()
            .into_iter()
            .find(|r| r.machine == Some(mo) && matches!(r.outcome, Outcome::Refused(_)))
    });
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
