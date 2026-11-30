//! The cap read through Setting's standing (card T30 and the read's worst standing): a row of the chain that Setting
//! cannot vouch for makes the line read zero, whichever place holds it and whatever a healthy row elsewhere says; the
//! largest number is a finite cap.

use super::*;
use core_setting::{RowValue, SettingPlace, SlotStanding, ValueRow};

/// The two places of the chain of a line's cap: the line's item and the vault.
fn places(line: &LineId) -> [SettingPlace; 2] {
    [cap_place(line), SettingPlace::Vault]
}

/// Puts a row of `standing` holding `value` at `place`, and a healthy lower cap at the other place of the chain; the
/// line must read zero and refuse a hold of one.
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

/// A row of the cap whose standing is "in conflict", at the item or at the vault, makes the line read zero, even when a
/// lower healthy cap at the other place would decide the meet.
#[test]
fn a_cap_row_in_conflict_at_any_place_of_the_chain_reads_zero() {
    reads_zero_beside_a_healthy_cap(RowValue::Set(Value::Int(500)), SlotStanding::Conflict, "a row in conflict");
}

/// A row of the cap that "cannot be read", at the item or at the vault, makes the line read zero, even when a lower
/// healthy cap at the other place would decide the meet.
#[test]
fn a_cap_row_that_cannot_be_read_at_any_place_of_the_chain_reads_zero() {
    reads_zero_beside_a_healthy_cap(RowValue::Set(Value::Int(500)), SlotStanding::Unreadable, "a number marked unreadable");
    reads_zero_beside_a_healthy_cap(RowValue::Unreadable, SlotStanding::Unreadable, "a row with no value");
}

/// "No cap" is the key's absent value, not a number: the largest number stored is a finite cap like any other, and
/// clearing it gives the absent value back.
#[test]
fn the_largest_number_is_a_finite_cap_and_no_cap_is_the_absent_value() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    let top = u64::try_from(i64::MAX).expect("fits");
    w.set_cap(&line, i64::MAX);
    assert_eq!(w.cap(&line), Cap::AtMost(top));
    assert_eq!(word(w.hold_act(&line, top + 1)), words::OVER_CAP);
    w.put_cap(&line, None);
    let in_force = value_in_force(&w.view(), &w.keys, &KEY_CAP, &ReadAt::item(line.0)).expect("reads");
    assert_eq!((in_force.value, in_force.source), (Value::Absent, core_setting::Source::Default));
    assert_eq!(w.cap(&line), Cap::Uncapped);
}
