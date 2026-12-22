//! An entity written FROM a row of the calling pack's own plain table (need SI-ENTITY-FROM-OWN-ROW: a document
//! written from its `import.source` row), as `put_table_row_in_batch` and `put_record_in_batch` take one: the entity
//! is read only by the readers of that row, and goes with its erase.

use super::body_moves::{card_kind, id, whole};
use core_rows::scope::{Moment, ScopeValue, Sight, Window, level};
use core_rows::store::{Draft, RowKey};

fn card(name: &[u8]) -> RowKey {
    RowKey::new(card_kind().table, name.to_vec())
}
fn card_draft(key: &RowKey) -> Draft {
    Draft::of(key.clone(), card_kind().name, whole(), &"an import source".to_string())
}
/// A reader whose window opens after the card was written and before the page was.
fn late() -> ScopeValue {
    ScopeValue { reader: id("late"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window { from: Some(Moment(15)), until: None }, floor: level::RESTRICTED }] }
}
