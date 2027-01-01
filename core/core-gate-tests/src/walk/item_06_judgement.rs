//! A paired machine has a grant to work, but no role. Its writes still need a decision.

use super::bench::*;
use super::item_04_machines::{Joiner, joining, pair_on_owners_yes};
use crate::laboratory::stated_record as record;
use crate::open::Start;
use crate::tick::TickBudget;
use crate::types::ReceiptEnd;
use crate::{CallAnswer, Gate};
use core_grant::fold::Give;
use core_decls::grant::Holder;
use core_grant::{GrantKind, Reach};
use core_machine::MachineId;
use core_rows::store::View;

fn work_for(m: MachineId) -> Give {
    let powers = [core_decls::grant::powers::WORK, core_decls::grant::powers::READ];
    Give::new(Holder::machine(m.0), None, powers.into(), Reach::At(home()), GrantKind::Ordinary)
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
    done(answer(&mut a, me, "yes", &asks[0], core_checkin::Reply::ApproveOnce, at(4_300)));
    let replay = a.tick(at(4_400), TickBudget::default());
    assert!(replay.refused.is_empty(), "{:?}", replay.refused);
    let (_, same) = done(by_b(&mut a, &b, &j, "b writes", "b1", at(4_500)));
    assert_eq!(same.id, applied[0].id);
    let applied = receipts(&a).into_iter().filter(|r| r.verb.as_str() == "memory.put_record" && r.end == ReceiptEnd::Applied).count();
    assert_eq!(applied, 1, "still one");
    assert!(a.seq() <= seq + 1, "at most the tick's own bookkeeping");
}
