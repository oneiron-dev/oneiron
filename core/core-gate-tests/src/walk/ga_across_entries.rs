//! GA-1 to GA-10 of step 3, part 1.17 (the life of one act), each as one test across the Gate's
//! entries where one entry alone cannot show it. The second actor is machine B, paired on A, whose
//! writes ask (item 6); a send leaves through the walk's `walksend` pack and a counting port.

use super::bench::*;
use super::item_04_machines::{Joiner, joining, pair_on_owners_yes};
use super::item_05_memory::{put, record};
use super::test_pack::{self, SEND, SENDER, Wire};
use crate::effect::{LookUp, SendOutcome};
use crate::open::Start;
use crate::tick::TickBudget;
use crate::types::ReceiptEnd;
use crate::{CallAnswer, Gate};
use core_grant::fold::{Give, TakeBack};
use core_decls::grant::Holder;
use core_grant::{GrantKind, Reach};
use core_machine::MachineId;
use core_base::register::Name;
use core_rows::store::{RowKey, View};
use std::collections::BTreeSet;
use std::sync::Arc;

fn give(m: MachineId, powers: &[Name]) -> Give {
    Give {
        holder: Holder::machine(m.0),
        role: None,
        powers: powers.iter().cloned().collect(),
        reach: Reach::At(home()),
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    }
}

/// B's write of a tool's output (a machine writes as Memory's outside writer).
fn b_writes(a: &mut Gate, b: &Gate, j: &Joiner, name: &str, origin: &str, t: crate::Times) -> CallAnswer {
    let mut r = record("from the machine", origin);
    r.source = core_rows::memory::Source::ToolOutput;
    call_signed(a, &b.keystore, &j.key, name, "memory.put_record", &r, home(), t)
}

fn record_key(origin: &str) -> RowKey {
    core_rows::memory::record_key(core_memory::record_id(&core_memory::shapes::KIND_RECORD, origin.as_bytes()))
}

/// A (in folder `f`) with B paired and given `powers` at the home world.
fn a_and_b(f: &Folders, powers: &[Name]) -> (Gate, Gate, Joiner, MachineId) {
    let mut a = start_a(f);
    let (b, j) = joining(at(2_900));
    let first = first_person(&a);
    let me = owner(&a);
    let m = pair_on_owners_yes(&mut a, &b, &j, first);
    done(call(&mut a, me, "give B", "grant.give", &give(m, powers), vault_place(), at(3_050)));
    (a, b, j, m)
}

fn write_powers() -> Vec<Name> {
    vec![core_decls::grant::powers::WORK, core_decls::grant::powers::READ]
}

fn applied_of(gate: &Gate, verb: &str) -> usize {
    receipts(gate).into_iter().filter(|r| r.verb.as_str() == verb && r.end == ReceiptEnd::Applied).count()
}

// ---------------------------------------------------------------------------------------------
// GA-1
// ---------------------------------------------------------------------------------------------

/// GA-1 across `open`, `call` and `tick`, and a reopen: every row in the store names, as the
/// basis of its stamp, a receipt that is in the store; the receipts hold a first commit, a held
/// act, an applied act, a refusal and a drop.
#[test]
fn ga_1_every_row_written_by_open_call_and_tick_is_stamped_with_a_receipt_of_its_own_commit() {
    let f = Folders::new();
    let me;
    {
        let (mut a, b, j, _) = a_and_b(&f, &write_powers());
        me = owner(&a);
        held(b_writes(&mut a, &b, &j, "go", "go", at(3_100)));
        held(b_writes(&mut a, &b, &j, "no", "no", at(3_110)));
        let asks = open_asks(&mut a, me, "asks", at(3_120));
        assert_eq!(asks.len(), 2);
        let go = asks.iter().find(|x| x.effect == crate::judge::effect_of(crate::CallId::of(&[b"go"]), &Name::new("memory.put_record"), &a_input("go", &a), &home())).cloned();
        let (yes, no) = match go {
            Some(g) => (g.clone(), asks.iter().find(|x| x.ask != g.ask).cloned().expect("the other")),
            None => (asks[0].clone(), asks[1].clone()),
        };
        done(answer(&mut a, me, "answer go", &yes, core_checkin::Reply::ApproveOnce, at(3_200)));
        done(answer(&mut a, me, "answer deny", &no, core_checkin::Reply::Deny, at(3_210)));
        let r = a.tick(at(3_300), TickBudget::default());
        assert!(r.refused.is_empty(), "{:?}", r.refused);
        refused(call(&mut a, me, "refused", "grant.take_back", &TakeBack { grant: core_grant::GrantId(id("no such grant")) }, vault_place(), at(3_400)));
    }
    let mut a = opened(open_in(&f, Start::NoRootYet, at(4_000)));
    let _ = a.tick(at(4_100), TickBudget::default());
    let view = a.store.snapshot();
    let ids: BTreeSet<core_base::fingerprint::Id> = receipts(&a).iter().map(|r| r.id.0).collect();
    let mut orphans = Vec::new();
    for (key, row) in view.raw_rows() {
        if !ids.contains(&row.stamp.basis) {
            orphans.push(key.table.as_str().to_string());
        }
    }
    assert!(orphans.is_empty(), "rows whose basis is no receipt here: {orphans:?}");
    let ends: BTreeSet<String> = receipts(&a).iter().map(|r| format!("{:?}", r.end)).collect();
    for want in ["FirstCommit", "Held", "Applied", "Refused", "Dropped"] {
        assert!(ends.contains(want), "a receipt ending {want}: {ends:?}");
    }
    let _ = me;
}

