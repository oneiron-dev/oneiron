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

/// Session draft-list: frequent prefix plus committed rare ids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftList {
    rare: BTreeSet<u32>,
}

impl DraftList {
    /// Build a list seeded with `ids`: ids `< FREQUENT_COUNT` are already
    /// in the frequent prefix (no-op); ids `>= FREQUENT_COUNT` enter `rare`.
    pub fn new(ids: &[u32]) -> Self {
        let mut this = Self::default();
        this.extend(ids);
        this
    }

    /// Add committed session ids. Duplicates and frequent ids are no-ops.
    pub fn extend(&mut self, ids: &[u32]) {
        for &id in ids {
            if id >= FREQUENT_COUNT {
                self.rare.insert(id);
            }
        }
    }

    /// True iff `id` is in the frequent prefix or committed as rare.
    pub fn contains(&self, id: u32) -> bool {
        id < FREQUENT_COUNT || self.rare.contains(&id)
    }

    /// Iterate every shortlisted id in ascending order: the frequent
    /// prefix `0..49_152`, then `rare` in ascending order (no overlap,
    /// since `rare` only holds ids `>= 49_152`). Lazy, allocates nothing.
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        (0..FREQUENT_COUNT).chain(self.rare.iter().copied())
    }

    /// The committed rare ids, in ascending order.
    pub fn rare(&self) -> &BTreeSet<u32> {
        &self.rare
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_list_is_frequent_prefix_only() {
        let list = DraftList::new(&[]);
        assert!(list.contains(0));
        assert!(list.contains(FREQUENT_COUNT - 1));
        assert!(!list.contains(FREQUENT_COUNT));
        assert!(!list.contains(FREQUENT_COUNT + 1));
        assert!(!list.contains(u32::MAX));
        assert!(list.rare().is_empty());
        assert_eq!(list.ids().count(), FREQUENT_COUNT as usize);
        assert_eq!(list.ids().next(), Some(0));
        assert_eq!(
            list.ids().nth((FREQUENT_COUNT - 1) as usize),
            Some(FREQUENT_COUNT - 1)
        );
        assert_eq!(list.ids().last(), Some(FREQUENT_COUNT - 1));
    }

    #[test]
    fn boundary_49151_frequent_49152_rare() {
        let list = DraftList::new(&[49_151, 49_152]);
        assert!(list.contains(49_151));
        assert!(list.contains(49_152));
        assert!(!list.contains(49_153));
        assert_eq!(list.rare().len(), 1);
        assert!(list.rare().contains(&49_152));
        // Frequent boundary id is not duplicated into `rare`.
        assert!(!list.rare().contains(&49_151));
    }

    #[test]
    fn new_seeds_rare_and_deduplicates() {
        let list = DraftList::new(&[0, 123, 49_152, 70_000, 70_000, 49_152]);
        let expected: BTreeSet<u32> = [49_152, 70_000].into_iter().collect();
        assert_eq!(list.rare(), &expected);
        assert!(list.contains(70_000));
        assert!(!list.contains(70_001));
    }

    #[test]
    fn extend_adds_rare_keeps_frequent_implicit() {
        let mut list = DraftList::new(&[60_000]);
        list.extend(&[5, 49_153, 60_000, 5, u32::MAX]);
        let rare: Vec<u32> = list.rare().iter().copied().collect();
        assert_eq!(rare, vec![49_153, 60_000, u32::MAX]);
        assert!(list.contains(5));
        assert!(list.contains(u32::MAX));
        assert!(!list.contains(49_154));
    }

    #[test]
    fn ids_are_ascending_frequent_then_rare() {
        let list = DraftList::new(&[70_000, 49_152, 55_000]);
        let all: Vec<u32> = list.ids().collect();
        assert_eq!(all.len(), FREQUENT_COUNT as usize + 3);
        assert!(all.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(all[0], 0);
        assert_eq!(all[(FREQUENT_COUNT - 1) as usize], FREQUENT_COUNT - 1);
        assert_eq!(all[FREQUENT_COUNT as usize], 49_152);
        assert_eq!(all[FREQUENT_COUNT as usize + 1], 55_000);
        assert_eq!(all[FREQUENT_COUNT as usize + 2], 70_000);
    }

    #[test]
    fn ids_iterator_is_lazy_and_repeatable() {
        let list = DraftList::new(&[99_999]);
        // Taking a prefix must not need the whole list; a second call
        // starts a fresh iterator over the same list.
        let head: Vec<u32> = list.ids().take(4).collect();
        assert_eq!(head, vec![0, 1, 2, 3]);
        assert_eq!(list.ids().take(4).collect::<Vec<_>>(), head);
    }

    #[test]
    fn extend_empty_is_noop_and_equality_works() {
        let mut a = DraftList::new(&[50_000, 1]);
        let b = DraftList::new(&[1, 50_000]);
        assert_eq!(a, b);
        a.extend(&[]);
        a.extend(&[2, 3]);
        assert_eq!(a, b);
        a.extend(&[50_001]);
        assert_ne!(a, b);
        assert_eq!(a.clone(), a);
    }
}
