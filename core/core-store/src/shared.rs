//! The maps and the list that one moment of the store shares with the moments before and after it.
//!
//! Each is kept in sorted chunks behind `Arc`: a commit copies the chunks it changes and the list
//! of chunk pointers, never every row (hole 2 of ja-ocr's first turn: every call through the Gate
//! commits, and each commit copied every row of the vault, then dropped the old copy). A reader that
//! holds a moment keeps its chunks alive; the writer's next moment makes its own copy of a chunk
//! only when it changes one.

use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Serialize, Serializer};
use crate::RowKey;
use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A chunk holds at most this many entries; a fuller one is split in two.
const MOST: usize = 64;
/// A chunk left with fewer entries than this is joined to a neighbour when both fit in one.
const FEWEST: usize = MOST / 4;
/// How full a chunk is made when a whole map is read in (an image), so that the next puts split none.
const FILL: usize = MOST * 3 / 4;

/// An ordered map in sorted chunks. No chunk is empty; the chunks are in key order and do not overlap.
pub(crate) struct SharedMap<K, V> {
    chunks: Arc<Vec<Arc<Vec<(K, V)>>>>,
    len: usize,
}

impl<K, V> Clone for SharedMap<K, V> {
    fn clone(&self) -> Self {
        SharedMap { chunks: self.chunks.clone(), len: self.len }
    }
}

impl<K, V> Default for SharedMap<K, V> {
    fn default() -> Self {
        SharedMap { chunks: Arc::new(Vec::new()), len: 0 }
    }
}

/// The chunk that holds `key` or would take it: the last whose first key is not above it, else the first.
fn chunk_of<K: Borrow<Q>, V, Q: Ord + ?Sized>(chunks: &[Arc<Vec<(K, V)>>], key: &Q) -> usize {
    chunks.partition_point(|c| c[0].0.borrow() <= key).saturating_sub(1)
}

impl<K: Ord + Clone, V: Clone> SharedMap<K, V> {
    pub fn len(&self) -> usize {
        self.len
    }

    /// The chunk and the place in it of `key`, when the map holds it.
    fn find<Q: Ord + ?Sized>(&self, key: &Q) -> Option<(usize, usize)>
    where
        K: Borrow<Q>,
    {
        if self.chunks.is_empty() {
            return None;
        }
        let c = chunk_of(&self.chunks, key);
        self.chunks[c].binary_search_by(|(k, _)| k.borrow().cmp(key)).ok().map(|i| (c, i))
    }

