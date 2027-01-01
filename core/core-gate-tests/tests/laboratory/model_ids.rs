use core_base::fingerprint::Id;
use core_base::register::Name;
use core_gate::Gate;
use core_memory::index::decode_row_key;
use core_rows::store::{Row, RowKey, View};
use std::collections::BTreeMap;

pub const LONG: Name = Name::new("gate.model_long");
pub const NUMBER: Name = Name::new("gate.model_number");
pub const SHORT: Name = Name::new("gate.model_short");
pub use core_gate::kinds::WORK_MODEL_IDS as OWED;

/// The number of `id` on this machine, which names it back.
pub fn number(gate: &Gate, id: Id) -> Option<String> {
    let view = gate.store_snapshot();
    let word = Gate::model_id(&view, id)?;
    assert_eq!(Gate::resolve_model_id(&view, &word), Some(id), "{word}");
    Some(word)
}

/// The rows of the numbers on this machine.
pub fn numbers(gate: &Gate) -> BTreeMap<RowKey, Row> {
    let view = gate.store_snapshot();
    let rows = [LONG, NUMBER, SHORT].into_iter().flat_map(|table| {
        let rows = view.scan(&table, b"").into_iter();
        rows.map(move |(key, row)| (RowKey::new(table.clone(), key), row))
    });
    rows.collect()
}

/// The rows whose numbers wait for a tick of this machine.
pub fn owed(gate: &Gate) -> impl Iterator<Item = RowKey> {
    let markers = gate.store.markers(&OWED).into_iter();
    markers.map(|marker| decode_row_key(&marker.key).unwrap())
}
