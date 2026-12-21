//! The in-memory maps are sorted by Rust keys, not by canonical MessagePack.
//! Select the next page by repeated partitioning, storing only borrowed entries.

use super::{Image, MarkerKey, Name, RowKey};
use std::cmp::Ordering;
use std::io::Result;

const PAGE: usize = 16_384;

type Entry<'a, K, V> = (&'a K, &'a V);

impl Image<'_> {
    pub(super) fn ordered<'a, K: 'a, V: 'a, I>(
        &mut self,
        count: usize,
        entries: impl Fn() -> I,
        cmp: fn(&K, &K) -> Ordering,
        put: fn(&mut Self, &K, &V) -> Result<()>,
    ) -> Result<()>
    where
        I: Iterator<Item = Entry<'a, K, V>>,
    {
        self.map(count)?;
        if self.out.is_none() {
            for (key, value) in entries() {
                put(self, key, value)?;
            }
            return Ok(());
        }
        let mut page = Vec::with_capacity(count.min(2 * PAGE));
        let mut after = None;
        for _ in (0..count).step_by(PAGE) {
            select(&mut page, entries(), after, cmp);
            after = page.last().map(|entry| entry.0);
            for &(key, value) in &page {
                put(self, key, value)?;
            }
        }
        Ok(())
    }
}

fn select<'a, K, V>(
    page: &mut Vec<Entry<'a, K, V>>,
    entries: impl Iterator<Item = Entry<'a, K, V>>,
    after: Option<&K>,
    cmp: fn(&K, &K) -> Ordering,
) {
    let order = |a: &Entry<K, V>, b: &Entry<K, V>| cmp(a.0, b.0);
    page.clear();
    for entry in entries {
        if after.is_some_and(|last| !cmp(entry.0, last).is_gt()) {
            continue;
        }
        page.push(entry);
        if page.len() == 2 * PAGE {
            page.select_nth_unstable_by(PAGE, order);
            page.truncate(PAGE);
        }
    }
    page.sort_unstable_by(order);
    page.truncate(PAGE);
}

// For each one of string, binary and array, the header's byte order is length
// order, then the contents break ties. Unsigned bytes also encode in value order.
pub(super) fn name(a: &Name, b: &Name) -> Ordering {
    (a.as_str().len(), a.as_str()).cmp(&(b.as_str().len(), b.as_str()))
}

pub(super) fn bytes(a: &[u8], b: &[u8]) -> Ordering {
    (a.len(), a).cmp(&(b.len(), b))
}

pub(super) fn row(a: &RowKey, b: &RowKey) -> Ordering {
    bytes(&a.key, &b.key).then_with(|| name(&a.table, &b.table))
}

pub(super) fn marker(a: &MarkerKey, b: &MarkerKey) -> Ordering {
    name(&a.0, &b.0).then_with(|| bytes(&a.1, &b.1))
}