    pub fn get<Q: Ord + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.find(key).map(|(c, i)| &self.chunks[c][i].1)
    }

    pub fn contains_key<Q: Ord + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.find(key).is_some()
    }

    /// The value at `key` to change in place: its chunk is this moment's own from here on.
    pub fn get_mut<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
    {
        let (c, i) = self.find(key)?;
        Some(&mut Arc::make_mut(&mut Arc::make_mut(&mut self.chunks)[c])[i].1)
    }

    /// The value at `key`, put there by `make` when the map has none.
    pub fn get_or_insert_with(&mut self, key: K, make: impl FnOnce() -> V) -> &mut V {
        if !self.contains_key(&key) {
            self.insert(key.clone(), make());
        }
        self.get_mut(&key).expect("the key was just put")
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        let chunks = Arc::make_mut(&mut self.chunks);
        if chunks.is_empty() {
            chunks.push(Arc::new(vec![(key, value)]));
            self.len = 1;
            return None;
        }
        let c = chunk_of(chunks, &key);
        let last = c + 1 == chunks.len();
        let chunk = Arc::make_mut(&mut chunks[c]);
        let at = match chunk.binary_search_by(|(k, _)| k.cmp(&key)) {
            Ok(i) => return Some(std::mem::replace(&mut chunk[i].1, value)),
            Err(i) => i,
        };
        chunk.insert(at, (key, value));
        self.len += 1;
        if chunk.len() > MOST {
            // Keys that only grow (a put after the last key) leave the full chunk full.
            let split = if last && at + 1 == chunk.len() { MOST } else { chunk.len() / 2 };
            let tail = chunk.split_off(split);
            chunks.insert(c + 1, Arc::new(tail));
        }
        None
    }

    pub fn remove<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let (c, i) = self.find(key)?;
        let chunks = Arc::make_mut(&mut self.chunks);
        let chunk = Arc::make_mut(&mut chunks[c]);
        let (_, value) = chunk.remove(i);
        self.len -= 1;
        if chunk.is_empty() {
            chunks.remove(c);
        } else if chunk.len() < FEWEST && chunks.len() > 1 {
            let left = if c + 1 < chunks.len() { c } else { c - 1 };
            if chunks[left].len() + chunks[left + 1].len() <= MOST {
                let right = chunks.remove(left + 1);
                let right = Arc::try_unwrap(right).unwrap_or_else(|shared| (*shared).clone());
                Arc::make_mut(&mut chunks[left]).extend(right);
            }
        }
        Some(value)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.chunks.iter().flat_map(|c| c.iter().map(|(k, v)| (k, v)))
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.iter().map(|(_, v)| v)
    }

    /// The entries from the first key not below `start`, in key order (`BTreeMap::range(start..)`).
    pub fn range_from<Q: Ord + ?Sized>(&self, start: &Q) -> impl Iterator<Item = (&K, &V)>
    where
        K: Borrow<Q>,
    {
        let c = if self.chunks.is_empty() { 0 } else { chunk_of(&self.chunks, start) };
        let skip = self.chunks.get(c).map_or(0, |chunk| chunk.partition_point(|(k, _)| k.borrow() < start));
        self.chunks[c..].iter().enumerate().flat_map(move |(n, chunk)| chunk[if n == 0 { skip } else { 0 }..].iter().map(|(k, v)| (k, v)))
    }
}

impl<K: Ord + Clone, V: Clone> From<BTreeMap<K, V>> for SharedMap<K, V> {
    fn from(map: BTreeMap<K, V>) -> Self {
        let len = map.len();
        let mut chunks = Vec::with_capacity(len.div_ceil(FILL));
        let mut chunk = Vec::with_capacity(FILL);
        for entry in map {
            chunk.push(entry);
            if chunk.len() == FILL {
                chunks.push(Arc::new(std::mem::replace(&mut chunk, Vec::with_capacity(FILL))));
            }
        }
        if !chunk.is_empty() {
            chunks.push(Arc::new(chunk));
        }
        SharedMap { chunks: Arc::new(chunks), len }
    }
}

