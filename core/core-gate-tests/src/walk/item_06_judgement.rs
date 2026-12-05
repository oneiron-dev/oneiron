//! Item 6 of "What a bare node can do": "Judge every act: the proved person, the live power, else
//! the ask; hold the ask across restarts; settle once; write the receipt."
//!
//! The second actor here is a machine: B, paired on A (item 4), calling A's Gate with its own key
//! (a second person needs the Owner's accept in the invitee's place: item 2). A machine holds no
//! role, so its writes ask. The redeem gives B its Grant to hold the vault; its Grant to work at
//! the home world is the Owner's `grant.give`.

use super::bench::*;
use super::item_04_machines::{Joiner, joining, pair_on_owners_yes};
use super::item_05_memory::record;
use crate::open::Start;
use crate::tick::TickBudget;
use crate::types::ReceiptEnd;
use crate::{CallAnswer, Gate};
use core_grant::fold::{Give, TakeBack};
use core_decls::grant::Holder;
use core_grant::{GrantKind, Reach};
use core_machine::MachineId;
use core_rows::store::View;

fn work_for(m: MachineId) -> Give {
    Give {
        holder: Holder::machine(m.0),
        role: None,
        powers: [core_decls::grant::powers::WORK, core_decls::grant::powers::READ].into_iter().collect(),
        reach: Reach::At(home()),
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    }
}

/// B's write: a tool's output (a machine of the vault writes as Memory's outside writer, TRIAL
/// verbs-a-2, and an outside writer may label content only as a tool's output or an import:
/// Memory's `source_fits_writer`).
fn by_b(a: &mut Gate, b: &Gate, j: &Joiner, name: &str, origin: &str, t: crate::Times) -> CallAnswer {
    let mut r = record("seen by the machine", origin);
    r.source = core_rows::memory::Source::ToolOutput;
    call_signed(a, &b.keystore, &j.key, name, "memory.put_record", &r, home(), t)
}

fn record_key(origin: &str) -> core_rows::store::RowKey {
    core_rows::memory::record_key(core_memory::record_id(&core_memory::shapes::KIND_RECORD, origin.as_bytes()))
}

/// 6.1 The proved person: a proof that does not verify, and a key that speaks for nobody, are
/// refused before anything is judged, and write nothing.
#[test]
fn item_6_an_act_without_a_proof_is_refused_and_writes_nothing() {
    let f = Folders::new();
    let mut a = start_a(&f);
    let t = at(3_000);
    let seq = a.seq();
    // A stranger's key.
    let stranger = Device::new();
    let (r, receipt) = refused(call_from_device(&mut a, &stranger, "stranger", "memory.put_record", &record("x", "x"), home(), t));
    assert_eq!((r.word, receipt.is_none()), (core_people::words::KEY_NOT_BOUND, true));
    // The Owner's key over another call's challenge.
    let me = owner(&a);
    let mut req = req(&a, me, "the call signed", "memory.put_record", framed(&a, "memory.put_record", &record("y", "y"), home()), home(), t);
    req.call = crate::CallId::of(&[b"another call"]);
    let (r, receipt) = refused(a.call(req, t));
    assert_eq!((r.word, receipt.is_none()), (core_people::words::BAD_PROOF, true));
    assert_eq!(a.seq(), seq, "nothing written");
}

/// 6.2 The live power; 6.3 else the ask; 6.6 the receipt of each. B without a Grant at the place
/// is refused with Grant's word and a receipt; with one, its write waits for an ask (held, with a
/// receipt, nothing of the act written); once the Grant is taken back, the next call is refused.
#[test]
fn item_6_the_live_power_is_judged_else_the_act_waits_for_an_ask() {
    let f = Folders::new();
    let mut a = start_a(&f);
    let (b, j) = joining(at(2_900));
    let first = first_person(&a);
    let me = owner(&a);
    let m = pair_on_owners_yes(&mut a, &b, &j, first);
    // No power at the home world.
    let (r, receipt) = refused(by_b(&mut a, &b, &j, "b, no power", "b0", at(3_000)));
    assert_eq!(r.word, core_grant::words::MISSING_POWER);
    assert_eq!(receipt.expect("a refusal's receipt").end, ReceiptEnd::Refused);
    // The power given: the write waits.
    done(call(&mut a, me, "give B work", "grant.give", &work_for(m), vault_place(), at(3_050)));
    let (_, receipt) = held(by_b(&mut a, &b, &j, "b, with power", "b1", at(3_100)));
    assert_eq!((receipt.end, receipt.actor), (ReceiptEnd::Held, Holder::machine(m.0)));
    assert!(a.store.snapshot().get(&record_key("b1")).is_none(), "nothing of the act yet");
    assert_eq!(open_asks(&mut a, me, "asks", at(3_110)).len(), 1);
    // The Grant taken back: refused again.
    let grant = a.folded.grant.standing_of(&Holder::machine(m.0)).iter().find(|g| g.powers.contains(&core_decls::grant::powers::WORK)).map(|g| g.id).expect("B's Grant of work (since the join B also holds the pairing's Grant to hold the vault)");
    done(call(&mut a, me, "take back", "grant.take_back", &TakeBack { grant }, vault_place(), at(3_200)));
    assert_eq!(refused(by_b(&mut a, &b, &j, "b, taken back", "b2", at(3_300))).0.word, core_grant::words::MISSING_POWER);
}

