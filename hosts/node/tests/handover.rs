//! The host's single-turn contract and the snapshot carried over several serving turns.
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate::core_body::part_a::memory::PutRecordInput;
use core_gate::core_body::part_b::machine::{MachineArgs, ResidenceArgs};
use core_gate::receive::{Outgoing, Pass};
use core_gate::tick::TickBudget;
use core_gate::types::Times;
use core_machine::{MachineId, ResidenceLevel};
use core_pack_api::ActInput;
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
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: core_rows::memory::Source::UserStated,
        level: 0,
        written_from: Vec::new(),
        origin: a.now().to_le_bytes().to_vec(),
    };
    let input = ActInput {
        place: Some(place()),
        args: postcard::to_allocvec(&record).unwrap(),
        ..Default::default()
    };
    let verb = Name::new("memory.put_record");
    decode(&done(a.owner_frame(verb.clone(), input, place()), &verb).0)
}

fn time(a: &Vault) -> Times {
    Times {
        authority: Moment(a.now()),
        recording: Moment(a.now()),
    }
}

fn start(a: &mut Vault, peer: MachineId) -> Outgoing {
    let now = time(a);
    a.host().gate().outgoing(peer, now, None, None).unwrap()
}

fn part(a: &mut Vault, plan: &mut Outgoing) -> Option<Vec<Vec<u8>>> {
    let now = time(a);
    plan.next_part(a.host().gate(), now, 3)
}

#[test]
fn small_slices_give_the_whole_pass_in_order_at_the_original_commit() {
    let (mut a, _b, peer) = pair();
    write(&mut a, "before the cut");
    let now = time(&a);
    let whole = a.host().gate().units_for(peer, now);
    let mut plan = start(&mut a, peer);
    let mut got = part(&mut a, &mut plan).unwrap();
    assert!(!got.is_empty() && !plan.finished());
    write(&mut a, "after the cut");
    while !plan.finished() {
        let next = part(&mut a, &mut plan).unwrap();
        assert!(next.len() <= 3);
        got.extend(next);
    }
    assert_eq!(got, whole);
    let now = time(&a);
    let base = Some((plan.commit(), plan.wants()));
    let gate = a.host().gate();
    let changes = gate.units_since(peer, now, base);
    assert!(matches!(changes.pass, Pass::Changes { .. }));
    assert!(!changes.units.is_empty());
    let mut follow = gate.outgoing(peer, now, base, None).unwrap();
    let mut got = Vec::new();
    while !follow.finished() {
        got.extend(follow.next_part(gate, now, 2).unwrap());
    }
    assert_eq!(got, changes.units);
}

#[test]
fn after_reopen_pruning_an_unrelated_write_does_not_restart_the_cut() {
    let (mut a, _b, peer) = pair();
    a.reopen();
    let now = time(&a);
    let whole = a.host().gate().units_for(peer, now);
    let mut plan = start(&mut a, peer);
    let mut got = part(&mut a, &mut plan).unwrap();
    assert!(!got.is_empty() && !plan.finished());
    write(&mut a, "hook while serving the first pass");
    a.host().tick(TickBudget::default());
    assert!(a.host().gate().feed_pruned_through() > plan.commit());
    while !plan.finished() {
        got.extend(part(&mut a, &mut plan).expect("the original cut is still admissible"));
    }
    assert_eq!(got, whole);
}

#[test]
fn erasure_residence_change_and_removal_each_invalidate_a_cut() {
    let (mut a, _b, peer) = pair();
    let key = write(&mut a, "erased during the hand-over");
    let mut plan = start(&mut a, peer);
    assert!(!part(&mut a, &mut plan).unwrap().is_empty());
    a.erase(&key, place());
    assert!(part(&mut a, &mut plan).is_none());

    let mut plan = start(&mut a, peer);
    assert!(!part(&mut a, &mut plan).unwrap().is_empty());
    let level = ResidenceArgs {
        machine: peer,
        level: ResidenceLevel::Shallow,
    };
    owner_call(a.host(), "shallow", "machine.set_residence", &level);
    assert!(part(&mut a, &mut plan).is_none());

    let mut plan = start(&mut a, peer);
    assert!(!part(&mut a, &mut plan).unwrap().is_empty());
    owner_call(
        a.host(),
        "remove",
        "machine.remove",
        &MachineArgs { machine: peer },
    );
    assert!(part(&mut a, &mut plan).is_none());
}

#[test]
fn direct_turn_after_failed_serve_sends_a_complete_lot_then_changes_only_after_ack() {
    let (mut a, mut b, peer) = pair();
    for i in 0..32 {
        write(&mut a, &format!("full pass record {i}"));
    }
    let key = write(&mut a, "last before reopen");
    a.reopen();
    a.host().meet(peer);
    let occupied = a.machine.folder().join("not-a-socket");
    std::fs::write(&occupied, b"occupied").unwrap();
    assert!(a.host().serve_with_seats(&occupied, None).is_err());
    let budget = TickBudget::default();
    let sent = a.host().turn(budget);
    let at = a.host().gate().seq();
    let now = time(&a);
    let n = a.host().gate().units_for(peer, now).len();
    assert!(n > 128);
    assert_eq!(sent.sent[0].1.as_ref().unwrap(), &n);
    let received = b.host().turn(budget).received;
    assert_eq!(received.len(), 1);
    let report = &received[0].1;
    assert!(report.refused.is_empty());
    assert_eq!(report.taken + report.known, n);
    assert!(report.receipts.iter().any(|r| r.changed.contains(&key)));
    let next = write(&mut a, "the change");
    let delta = a.host().turn(budget);
    assert!(matches!(delta.passes.as_slice(), [(_, Pass::Changes { after, .. })] if *after == at));
    let changes = b.host().turn(budget).received;
    assert!(
        changes
            .iter()
            .flat_map(|(_, r)| &r.receipts)
            .any(|r| r.changed.contains(&next))
    );
}

#[test]
fn an_unanswered_full_pass_waits_then_retries_in_one_turn() {
    let (mut a, mut b, peer) = pair();
    a.reopen();
    a.host().meet(peer);
    let key = write(&mut a, "owed until applied");
    let budget = TickBudget::default();
    let first = a.host().turn(budget);
    let n = *first.sent[0].1.as_ref().unwrap();
    assert!(n > 0);
    // Receive without driving the loop: no applied word goes back.
    let got = b.host().receive();
    assert!(got[0].1.receipts.iter().any(|r| r.changed.contains(&key)));
    assert!(a.host().turn(budget).sent.is_empty());
    a.machine.later(60_000);
    let retry = a.host().turn(budget);
    assert_eq!(*retry.sent[0].1.as_ref().unwrap(), n);
    let received = b.host().turn(budget).received;
    assert_eq!(received[0].1.known, n);
    assert!(received[0].1.refused.is_empty());
}