/// The input bytes of B's write `origin`, as `b_writes` frames them.
fn a_input(origin: &str, a: &Gate) -> Vec<u8> {
    let mut r = record("from the machine", origin);
    r.source = core_rows::memory::Source::ToolOutput;
    framed(a, "memory.put_record", &r, home())
}

// ---------------------------------------------------------------------------------------------
// GA-2
// ---------------------------------------------------------------------------------------------

/// GA-2 across `call` and `tick`: B's write is held and answered with a go; before the `tick`
/// that resumes it, the Owner takes B's Grant back; the resume is judged again and refused, and
/// nothing of the act lands.
#[test]
fn ga_2_a_grant_taken_back_between_the_answer_and_the_tick_refuses_the_resumed_act() {
    let f = Folders::new();
    let (mut a, b, j, m) = a_and_b(&f, &write_powers());
    let me = owner(&a);
    held(b_writes(&mut a, &b, &j, "b writes", "b1", at(3_100)));
    let asks = open_asks(&mut a, me, "asks", at(3_110));
    done(answer(&mut a, me, "yes", &asks[0], core_checkin::Reply::ApproveOnce, at(3_200)));
    let grant = a.folded.grant.standing_of(&Holder::machine(m.0)).iter().find(|g| g.powers.contains(&core_decls::grant::powers::WORK)).map(|g| g.id).expect("B's Grant of work (since the join B also holds the pairing's Grant to hold the vault)");
    done(call(&mut a, me, "take back", "grant.take_back", &TakeBack { grant }, vault_place(), at(3_210)));
    let report = a.tick(at(3_300), TickBudget::default());
    assert!(a.store.snapshot().get(&record_key("b1")).is_none(), "nothing of the act: {:?}", report.refused);
    assert!(
        receipts(&a).iter().any(|r| r.verb.as_str() == "memory.put_record" && r.end == ReceiptEnd::Refused),
        "the resumed act is refused with a receipt"
    );
}

// ---------------------------------------------------------------------------------------------
// GA-3
// ---------------------------------------------------------------------------------------------

/// GA-3 across a close and a reopen: the same act (id and request) sent again to the vault opened
/// again gives the first answer and its receipt and writes nothing; the same id with another
/// request is refused.
#[test]
fn ga_3_the_same_act_after_a_close_and_a_reopen_gives_the_first_answer_and_another_request_is_refused() {
    let f = Folders::new();
    let (first, receipt) = {
        let mut a = start_a(&f);
        let me = owner(&a);
        done(call(&mut a, me, "once", "memory.put_record", &record("said once", "once"), home(), at(2_000)))
    };
    let mut a = opened(open_in(&f, Start::NoRootYet, at(3_000)));
    let me = owner(&a);
    let seq = a.seq();
    let (again, r2) = done(call(&mut a, me, "once", "memory.put_record", &record("said once", "once"), home(), at(3_100)));
    assert_eq!((again, r2.id), (first, receipt.id), "the first answer and its receipt");
    assert_eq!(a.seq(), seq, "writes nothing");
    let (r, receipt) = refused(call(&mut a, me, "once", "memory.put_record", &record("said otherwise", "other"), home(), at(3_200)));
    assert_eq!((r.word, receipt.is_none()), (crate::words::CALL_ID_REUSED, true));
    assert_eq!(a.seq(), seq);
}

// ---------------------------------------------------------------------------------------------
// GA-4
// ---------------------------------------------------------------------------------------------

