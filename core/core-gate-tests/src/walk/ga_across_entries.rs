//! GA-1 to GA-10 of step 3, part 1.17 (the life of one act), each as one test across the Gate's
//! entries where one entry alone cannot show it. The second actor is machine B, paired on A, whose
//! writes ask (item 6); a send leaves through the walk's `walksend` pack and a counting port.

use super::bench::*;
use super::item_04_machines::{Joiner, joining, pair_on_owners_yes};
use super::item_05_memory::{record};
use super::test_pack::{self};
use crate::open::Start;
use crate::tick::TickBudget;
use crate::{Gate};
use core_grant::fold::{Give};
use core_decls::grant::Holder;
use core_grant::{GrantKind, Reach};
use core_machine::MachineId;
use core_base::register::Name;
use core_rows::store::{RowKey, View};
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

// ---------------------------------------------------------------------------------------------
// GA-1
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// GA-2
// ---------------------------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------------------------
// GA-5
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// GA-6
// ---------------------------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------------------------
// GA-9
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// GA-10
// ---------------------------------------------------------------------------------------------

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
