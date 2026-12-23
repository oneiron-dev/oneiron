//! The choices that shaped the board before its views did: twelve Settings, each a field of a preset now.
//!
//! Their names are routes to those fields (`Declaration::retired_keys`): Setting keeps what a place says of one as an
//! edit of the preset at that place, under the authority the key always had, and here the edit in force is laid over the
//! preset. No default stands here: what nobody said is what the preset says.

use crate::forms::ScopedEdit;
use crate::{keys, kinds, presets};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::definition::{BlockId, Cut, Definition, Edit, Field, FieldValue, Size, edited};
use core_pack_api::{CoreCalls, SettingDecided};

/// The zone that is the whole view: what it holds of a key is its total.
const WHOLE: &str = "";

/// Each name, the view it is a field of, and the zone that holds it there.
static MOVED: [(Name, Name, &str); 12] = [
    (keys::BUDGET_TOTAL, kinds::TURN_VIEW, WHOLE),
    (keys::BUDGET_SECTION, kinds::TURN_VIEW, "budget.section"),
    (keys::ROWS_SECTION, kinds::TURN_VIEW, "rows.section"),
    (keys::COLLAPSE_ORDER, kinds::TURN_VIEW, "collapse_order"),
    (keys::LAYOUT_DEFAULT, kinds::TURN_VIEW, "layout.default"),
    (keys::LAYOUT_OVERRIDE, kinds::TURN_VIEW, "layout.override"),
    (
        keys::FOLD_ATTENTION_ROWS,
        kinds::TURN_VIEW,
        "fold.attention_rows",
    ),
    (keys::START_COUNT, kinds::START_VIEW, "count"),
    (keys::START_BYTES, kinds::START_VIEW, "bytes"),
    (keys::START_FIT, kinds::START_VIEW, "fit"),
    (keys::START_RANKING, kinds::START_VIEW, "ranking"),
    (keys::START_LABELS_MIN, kinds::START_VIEW, "labels_min"),
];

/// What a value of an old key says of its zone; `None`: it is no value of that key.
fn field_of(zone: &str, value: Value) -> Option<FieldValue> {
    if zone != WHOLE {
        return Some(FieldValue::Value(value));
    }
    let tokens = value.as_int()?.clamp(0, i64::from(u32::MAX));
    Some(FieldValue::Total(Size::Tokens(tokens.unsigned_abs())))
}

/// What the preset gives for the choice `key` was.
pub(crate) fn shipped_value(key: &Name) -> Value {
    let moved = MOVED.iter().find(|(moved, ..)| moved == key);
    let (_, view, zone) = moved.expect("a key that shaped the board");
    let block = presets::shipped(view).block(&BlockId::from(*zone));
    let said = |field| block.and_then(|block| block.fields.get(field));
    match (said(Field::Total), said(Field::Value)) {
        (Some(FieldValue::Total(Size::Tokens(tokens))), _) => {
            Value::Int(i64::try_from(*tokens).unwrap_or(i64::MAX))
        }
        (_, Some(FieldValue::Value(value))) => value.clone(),
        _ => panic!("the preset {view} says {key}"),
    }
}

/// What the choice `key` was is at the act's place: a place's own, or the preset's.
pub(crate) fn in_force(core: &dyn CoreCalls, key: &Name) -> Value {
    let decided = core.setting_decided(key);
    decided.map_or_else(|_| shipped_value(key), |decided| decided.value)
}

/// The preset `shipped` as the act's place has it: a version for each old name somebody set, each made of the one
/// before it and the first of `shipped`, with who set it.
pub(crate) fn scoped(
    core: &dyn CoreCalls,
    shipped: &Definition,
) -> (Vec<Definition>, Vec<ScopedEdit>) {
    let (mut versions, mut edits): (Vec<Definition>, Vec<ScopedEdit>) = Default::default();
    for (key, view, zone) in &MOVED {
        if view != &shipped.kind {
            continue;
        }
        let Ok(SettingDecided { value, by, .. }) = core.setting_decided(key) else {
            continue;
        };
        let Some(by) = by.into_iter().next() else {
            continue;
        };
        let below = versions.last().unwrap_or(shipped);
        let from = postcard::to_allocvec(&(&below.cut, &by, &value)).expect("plain data");
        let Some(value) = field_of(zone, value) else {
            continue;
        };
        let block = BlockId::from(*zone);
        let Ok(blocks) = edited(below, &[Edit::Set { block, value }]) else {
            continue;
        };
        let cut = Cut::of_parts(view, &[key.as_str().as_bytes(), &from]);
        versions.push(Definition::of_blocks(view.clone(), cut.clone(), blocks));
        let key = key.clone();
        edits.push(ScopedEdit { key, cut, by });
    }
    (versions, edits)
}