/// Written as the `BTreeMap` of the same entries is: an image keeps its bytes.
impl<K: Serialize, V: Serialize> Serialize for SharedMap<K, V> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(self.len))?;
        for (k, v) in self.chunks.iter().flat_map(|c| c.iter()) {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

/// A map by row key kept as one [`SharedMap`] a table, in table order (row m3-old-vault-call-beside-a-new-one): a
/// keyed read or put in one table costs what that table holds, not what the whole vault holds, so a call that reads a
/// room's settings costs the same in a vault of 6000 turns as in a new one; a commit copies the chunk list of the
/// tables it changes only. It reads, iterates and is written as the one map of the same entries is. No table is empty.
pub(crate) struct TableMap<V> {
    tables: Arc<Vec<(Arc<str>, SharedMap<RowKey, V>)>>,
    len: usize,
}

impl<V> Clone for TableMap<V> {
    fn clone(&self) -> Self {
        TableMap { tables: self.tables.clone(), len: self.len }
    }
}

impl<V> Default for TableMap<V> {
    fn default() -> Self {
        TableMap { tables: Arc::new(Vec::new()), len: 0 }
    }
}

impl<V: Clone> TableMap<V> {
    pub fn len(&self) -> usize {
        self.len
    }

    /// The place of `table` in the list, or where it would go.
    fn table_at(&self, table: &str) -> Result<usize, usize> {
        self.tables.binary_search_by(|(name, _)| (**name).cmp(table))
    }

    fn table(&self, table: &str) -> Option<&SharedMap<RowKey, V>> {
        self.table_at(table).ok().map(|at| &self.tables[at].1)
    }

    pub fn get(&self, key: &RowKey) -> Option<&V> {
        self.table(key.table.as_str())?.get(key)
    }

    pub fn contains_key(&self, key: &RowKey) -> bool {
        self.get(key).is_some()
    }

    pub fn insert(&mut self, key: RowKey, value: V) -> Option<V> {
        let tables = Arc::make_mut(&mut self.tables);
        let at = match tables.binary_search_by(|(name, _)| (**name).cmp(key.table.as_str())) {
            Ok(at) => at,
            Err(at) => {
                tables.insert(at, (Arc::from(key.table.as_str()), SharedMap::default()));
                at
            }
        };
        let old = tables[at].1.insert(key, value);
        if old.is_none() {
            self.len += 1;
        }
        old
    }

    pub fn remove(&mut self, key: &RowKey) -> Option<V> {
        let at = self.table_at(key.table.as_str()).ok()?;
        self.tables[at].1.contains_key(key).then_some(())?;
        let tables = Arc::make_mut(&mut self.tables);
        let value = tables[at].1.remove(key);
        if tables[at].1.len() == 0 {
            tables.remove(at);
        }
        self.len -= 1;
        value
    }

    pub fn iter(&self) -> impl Iterator<Item = (&RowKey, &V)> {
        self.tables.iter().flat_map(|(_, map)| map.iter())
    }

    /// The entries from the first key not below `start`, in key order (`BTreeMap::range(start..)`).
    pub fn range_from<'a>(&'a self, start: &'a RowKey) -> impl Iterator<Item = (&'a RowKey, &'a V)> {
        let (first, rest) = match self.table_at(start.table.as_str()) {
            Ok(at) => (Some(self.tables[at].1.range_from(start)), at + 1),
            Err(at) => (None, at),
        };
        first.into_iter().flatten().chain(self.tables[rest..].iter().flat_map(|(_, map)| map.iter()))
    }
}

impl<V: Clone> From<BTreeMap<RowKey, V>> for TableMap<V> {
    fn from(map: BTreeMap<RowKey, V>) -> Self {
        let len = map.len();
        let mut tables: Vec<(Arc<str>, BTreeMap<RowKey, V>)> = Vec::new();
        for (key, value) in map {
            match tables.last_mut() {
                Some((name, rows)) if **name == *key.table.as_str() => {
                    rows.insert(key, value);
                }
                _ => tables.push((Arc::from(key.table.as_str()), BTreeMap::from([(key, value)]))),
            }
        }
        TableMap { tables: Arc::new(tables.into_iter().map(|(name, rows)| (name, SharedMap::from(rows))).collect()), len }
    }
}

