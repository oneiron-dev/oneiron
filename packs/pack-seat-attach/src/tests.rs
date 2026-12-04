//! The declaration and the pure parts, with properties: a harness reading page by page from its cursor takes every
//! wake of the try once and none twice; an ack marks each wake of the try once; the lease ends only after it lapsed.

use crate::forms::{Cause, MessageClass, WakeCarried};
use crate::lease::{gone, mark, page_from, undone};
use crate::{declaration, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;

fn wake(n: u32) -> WakeCarried {
    let id = Id::of(Purpose::new("seatattach.tests"), &[&n.to_be_bytes()]);
    WakeCarried { wake: id, cause: Cause { kind: Name::new("notes.note"), row: RowKey::by_id(Name::new("notes.note"), id) }, class: MessageClass::FollowUp, caused_by: id }
}

#[test]
fn the_declaration_holds_one_kind_five_verbs_three_entries_and_two_normal_keys() {
    let d = declaration::declaration();
    assert_eq!(d.kinds.len(), 1);
    assert_eq!(d.verbs.len(), 8);
    for verb in [verbs::ATTACH, verbs::DETACH, verbs::TAKE, verbs::ACK, verbs::RESULT] {
        assert!(d.verbs.iter().any(|v| v.name == verb && v.fills.is_none()), "{verb}");
    }
    assert_eq!(d.verbs.iter().filter(|v| v.fills.is_some()).count(), 3, "the three entries of dispatch.seat");
    assert_eq!(d.keys.len(), 2);
    assert!(d.keys.iter().all(|k| k.set_by != core_pack_api::decls::setting::SetBy::Risky), "ruling (a): the keys are NORMAL");
    assert_eq!(d.pin(), declaration::declaration().pin(), "the pin is stable");
}

proptest! {
    #[test]
    fn pages_from_the_cursor_give_every_wake_once(count in 0u32..40, page in 1i64..9, handed in 0u64..50) {
        let wakes: Vec<WakeCarried> = (0..count).map(wake).collect();
        let (mut cursor, mut seen) = (0u64, Vec::new());
        loop {
            let (got, next) = page_from(handed, &wakes, cursor, page);
            prop_assert!(got.len() as i64 <= page);
            if got.is_empty() { prop_assert_eq!(next, handed + count as u64); break; }
            seen.extend(got.into_iter().map(|w| w.wake));
            cursor = next;
        }
        prop_assert_eq!(seen, wakes.iter().map(|w| w.wake).collect::<Vec<_>>());
    }

    #[test]
    fn an_ack_marks_each_wake_of_the_try_once(count in 1u32..20, acks in proptest::collection::vec(0u32..30, 0..40)) {
        let wakes: Vec<WakeCarried> = (0..count).map(wake).collect();
        let mut taken = Vec::new();
        let ids: Vec<Id> = acks.iter().map(|n| wake(*n).wake).collect();
        let first = mark(&mut taken, &wakes, &ids);
        let again = mark(&mut taken, &wakes, &ids);
        prop_assert_eq!(again, 0, "a repeated ack marks nothing");
        prop_assert_eq!(first as usize, taken.len());
        prop_assert!(taken.iter().all(|id| wakes.iter().any(|w| &w.wake == id)), "only wakes of the try are marked");
        prop_assert_eq!(undone(&wakes, &taken).len() + taken.len(), wakes.len());
    }

    #[test]
    fn the_lease_ends_only_after_it_lapsed(last in 0u64..1_000_000, lease in -5i64..500_000, gap in 0u64..1_000_000) {
        let effective = if lease > 0 { lease as u64 } else { declaration::LEASE_MS as u64 };
        prop_assert_eq!(gone(Moment(last), Moment(last + gap), lease), gap > effective);
    }
}
