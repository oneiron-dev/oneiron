//! The old names of what a pack's preset holds now (`core_pack_api::Declaration::retired_keys`): `setting.read`,
//! `setting.set` and `setting.clear` of such a name go on as they did, by one route and under one authority.
//!
//! The name stays in the one table of keys, so each verb finds it, judges who may change it, signs the change in a
//! rooted vault and lists it as it does any key. What differs is where the value stands and what it is: an edit of the
//! preset's field at that place, in `setting.shape`. It meets no other value, it is written by nobody but a caller who
//! says it, and a vault where nobody said it holds no row of it: the read answers the preset's own value.

use core_decls::setting::{KeyDecl, SettingPlace};
use core_rows::store::RowKey;

/// The row a slot's own value stands in: the edit of the preset for an old name, the Setting's value for any other.
pub(super) fn row_of(decl: &KeyDecl, place: &SettingPlace) -> RowKey {
    core_setting::slot_row_key(decl, place)
}

#[cfg(test)]
mod tests {
    use super::super::super::testing::{Bench, core_declaration, output, world};
    use super::super::{
        CLEAR, Change, READ, READ_SLOT, SET, Slot, SlotRevision, SlotValue, ValueInForce,
    };
    use core_base::register::Name;
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SettingPlace, SlotStanding, Value};
    use core_people::PersonKind;
    use core_rows::store::View;

    const OLD: Name = Name::new("setting.trial_lines_shown");

    /// The rows of the old name in the two tables: the edits, and the values of Settings.
    fn rows(b: &Bench) -> (usize, usize) {
        let of = |table: &Name| b.view().scan(table, OLD.as_str().as_bytes()).len();
        (
            of(&core_setting::TABLE_SHAPE),
            of(&core_setting::TABLE_VALUE),
        )
    }

    #[test]
    fn an_old_name_is_read_set_and_cleared_as_before_and_its_value_stands_as_an_edit_of_the_preset()
    {
        let mut declaration = core_declaration();
        let old = KeyDecl::new(
            OLD,
            Value::Int(7),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        );
        declaration
            .retired_keys
            .push(old.at(&[PlaceKind::Vault, PlaceKind::Project]));
        let mut b = Bench::of(&declaration);
        let ana = b.person("ana", PersonKind::Human);
        let read =
            |b: &mut Bench| output::<ValueInForce>(&b.call(&READ, ana, world(), &OLD).unwrap());
        assert_eq!(
            (read(&mut b).value, rows(&b)),
            (Value::Int(7), (0, 0)),
            "the preset's own value, and no row of it"
        );

        let slot = Slot {
            key: OLD,
            place: SettingPlace::Vault,
        };
        // A zero is a value like any other; a larger one is no meet with what stood.
        for said in [0, 40] {
            let value = Value::Int(said);
            let ask = SlotValue {
                key: OLD,
                place: SettingPlace::Vault,
                value: value.clone(),
            };
            let change: Change = output(&b.call(&SET, ana, world(), &ask).unwrap());
            assert!(!change.signed, "a row where the vault has no root");
            assert_eq!((read(&mut b).value, rows(&b)), (value.clone(), (1, 0)));
            let own: SlotRevision = output(&b.call(&READ_SLOT, ana, world(), &slot).unwrap());
            assert_eq!(
                (own.value, own.standing),
                (Some(value), SlotStanding::Settled)
            );
        }
        b.call(&CLEAR, ana, world(), &slot).unwrap();
        assert_eq!(
            (read(&mut b).value, rows(&b)),
            (Value::Int(7), (0, 0)),
            "back to the preset's own"
        );
    }

    #[test]
    fn an_old_name_asks_for_the_same_authority_as_any_setting() {
        let mut declaration = core_declaration();
        let old = KeyDecl::new(
            OLD,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        );
        declaration
            .retired_keys
            .push(old.at(&[PlaceKind::Vault]).risky());
        let mut b = Bench::of(&declaration);
        let (owner, member) = (
            b.person("owner", PersonKind::Human),
            b.person("member", PersonKind::Human),
        );
        b.owner(owner);
        let ask = SlotValue {
            key: OLD,
            place: SettingPlace::Vault,
            value: Value::Bool(true),
        };
        let refused = b.call(&SET, member, world(), &ask).unwrap_err();
        assert_eq!(refused.word, core_setting::words::RISKY_NEEDS_OWNER);
        b.call(&SET, owner, world(), &ask).unwrap();
        let edit = super::row_of(b.tables.keys.require(&OLD).unwrap(), &SettingPlace::Vault);
        assert!(b.view().get(&edit).is_some(), "the Owner's own edit");
    }
}
