//! The edits of a preset at a place: what is left of a Setting whose key its pack retired
//! (`core_pack_api::Declaration::retired_keys`).
//!
//! The choice itself is a field of a preset the pack ships. An old vault holds explicit values for it, and an old caller
//! still sets one by the key's name: each is an EDIT of that field, at the vault, a project or a person. No such value
//! meets another (the narrowest edit is the field: [`KeyDecl::values_meet`]), none is a row of `setting.value`, and the
//! preset's own value is written into no vault. Who may make an edit, the signed act behind it and its entry in the list
//! of changes are those of the Setting it was, so an act that arrives late lands at its own place like any other.

use crate::TABLE_VALUE;
use crate::key::KeyTable;
use crate::row::{
    PIN_PREFIX, RowValue, SlotId, ValueRow, expect_as_seen, pin_draft, pin_of_row_key, pin_row_key,
    slot_of_row_key, slot_row_key, value_draft,
};
use crate::slot::{SettingPart, SlotStanding};
use core_base::register::Name;
use core_decls::setting::KeyDecl;
use core_rows::store::{Batch, Row, RowKey, View};

/// The table of the edits, one row for each retired key and place, under the key its value row had.
pub const TABLE_SHAPE: Name = Name::new("setting.shape");
pub const KIND_SHAPE: Name = Name::new("setting.shape");

/// At an open: each value of a retired key that still stands in `setting.value` becomes the edit at the same place, with
/// the value it had (a `false` and a zero too), and leaves that table. A row that cannot be read stays one that cannot
/// be read. Where an edit stands already the later of the two rows is kept. In a rooted vault a slot that holds signed
/// acts takes its row from the fold ([`crate::projection`]) and only the old row leaves. Asked again it finds nothing.
pub fn moved_at_open(view: &dyn View, part: &SettingPart, keys: &KeyTable, rooted: bool) -> Batch {
    let left = keys.retired().flat_map(|decl| {
        let of_key = [decl.name.as_str().as_bytes(), &[0]].concat();
        view.scan(&TABLE_VALUE, &of_key)
            .into_iter()
            .map(move |(key, row)| (decl, RowKey::new(TABLE_VALUE, key), row))
    });
    let batch = left.fold(Batch::new(), |batch, (decl, old, row)| {
        let Some(slot) = slot_of_row_key(&old) else {
            return batch;
        };
        let edit = slot_row_key(decl, &slot.place);
        let later_edit = view
            .get(&edit)
            .is_some_and(|edit| edit.stamp.when >= row.stamp.when);
        let from_the_fold = rooted && part.slots().any(|held| *held == slot);
        let batch = expect_as_seen(view, &old, batch).delete(old);
        if later_edit || from_the_fold {
            return batch;
        }
        expect_as_seen(view, &edit, batch).put(value_draft(decl, &as_it_reads(decl, slot, &row)))
    });
    let left_pins = keys.retired().flat_map(|decl| {
        let of_key = [PIN_PREFIX, decl.name.as_str().as_bytes(), &[0]].concat();
        view.scan(&TABLE_VALUE, &of_key)
            .into_iter()
            .map(move |(key, row)| (decl, RowKey::new(TABLE_VALUE, key), row))
    });
    left_pins.fold(batch, |batch, (decl, old, row)| {
        let Some(slot) = pin_of_row_key(&old) else {
            return batch;
        };
        let edit = pin_row_key(decl, &slot.place);
        let later_edit = view
            .get(&edit)
            .is_some_and(|edit| edit.stamp.when >= row.stamp.when);
        let from_the_fold = rooted && part.pins().any(|held| *held == slot);
        let batch = expect_as_seen(view, &old, batch).delete(old);
        if later_edit || from_the_fold {
            return batch;
        }
        expect_as_seen(view, &edit, batch).put(pin_draft(decl, &as_it_reads(decl, slot, &row)))
    })
}

/// The body of a stored value, or one that says it cannot be read.
fn as_it_reads(decl: &KeyDecl, slot: SlotId, row: &Row) -> ValueRow {
    let unreadable = ValueRow {
        key: decl.name.clone(),
        place: slot.place,
        value: RowValue::Unreadable,
        standing: SlotStanding::Unreadable,
    };
    row.read::<ValueRow>()
        .filter(|body| body.key == slot.key && body.place == slot.place)
        .unwrap_or(unreadable)
}
