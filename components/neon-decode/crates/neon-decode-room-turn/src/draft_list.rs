// SPDX-License-Identifier: Apache-2.0
//! Dynamic session draft-list shortlist.
//!
//! The drafter may only emit token ids from this list; the target verifier
//! always scores the full vocabulary. The list is the implicit leading
//! frequent prefix `0..49_152` plus a runtime set of rare ids
//! (`>= 49_152`) actually committed in this session (handles, tool names,
//! symbols). Frequent ids are never stored, so membership for them is O(1)
//! and iteration is lazy with no allocation.

use std::collections::BTreeSet;

/// Number of leading frequent token ids (`0..FREQUENT_COUNT`).
pub const FREQUENT_COUNT: u32 = 49_152;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftList {
    rare: BTreeSet<u32>,
}

impl DraftList {
    pub fn new(ids: &[u32]) -> Self {
        let mut this = Self::default();
        this.extend(ids);
        this
    }

    /// Add committed session ids. Duplicates and frequent ids are no-ops.
    pub fn extend(&mut self, ids: &[u32]) {
        self.rare
            .extend(ids.iter().copied().filter(|&id| id >= FREQUENT_COUNT));
    }

    /// True iff `id` is in the frequent prefix or committed as rare.
    pub fn contains(&self, id: u32) -> bool {
        id < FREQUENT_COUNT || self.rare.contains(&id)
    }

    /// Ascending, lazy and allocation-free.
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        (0..FREQUENT_COUNT).chain(self.rare.iter().copied())
    }

    /// The committed rare ids, in ascending order.
    pub fn rare(&self) -> &BTreeSet<u32> {
        &self.rare
    }
}