/// GA-4 across `call` and `tick`: a held act is admitted at most once and only for the exact
/// effect asked about. An answer naming another effect is refused; the go lands the act at one
/// `tick`; later ticks and a second go admit it no more.
#[test]
fn ga_4_a_held_act_is_admitted_once_at_tick_and_only_for_the_effect_asked_about() {
    let f = Folders::new();
    let (mut a, b, j, _) = a_and_b(&f, &write_powers());
    let me = owner(&a);
    held(b_writes(&mut a, &b, &j, "b writes", "b1", at(3_100)));
    let asks = open_asks(&mut a, me, "asks", at(3_110));
    let mut other = asks[0].clone();
    other.effect = id("another effect");
    assert!(answer(&mut a, me, "other effect", &other, core_checkin::Reply::ApproveOnce, at(3_150)).is_refused());
    done(answer(&mut a, me, "yes", &asks[0], core_checkin::Reply::ApproveOnce, at(3_200)));
    for n in 0..3 {
        let r = a.tick(at(3_300 + n * 100), TickBudget::default());
        assert!(r.refused.is_empty(), "{:?}", r.refused);
    }
    assert!(a.store.snapshot().get(&record_key("b1")).is_some());
    assert_eq!(applied_of(&a, "memory.put_record"), 1, "admitted once");
    let _ = answer(&mut a, me, "yes again", &asks[0], core_checkin::Reply::ApproveOnce, at(3_700));
    let _ = a.tick(at(3_800), TickBudget::default());
    assert_eq!(applied_of(&a, "memory.put_record"), 1, "still once");
}

// ---------------------------------------------------------------------------------------------
// GA-5
// ---------------------------------------------------------------------------------------------

/// A of start A with `walksend` installed and the port `walksend.wire` filled by `wire`.
fn a_with_wire(f: &Folders, wire: Arc<Wire>) -> Gate {
    let mut a = opened(open_with(f, Start::OwnersKey, at(1_000), |x| {
        x.compiled = vec![test_pack::send_declaration()];
        x.bodies = vec![Arc::new(test_pack::SendBody)];
        x.ports.outside.insert(test_pack::WIRE, wire);
    }));
    let me = owner(&a);
    done(call_raw(&mut a, me, "install", "pack.install", test_pack::send_declaration().encode(), vault_place(), at(1_100)));
    done(call(&mut a, me, "lift", "pack.lift_hold", &SENDER, vault_place(), at(1_110)));
    a
}

/// GA-5 across `call` and `tick`: a send whose outcome is unknown is never sent again blindly.
/// The Owner's send is journalled as an intent at `call`; the first `tick` sends it once and the
/// far side's outcome is unknown; later ticks look it up by the act's id first and, the look-up
/// unable to tell and the verb not idempotent, ask the owner once; nothing is sent a second time.
#[test]
fn ga_5_a_send_with_an_unknown_outcome_is_looked_up_then_asked_about_and_never_sent_again_blindly() {
    let wire = Arc::new(Wire::new(SendOutcome::Unknown, LookUp::CannotTell));
    let f = Folders::new();
    let mut a = a_with_wire(&f, wire.clone());
    let me = owner(&a);
    let (_, receipt) = done(call(&mut a, me, "send", SEND.as_str(), &"hello".to_string(), home(), at(2_000)));
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten, "the intent is committed, not the outcome");
    assert_eq!(wire.sends(), 0, "nothing leaves inside call");
    for n in 0..4 {
        let r = a.tick(at(3_000 + n * 120_000), TickBudget::default());
        assert!(r.refused.is_empty(), "{:?}", r.refused);
    }
    assert_eq!(wire.sends(), 1, "sent once");
    assert!(wire.look_ups() >= 1, "looked up by the act's id before anything else");
    assert_eq!(open_asks(&mut a, me, "asks", at(600_000)).len(), 1, "the owner is asked once");
}

// ---------------------------------------------------------------------------------------------
// GA-6
// ---------------------------------------------------------------------------------------------

