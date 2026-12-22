//! A hand-over to another machine goes in parts from one cut of the vault, and is owed until that machine applied it.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_b::machine::{MachineArgs, ResidenceArgs};
use core_gate::tick::TickBudget;
use core_gate::types::Times;
use core_machine::{MachineId, ResidenceLevel};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_rows::scope::{Moment, Place};
use core_rows::store::RowKey;
use proofs_host::{Vault, decode, done, owner_call};

fn pair() -> (Vault, Vault, MachineId) {
    let mut a = Vault::open(Default::default());
    let mut b = a.pair_a_second_machine();
    a.give_a_full_copy(&mut b);
    let peer = MachineId(b.host().gate().machine());
    (a, b, peer)
}

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.host.handover"), &[b"home"]))
}

fn write(a: &mut Vault, text: &str) -> RowKey {
    let record = PutRecordInput {
        kind: core_pack_api::base::register::Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: core_rows::memory::Source::UserStated,
        level: 0,
        written_from: Vec::new(),
        origin: a.now().to_le_bytes().to_vec(),
    };
    let args = postcard::to_allocvec(&record).unwrap();
    let input = ActInput {
        place: Some(place()),
        args,
        ..Default::default()
    };
    decode(&done(a.owner_frame(PUT_RECORD, input, place()), &PUT_RECORD).0)
}

/// An erase, another level of residence and the machine's removal each end a hand-over that is under way.
#[test]
fn erasure_residence_change_and_removal_each_invalidate_a_cut() {
    let (mut a, _b, peer) = pair();
    let key = write(&mut a, "erased during the hand-over");
    let changes: [&dyn Fn(&mut Vault); 3] = [
        &|a| drop(a.erase(&key, place())),
        &|a| {
            let level = ResidenceArgs {
                machine: peer,
                level: ResidenceLevel::Shallow,
            };
            owner_call(a.host(), "shallow", "machine.set_residence", &level);
        },
        &|a| {
            drop(owner_call(
                a.host(),
                "remove",
                "machine.remove",
                &MachineArgs { machine: peer },
            ))
        },
    ];
    for change in changes {
        let now = |a: &Vault| Times {
            authority: Moment(a.now()),
            recording: Moment(a.now()),
        };
        let at = now(&a);
        let mut cut = a.host().gate().outgoing(peer, at, None, None).unwrap();
        assert!(!cut.next_part(a.host().gate(), at, 3).unwrap().is_empty());
        change(&mut a);
        let at = now(&a);
        assert!(cut.next_part(a.host().gate(), at, 3).is_none());
    }
}

/// The units a machine has not said it applied are handed again after the wait, in one turn.
#[test]
fn an_unanswered_full_pass_waits_then_retries_in_one_turn() {
    let (mut a, mut b, peer) = pair();
    a.reopen();
    a.host().meet(peer);
    let key = write(&mut a, "owed until applied");
    let budget = TickBudget::default();
    let sent = *a.host().turn(budget).sent[0].1.as_ref().unwrap();
    // Received outside the loop: no word that it was applied goes back.
    let got = b.host().receive();
    assert!(
        got[0]
            .1
            .receipts
            .iter()
            .any(|receipt| receipt.changed.contains(&key))
    );
    assert!(a.host().turn(budget).sent.is_empty());
    a.machine.later(60_000);
    let again = *a.host().turn(budget).sent[0].1.as_ref().unwrap();
    let received = b.host().turn(budget).received;
    assert!(received[0].1.known >= sent && received[0].1.refused.is_empty());
    assert!(again >= sent);
}
