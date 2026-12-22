//! Need G48, the second reading of the layout (four MED lines, one root): a layout operation's row is a row of its
//! entity's document by its key, and it is one by its BODY too, wherever a document row is recognised so
//! (`keys::entity_of_document_row`): the scoped read of one row, its level, the index entry of its entity, and the
//! entry owed when a sealed row goes.

use super::body_moves::{Vault, id, whole};
use core_memory::*;
use core_rows::memory::{Query};
use core_rows::scope::{Moment, Window, level};
use core_rows::store::{RowKey};
use core_scope::{ScopeValue, Sight};

/// A reader who joined at moment 15: given what was written from then on, and nothing before.
fn late() -> ScopeValue {
    ScopeValue { reader: id("late"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window { from: Some(Moment(15)), until: None }, floor: level::RESTRICTED }] }
}

fn found(v: &Vault, scope: &ScopeValue, word: &str) -> Vec<RowKey> {
    plain_search(&v.view(), scope, &Query { words: Some(word.into()), limit: 5, ..Query::default() }).into_iter().map(|f| f.hit.row).collect()
}