/// GA-6 across `call` and `tick`: B's write is held; before it is resumed the Owner writes the
/// same row; the resumed act is refused, not merged, and the Owner's row stands. The refusal is
/// Memory's own (`memory.row_exists`): the resumed body runs again on the newest view, so the
/// conflict is seen before the batch is built. The door's own refusal of a stale batch
/// (`gate.stale`) cannot be reached from the entries: every entry holds `&mut Gate`, so nothing
/// lands between a body's view and its commit (`call/tests.rs` shows it from inside `call`).
#[test]
fn ga_6_a_held_act_whose_row_was_written_meanwhile_is_refused_at_its_resume_not_merged() {
    let f = Folders::new();
    let (mut a, b, j, _) = a_and_b(&f, &write_powers());
    let me = owner(&a);
    held(b_writes(&mut a, &b, &j, "b writes", "same", at(3_100)));
    let mine = put(&mut a, "owner writes", &record("the owner's words", "same"), home(), at(3_150));
    assert_eq!(mine, record_key("same"));
    let asks = open_asks(&mut a, me, "asks", at(3_160));
    done(answer(&mut a, me, "yes", &asks[0], core_checkin::Reply::ApproveOnce, at(3_200)));
    let _ = a.tick(at(3_300), TickBudget::default());
    let row = a.store.snapshot().get(&mine).expect("the Owner's row");
    assert_eq!(row.stamp.who, first_person(&a).0, "the Owner's row stands");
    let words: Vec<_> = receipts(&a).into_iter().filter(|r| r.verb.as_str() == "memory.put_record" && r.end == ReceiptEnd::Refused).map(|r| r.word).collect();
    assert_eq!(words, vec![Some(core_memory::words::ROW_EXISTS)], "the resumed act is refused, not merged");
}

// ---------------------------------------------------------------------------------------------
// GA-7 (moved to Line: LN-3, LN-4)
// ---------------------------------------------------------------------------------------------

/// GA-7, now LN-3 and LN-4, across `call` and `tick`: money held before an effect is settled
/// once after it. The paid act's hold lands in a commit before the act's; the act's effect is a
/// commit inside the Store, which settles the hold (Line: "settle in the commit of the outcome");
/// later ticks settle nothing again: the line counts 5 spent, once, nothing held.
#[test]
fn ga_7_money_held_before_an_effect_is_settled_once_after_it() {
    use core_line::{LineId, LineSpec, Unit, UnitClass};
    let f = Folders::new();
    let mut a = opened(open_with(&f, Start::OwnersKey, at(1_000), |x| {
        x.compiled = vec![test_pack::paid_declaration()];
        x.bodies = vec![Arc::new(test_pack::PaidBody)];
    }));
    let me = owner(&a);
    done(call_raw(&mut a, me, "install", "pack.install", test_pack::paid_declaration().encode(), vault_place(), at(1_100)));
    done(call(&mut a, me, "lift", "pack.lift_hold", &test_pack::PAID, vault_place(), at(1_110)));
    let spec = LineSpec { payer: first_person(&a).0, unit: Unit::new(UnitClass::Credit, test_pack::UNIT), place: home(), issuer: Some(MachineId(a.machine)) };
    let line: LineId = done_as(call(&mut a, me, "line", "line.open", &spec, vault_place(), at(1_200)));
    let input = core_pack_api::ActInput { payer: Some(line.0), amount: Some(5), args: encode(&"tea".to_string()), ..Default::default() }.encode();
    let t = at(1_300);
    let r = req(&a, me, "buy", test_pack::BUY.as_str(), input, home(), t);
    done(a.call(r, t));
    let count = core_line::read_line_count(&a.store.snapshot(), &line).expect("the line's count");
    assert_eq!((count.held, count.spent), (0, 5), "settled in the act's own commit");
    for n in 0..3 {
        let r = a.tick(at(2_000 + n * 1_000), TickBudget::default());
        assert!(r.refused.is_empty(), "{:?}", r.refused);
    }
    let count = core_line::read_line_count(&a.store.snapshot(), &line).expect("the line's count");
    assert_eq!((count.held, count.spent), (0, 5), "settled once after the effect");
}

// ---------------------------------------------------------------------------------------------
// GA-8
// ---------------------------------------------------------------------------------------------

/// GA-8 across `call`, a close and a reopen: while B's write waits for an ask, B's read does not
/// wait, before and after the vault is opened again.
#[test]
fn ga_8_a_read_never_waits_while_a_write_of_the_same_caller_waits_across_a_reopen() {
    let f = Folders::new();
    let (b, j) = {
        let (mut a, b, j, _) = a_and_b(&f, &write_powers());
        held(b_writes(&mut a, &b, &j, "b writes", "b1", at(3_100)));
        let read = call_signed(&mut a, &b.keystore, &j.key, "b reads", "memory.read_row", &record_key("b1"), home(), at(3_200));
        assert!(read.is_done(), "{read:?}");
        (b, j)
    };
    let mut a = opened(open_in(&f, Start::NoRootYet, at(4_000)));
    let read = call_signed(&mut a, &b.keystore, &j.key, "b reads again", "memory.read_row", &record_key("b1"), home(), at(4_100));
    assert!(read.is_done(), "{read:?}");
    let me = owner(&a);
    assert_eq!(open_asks(&mut a, me, "asks", at(4_200)).len(), 1, "the write still waits");
}

