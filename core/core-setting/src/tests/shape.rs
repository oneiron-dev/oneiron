//! A key its pack keeps no longer as a Setting: what is left of it is edits of a preset, each at its own place.

use super::*;
use proptest::prelude::*;

const OLD: Name = Name::new("test.lines_shown");
const PLACES: usize = 2;

fn declared(retired: bool) -> KeyDecl {
    let places = [PlaceKind::Vault, PlaceKind::Project];
    let old = KeyDecl::new(
        OLD,
        Value::Int(7),
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    );
    KeyDecl {
        retired,
        ..old.at(&places)
    }
}

fn places() -> [SettingPlace; PLACES] {
    [SettingPlace::Vault, project("p")]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// THE LAW: at the open of the build that retired a key, each value that was set stands as an edit at its own place,
    /// as it was, a zero among them, and no other row of it is left; the next open finds nothing to move. No edit meets
    /// another: the nearest is the field, though a wider one says less.
    #[test]
    fn a_value_of_a_retired_key_moves_once_to_its_own_place_and_meets_no_other(
        said in proptest::array::uniform2(proptest::option::of(0..=20_i64)),
    ) {
        let (store, mut w, _) = opened();
        let before = build_adding(vec![declared(false)]);
        let now = build_adding(vec![declared(true)]);
        for (place, value) in places().into_iter().zip(said) {
            if let Some(value) = value {
                set_now(&store, &mut w, &before, &OLD, place, Value::Int(value));
            }
        }
        let move_them = || moved_at_open(&store.snapshot(), &SettingPart::new(), &now, false);
        let moved = move_them();
        prop_assert_eq!(moved.is_empty(), said == [None; PLACES]);
        if !moved.is_empty() {
            apply(&mut w, moved, "the open");
        }
        prop_assert!(move_them().is_empty(), "the next open");
        let view = store.snapshot();
        for (place, value) in places().into_iter().zip(said) {
            let edit = view.get(&slot_row_key(&declared(true), &place));
            let edit = edit.and_then(|row| row.read::<ValueRow>()).map(|row| row.value);
            prop_assert_eq!(edit, value.map(|value| RowValue::Set(Value::Int(value))));
            prop_assert!(view.get(&value_row_key(&OLD, &place)).is_none());
        }
        let [vault, nearest] = said;
        let field = read(&store, &now, &OLD, &at(&[(0, "p")])).value;
        prop_assert_eq!(field, Value::Int(nearest.or(vault).unwrap_or(7)));
    }
}

/// A source act that another machine made under the old build and that arrives late lands at its own place like any
/// other: the fold writes the edit, and no Setting.
#[test]
fn a_late_act_of_an_old_build_lands_as_the_edit_at_its_place() {
    let now = build_adding(vec![declared(true)]);
    let (store, mut w, _) = opened();
    let writes = vec![SlotWrite::set(
        OLD,
        project("p"),
        &Value::Int(0),
        Vec::new(),
    )];
    let late = act("from another machine", writes);
    let mut part = SettingPart::new();
    fold(&mut part, &late, &owner_proofs(), &now).expect("the act counts");
    apply(
        &mut w,
        projection(&store.snapshot(), &part, &now),
        "the late act",
    );
    let view = store.snapshot();
    assert!(
        view.get(&slot_row_key(&declared(true), &project("p")))
            .is_some()
    );
    assert!(view.get(&value_row_key(&OLD, &project("p"))).is_none());
    assert_eq!(
        read(&store, &now, &OLD, &at(&[(0, "p")])).value,
        Value::Int(0)
    );
}