/// Written as the `BTreeMap` of the same entries is: an image keeps its bytes.
impl<V: Serialize + Clone> Serialize for TableMap<V> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(self.len))?;
        for (k, v) in self.iter() {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

/// A list kept in chunks, that grows at its end and is cut at its front (the feed). No chunk is empty.
pub(crate) struct SharedList<T> {
    chunks: Arc<Vec<Arc<Vec<T>>>>,
    len: usize,
}

impl<T> Clone for SharedList<T> {
    fn clone(&self) -> Self {
        SharedList { chunks: self.chunks.clone(), len: self.len }
    }
}

impl<T> Default for SharedList<T> {
    fn default() -> Self {
        SharedList { chunks: Arc::new(Vec::new()), len: 0 }
    }
}

impl<T: Clone> SharedList<T> {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn push(&mut self, item: T) {
        let chunks = Arc::make_mut(&mut self.chunks);
        match chunks.last_mut() {
            Some(last) if last.len() < MOST => Arc::make_mut(last).push(item),
            _ => {
                let mut chunk = Vec::with_capacity(MOST);
                chunk.push(item);
                chunks.push(Arc::new(chunk));
            }
        }
        self.len += 1;
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.chunks.iter().flat_map(|c| c.iter())
    }

    /// The items after the first run of those `before` holds for (the list is ordered by it, as
    /// `slice::partition_point` asks).
    pub fn after(&self, before: impl Fn(&T) -> bool) -> impl Iterator<Item = &T> {
        let c = self.chunks.partition_point(|chunk| before(&chunk[chunk.len() - 1]));
        let skip = self.chunks.get(c).map_or(0, |chunk| chunk.partition_point(&before));
        self.chunks[c..].iter().enumerate().flat_map(move |(n, chunk)| chunk[if n == 0 { skip } else { 0 }..].iter())
    }

    /// Drops the first run of items `before` holds for (ordered as for [`SharedList::after`]).
    pub fn drop_front(&mut self, before: impl Fn(&T) -> bool) {
        let whole = self.chunks.partition_point(|chunk| before(&chunk[chunk.len() - 1]));
        let part = self.chunks.get(whole).map_or(0, |chunk| chunk.partition_point(&before));
        if whole == 0 && part == 0 {
            return;
        }
        let chunks = Arc::make_mut(&mut self.chunks);
        let gone: usize = chunks.drain(..whole).map(|chunk| chunk.len()).sum();
        if part > 0 {
            Arc::make_mut(&mut chunks[0]).drain(..part);
        }
        self.len -= gone + part;
    }
}

impl<T: Clone> From<Vec<T>> for SharedList<T> {
    fn from(items: Vec<T>) -> Self {
        let len = items.len();
        let chunks = items.chunks(MOST).map(|c| Arc::new(c.to_vec())).collect();
        SharedList { chunks: Arc::new(chunks), len }
    }
}

/// Written as the `Vec` of the same items is.
impl<T: Serialize> Serialize for SharedList<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(self.len))?;
        for item in self.chunks.iter().flat_map(|c| c.iter()) {
            seq.serialize_element(item)?;
        }
        seq.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every step of a long run of puts and deletes reads as a `BTreeMap` given the same steps, and
    /// a moment kept from before a step still reads as it did.
    #[test]
    fn a_shared_map_reads_as_a_btreemap_and_keeps_every_moment() {
        let mut map: SharedMap<u32, u32> = SharedMap::default();
        let mut model: BTreeMap<u32, u32> = BTreeMap::new();
        let mut kept: Vec<(SharedMap<u32, u32>, BTreeMap<u32, u32>)> = Vec::new();
        let mut x: u64 = 7;
        for step in 0..20_000u32 {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let key = ((x >> 33) % 3000) as u32;
            if (x >> 20) % 3 == 0 {
                assert_eq!(map.remove(&key), model.remove(&key));
            } else if step % 5 == 0 {
                *map.get_or_insert_with(key, || 0) += 1;
                *model.entry(key).or_insert(0) += 1;
            } else {
                assert_eq!(map.insert(key, step), model.insert(key, step));
            }
            if step % 997 == 0 {
                kept.push((map.clone(), model.clone()));
            }
            if step % 101 == 0 {
                assert_eq!(map.len(), model.len());
                assert!(map.chunks.iter().all(|c| !c.is_empty() && c.len() <= MOST));
                let from = key / 2;
                assert!(map.range_from(&from).map(|(k, v)| (*k, *v)).eq(model.range(from..).map(|(k, v)| (*k, *v))));
            }
        }
        // Keys that only grow fill their chunks.
        for key in 10_000..12_000 {
            map.insert(key, key);
            model.insert(key, key);
        }
        kept.push((map.clone(), model.clone()));
        for (map, model) in &kept {
            assert_eq!(map.len(), model.len());
            assert!(map.iter().map(|(k, v)| (*k, *v)).eq(model.iter().map(|(k, v)| (*k, *v))));
            assert!(model.keys().all(|k| map.get(k) == model.get(k)));
            assert!(!map.contains_key(&99_999));
            let read = SharedMap::from(model.clone());
            assert!(read.iter().eq(map.iter()));
            assert_eq!(core_rows::form::encode(map).unwrap(), core_rows::form::encode(model).unwrap());
        }
    }

    /// A map by table reads as the one `BTreeMap` given the same puts and deletes over many tables, a moment kept
    /// before a step reads as it did, and it is written with the same bytes.
    #[test]
    fn a_table_map_reads_as_a_btreemap_and_keeps_every_moment() {
        use core_base::register::Name;
        let names = [Name::new("a"), Name::new("a.b"), Name::new("ab"), Name::new("b"), Name::new("talk.turn")];
        let mut map: TableMap<u32> = TableMap::default();
        let mut model: BTreeMap<RowKey, u32> = BTreeMap::new();
        let mut kept = Vec::new();
        let mut x: u64 = 11;
        for step in 0..20_000u32 {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let table = names[((x >> 40) % names.len() as u64) as usize].clone();
            let key = RowKey::new(table.clone(), ((x >> 33) % 700).to_be_bytes()[5..].to_vec());
            if (x >> 20) % 3 == 0 {
                assert_eq!(map.remove(&key), model.remove(&key));
            } else {
                assert_eq!(map.insert(key.clone(), step), model.insert(key.clone(), step));
            }
            assert_eq!(map.get(&key), model.get(&key));
            if step % 997 == 0 {
                kept.push((map.clone(), model.clone()));
            }
            if step % 101 == 0 {
                assert_eq!(map.len(), model.len());
                let from = RowKey::new(table, key.key[..1].to_vec());
                assert!(map.range_from(&from).eq(model.range(from.clone()..)));
                let between = RowKey::new(Name::new("aa"), vec![]);
                assert!(map.range_from(&between).eq(model.range(between.clone()..)));
            }
        }
        kept.push((map.clone(), model.clone()));
        for (map, model) in &kept {
            assert_eq!(map.len(), model.len());
            assert!(map.iter().eq(model.iter()));
            assert!(model.keys().all(|k| map.get(k) == model.get(k) && map.contains_key(k)));
            assert!(TableMap::from(model.clone()).iter().eq(map.iter()));
            assert_eq!(core_rows::form::encode(map).unwrap(), core_rows::form::encode(model).unwrap());
        }
    }

    /// A list reads as a `Vec` given the same pushes and cuts, and a moment kept before a cut keeps its items.
    #[test]
    fn a_shared_list_reads_as_a_vec_and_keeps_every_moment() {
        let mut list: SharedList<u32> = SharedList::default();
        let mut model: Vec<u32> = Vec::new();
        let mut kept = Vec::new();
        for n in 0..5_000u32 {
            list.push(n / 3);
            model.push(n / 3);
            if n % 777 == 0 {
                let through = n / 5;
                kept.push((list.clone(), model.clone()));
                list.drop_front(|i| *i <= through);
                let cut = model.partition_point(|i| *i <= through);
                model.drain(..cut);
            }
            if n % 97 == 0 {
                let after = n / 4;
                let start = model.partition_point(|i| *i <= after);
                assert!(list.after(|i| *i <= after).eq(model[start..].iter()));
            }
        }
        kept.push((list.clone(), model.clone()));
        for (list, model) in &kept {
            assert_eq!(list.len(), model.len());
            assert!(list.iter().eq(model.iter()));
            assert!(SharedList::from(model.clone()).iter().eq(list.iter()));
            assert_eq!(core_rows::form::encode(list).unwrap(), core_rows::form::encode(model).unwrap());
        }
    }
}