/// 6.4 Hold the ask across restarts: A is closed and opened again from its folder; the held act
/// and its ask are still there and nothing ran. 6.5 Settle once: the Owner's go lands the act at
/// the next `tick` (one receipt "applied" for the call); a second answer and a second tick change
/// nothing; the same call sent again gives the first answer.
#[test]
fn item_6_the_ask_is_held_across_a_restart_and_settled_once_with_its_receipt() {
    let f = Folders::new();
    let (b, j) = joining(at(2_900));
    {
        let mut a = start_a(&f);
        let first = first_person(&a);
        let me = owner(&a);
        let m = pair_on_owners_yes(&mut a, &b, &j, first);
        done(call(&mut a, me, "give B work", "grant.give", &work_for(m), vault_place(), at(3_050)));
        held(by_b(&mut a, &b, &j, "b writes", "b1", at(3_100)));
    }
    // Closed; opened again.
    let mut a = opened(open_in(&f, Start::NoRootYet, at(4_000)));
    let me = owner(&a);
    let asks = open_asks(&mut a, me, "asks after the restart", at(4_010));
    assert_eq!(asks.len(), 1, "the ask is still open");
    let nothing = a.tick(at(4_020), TickBudget::default());
    assert!(a.store.snapshot().get(&record_key("b1")).is_none(), "nothing runs by itself: {:?}", nothing.refused);
    // The go, then the tick that resumes the held act.
    done(answer(&mut a, me, "yes", &asks[0], core_checkin::Reply::ApproveOnce, at(4_100)));
    let report = a.tick(at(4_200), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(a.store.snapshot().get(&record_key("b1")).is_some(), "the act landed");
    let applied: Vec<_> = receipts(&a).into_iter().filter(|r| r.verb.as_str() == "memory.put_record" && r.end == ReceiptEnd::Applied).collect();
    assert_eq!(applied.len(), 1, "one receipt says applied");
    // Settled once: the same answer again, another tick, the same call again.
    let seq = a.seq();
    let again = answer(&mut a, me, "yes", &asks[0], core_checkin::Reply::ApproveOnce, at(4_300));
    assert!(again.is_done(), "the same answer gives the first settlement: {again:?}");
    let _ = a.tick(at(4_400), TickBudget::default());
    let same = by_b(&mut a, &b, &j, "b writes", "b1", at(4_500));
    assert!(same.is_done(), "the same call gives its first answer: {same:?}");
    let applied = receipts(&a).into_iter().filter(|r| r.verb.as_str() == "memory.put_record" && r.end == ReceiptEnd::Applied).count();
    assert_eq!(applied, 1, "still one");
    assert!(a.seq() <= seq + 1, "at most the tick's own bookkeeping");
}

/// A of start A with B paired and given work at the home world, and one write of B held for an
/// ask (for item 8 and the GA walk).
pub(super) fn a_with_a_held_write_of_b() -> (Gate, Gate, Joiner) {
    let f = Folders::new();
    let mut a = start_a(&f);
    let (b, j) = joining(at(2_900));
    let first = first_person(&a);
    let me = owner(&a);
    let m = pair_on_owners_yes(&mut a, &b, &j, first);
    done(call(&mut a, me, "give B work", "grant.give", &work_for(m), vault_place(), at(3_050)));
    held(by_b(&mut a, &b, &j, "b writes", "b1", at(3_100)));
    (a, b, j)
}
