//! Erase confirmation across the Gate, with independent on-disk Stores.

use crate::laboratory::{Lab, OWNER, confirm_erase_at_log};
use core_gate::core_body::part_b::machine::{MachineArgs, REMOVE};
use core_memory::PresenceState;
use core_memory::shapes::KIND_RECORD;
use core_memory::words::{WORK_ERASE_CARRY, WORK_ERASE_SWEEP_ARRIVED};
use core_replica::holding::confirmations;
use core_replica::{Unit, carry_progress, decode};
use core_rows::store::View;
use core_vault::log::log_place;
use std::collections::BTreeSet;

#[test]
fn repeat_delivery_before_arrived_sweep_never_confirms_early() {
    let mut a = Lab::rooted();
    a.tick_ok();
    let mut b = a.pair_in_folder();
    let word = "halcyonquill";
    let row = a.keep(OWNER, KIND_RECORD, word, log_place());
    a.exchange(&mut b.gate);
    b.rest();
    assert!(b.rows().get(&row).is_some());
    b.assert_on_disk(&[word], true);

    confirm_erase_at_log(&mut a, &row);
    a.rest();
    let local = core_memory::erase_progress(&a.rows(), &row).unwrap();
    assert!(local.swept_here && !local.complete);
    assert!(local.left.contains(&"FreedFileBlocks".to_string()));
    let t = a.next();
    let mut units = a.gate.units_for(b.machine(), t).into_iter();
    let mark = units
        .find(|bytes| {
            let unit = decode(bytes).expect("valid outgoing unit");
            matches!(unit, Unit::EraseMark(m) if m.marked().as_ref() == Some(&row))
        })
        .expect("A carries the erase mark");
    let key = core_memory::erase_marker_key(&row);
    for delivery in [mark.clone(), mark] {
        let t = b.next();
        let report = b.gate.receive(a.machine(), vec![delivery], t);
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert!(b.rows().get(&row).is_none());
        assert!(b.rows().owes_for(&WORK_ERASE_SWEEP_ARRIVED, &key));
        assert!(b.gate.owes_work());
        assert!(!confirmations(&b.rows(), &row).contains(&b.machine()));
    }

    b.rest();
    assert!(!b.rows().owes(&WORK_ERASE_SWEEP_ARRIVED));
    let scrub = core_memory::swept_record(&b.rows(), &row).unwrap();
    assert!(scrub.left.contains(&"FreedFileBlocks".to_string()));
    b.assert_on_disk(&[word], false);
    assert!(confirmations(&b.rows(), &row).contains(&b.machine()));
    a.exchange(&mut b.gate);
    a.rest();
    let progress = core_memory::erase_progress(&a.rows(), &row).unwrap();
    assert_eq!(progress.stage, PresenceState::ErasedCompleteInVault);
    assert!(!a.rows().owes(&WORK_ERASE_CARRY));
}

#[test]
fn removed_holder_after_carry_freeze_closes_with_named_missing_holder() {
    let mut a = Lab::rooted();
    a.tick_ok();
    let mut b = a.pair_in_folder();
    let mut c = a.pair_in_folder();
    let row = a.keep(OWNER, KIND_RECORD, "held on three machines", log_place());
    a.exchange(&mut b.gate);
    a.exchange(&mut c.gate);
    assert!(b.rows().get(&row).is_some() && c.rows().get(&row).is_some());
    confirm_erase_at_log(&mut a, &row);
    a.rest();
    let frozen = BTreeSet::from([a.machine(), b.machine(), c.machine()]);
    assert_eq!(carry_progress(&a.rows(), &row).unwrap().holders, frozen);

    a.exchange(&mut b.gate);
    b.rest();
    a.exchange(&mut b.gate);
    a.rest();
    let real = BTreeSet::from([a.machine(), b.machine()]);
    assert_eq!(confirmations(&a.rows(), &row), real);
    assert!(a.rows().owes(&WORK_ERASE_CARRY));
    assert!(!carry_progress(&a.rows(), &row).unwrap().complete);

    a.owner(
        REMOVE,
        &MachineArgs {
            machine: c.machine(),
        },
    );
    a.rest();
    let progress = core_memory::erase_progress(&a.rows(), &row).unwrap();
    assert_eq!(
        progress.stage,
        PresenceState::ErasedClosedWithRemovedMachine
    );
    assert_eq!(progress.never_confirmed, BTreeSet::from([c.machine().0]));
    assert!(!progress.confirmed.contains(&c.machine().0));
    let carry = carry_progress(&a.rows(), &row).unwrap();
    assert!(carry.complete);
    assert_eq!(carry.holders, frozen);
    assert_eq!(carry.confirmed, real);
    assert!(!a.rows().owes(&WORK_ERASE_CARRY));
}