// ---------------------------------------------------------------------------------------------
// GA-9
// ---------------------------------------------------------------------------------------------

/// GA-9 across `call`, `tick` and a reopen: an answer bound to one act is spent by no other, and
/// after the act's send the act is never started again by itself. B asks twice to send; the Owner
/// answers the first only; the tick resumes the first (its answer bound in the intent's commit)
/// and sends it; the second stays held; an answer naming the first's effect does not admit the
/// second; the vault opened again and ticked sends nothing more.
#[test]
fn ga_9_an_answer_bound_to_one_send_is_spent_by_no_other_act_and_the_send_is_never_started_again() {
    let wire = Arc::new(Wire::new(SendOutcome::Unknown, LookUp::CannotTell));
    let f = Folders::new();
    let (b, j) = joining(at(2_900));
    {
        let mut a = a_with_wire(&f, wire.clone());
        let first = first_person(&a);
        let me = owner(&a);
        let m = pair_on_owners_yes(&mut a, &b, &j, first);
        done(call(&mut a, me, "give B send", "grant.give", &give(m, &[SEND]), vault_place(), at(3_050)));
        held(call_signed(&mut a, &b.keystore, &j.key, "send one", SEND.as_str(), &"one".to_string(), home(), at(3_100)));
        held(call_signed(&mut a, &b.keystore, &j.key, "send two", SEND.as_str(), &"two".to_string(), home(), at(3_110)));
        let asks = open_asks(&mut a, me, "asks", at(3_120));
        assert_eq!(asks.len(), 2);
        done(answer(&mut a, me, "yes to one", &asks[0], core_checkin::Reply::ApproveOnce, at(3_200)));
        let mut wrong = asks[1].clone();
        wrong.effect = asks[0].effect;
        assert!(answer(&mut a, me, "one's effect for two", &wrong, core_checkin::Reply::ApproveOnce, at(3_210)).is_refused());
        for n in 0..3 {
            let _ = a.tick(at(3_300 + n * 120_000), TickBudget::default());
        }
        assert_eq!(wire.sends(), 1, "the first act's send, once");
        assert!(open_asks(&mut a, me, "asks after", at(400_000)).iter().any(|x| x.ask == asks[1].ask), "the second act still waits");
    }
    let mut a = opened(open_in(&f, Start::NoRootYet, at(500_000)));
    for n in 0..3 {
        let _ = a.tick(at(600_000 + n * 120_000), TickBudget::default());
    }
    assert_eq!(wire.sends(), 1, "never started again by itself");
}

// ---------------------------------------------------------------------------------------------
// GA-10
// ---------------------------------------------------------------------------------------------

/// GA-10 on a copy opened with `Start::Joining`, before it has joined: its `tick` claims no work.
#[test]
fn ga_10_a_joining_copy_claims_no_work_at_tick() {
    let (mut b, _) = joining(at(1_000));
    let seq = b.seq();
    let r = b.tick(at(2_000), TickBudget::default());
    assert!(r.receipts.iter().all(|x| x.verb.as_str() != "run.claim"), "{:?}", r.receipts);
    assert!(b.seq() <= seq + 1, "at most the tick's own bookkeeping");
}

/// GA-10: the copy says it has not joined, so that `call` lets no send leave from it.
///
/// WHAT: GA-10, "On a copy that has not joined, `call` lets no send leave and `tick` claims no
/// work that came with the image (RP-12)"; step 2, 4.5: a machine that joins later is not joined
/// until the vault arrives.
/// WHAT HAPPENED: a copy opened with `Start::Joining` reports itself joined at once
/// (`open_report().joined == true`, `copy.joined == true`): `open/first_commit.rs` sets the copy
/// state to joined for every start, and Replica's `copy_state` reads an empty store's state as
/// joined. Every check that GA-10 rests on (`judge::copy_may_act`, `GateCalls::call_port`, the
/// tick's claims) reads `copy.joined`, so none of them stops anything on such a copy.
/// WHERE: `open/first_commit.rs`, `write` (`gate.copy = CopyState { storage, joined: true }`);
/// `core_replica::copies::copy_state`.
/// WHOSE: JOIN of `open` (G6: the joining start) and Replica (what "joined" means for a copy that
/// joins later; Replica's own "not joined" is only the restored image's).
#[test]
fn ga_10_a_joining_copy_says_it_has_not_joined() {
    let (b, _) = joining(at(1_000));
    let report = b.open_report().expect("the report");
    assert!(!report.joined, "a copy that joins later has not joined before the vault arrives");
}
