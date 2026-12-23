//! The cap read through Setting's standing (card T30 and the read's worst standing): a row of the chain that Setting
//! cannot vouch for makes the line read zero, whichever place holds it and whatever a healthy row elsewhere says; the
//! largest number is a finite cap.

use super::*;
use core_setting::{SettingPlace, RowValue, SlotStanding, ValueRow};

/// The two places of the chain of a line's cap: the line's item and the vault.
fn places(line: &LineId) -> [SettingPlace; 2] {
    [cap_place(line), SettingPlace::Vault]
}

/// Puts a row of `standing` holding `value` at `place`, and a healthy lower cap at the other place of the chain.
fn reads_zero_beside_a_healthy_cap(value: RowValue, standing: SlotStanding, what: &str) {
    for at in 0..2 {
        let mut w = World::new();
        let line = w.open(usd(), None);
        let (bad, healthy) = (places(&line)[at], places(&line)[1 - at]);
        w.put_cap_at(healthy, Some(10));
        let row = ValueRow { key: KEY_CAP, place: bad, value: value.clone(), standing };
        let a = w.a;
        w.apply(Batch::new().put(cap_row_at(bad, &row)), a).expect("lands");
        assert_eq!(w.cap(&line), Cap::AtMost(0), "{what} at {bad:?}, a cap of 10 at {healthy:?}");
        assert_eq!(word(w.hold_act(&line, 1)), words::OVER_CAP, "{what} at {bad:?}");
    }
}

// A conflicting cap row beside a healthy cap must read zero, not the healthy cap.
#[test]
fn a_cap_row_in_conflict_at_any_place_of_the_chain_reads_zero() {
    reads_zero_beside_a_healthy_cap(RowValue::Set(Value::Int(500)), SlotStanding::Conflict, "a row in conflict");
}
