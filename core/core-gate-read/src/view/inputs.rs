//! What an input-only run reads of Memory: the rows it was given at its launch, and no other.
//!
//! The run sight ([`super::run_sight`]) bounds how far the readers of a run reach. A run of this kind has no reach of
//! its own at all: a row of Memory is served only where EVERY such run on the act's way was given the row it is about.
//! This can only narrow, and it stands on every act of the run and of the runs under it. A row of a pack's own plain
//! table is that pack's working state, not Memory's content: it is not asked here.

use super::MEMORY;
use core_rows::store::{Row, RowKey, View};
use core_store::Snapshot;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The rows each input-only run on an act's way was given. Empty: there is no such run, and nothing is asked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputsOnly(BTreeSet<BTreeSet<RowKey>>);

impl InputsOnly {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// One more input-only run on the way, with the rows it was given.
    pub fn given(mut self, rows: impl IntoIterator<Item = RowKey>) -> InputsOnly {
        self.0.insert(rows.into_iter().collect());
        self
    }

    /// The runs of both ways: neither sheds a bound of the other.
    pub fn meet(mut self, other: &InputsOnly) -> InputsOnly {
        self.0.extend(other.0.iter().cloned());
        self
    }

    /// True when every such run was given the row at `row`.
    pub(crate) fn names(&self, row: &RowKey) -> bool {
        self.0.iter().all(|given| given.contains(row))
    }

    /// True when the row at `key` may be served: it is no row of Memory's, or every such run was given the row it is
    /// about. A side row, a part of a document and an index entry are about the row they name.
    /// A row newly staged by this act could not have appeared in its launch inputs.
    pub(super) fn admits(&self, key: &RowKey, row: &Row, staged_over: Option<&Snapshot>) -> bool {
        if self.is_empty() || !key.table.is_under(&MEMORY) {
            return true;
        }
        let named = core_memory::index::entry_of(key, row).map(|of| of.row);
        let about = core_memory::holders::row_named_by(named.as_ref().unwrap_or(key));
        staged_over.is_some_and(|base| base.get(&about).is_none()) || self.names(&about)
    }
}
