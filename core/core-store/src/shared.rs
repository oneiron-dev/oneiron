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

/// A list of chunks holds at most this many in one group.
const GROUP: usize = 64;

/// The list of a map's or the feed's chunks, kept in groups behind `Arc` (row m3-write-cost-flat-in-a-big-store): a
/// commit copies the list of groups and the one group it changes, never every chunk pointer of a big table, so a
/// commit costs the same in a big store as in a small one. No group is empty.
pub(crate) struct Chunks<C> {
    groups: Arc<Vec<Arc<Vec<C>>>>,
    len: usize,
}

impl<C> Clone for Chunks<C> {
    fn clone(&self) -> Self {
        Chunks { groups: self.groups.clone(), len: self.len }
    }
}

impl<C> Default for Chunks<C> {
    fn default() -> Self {
        Chunks { groups: Arc::new(Vec::new()), len: 0 }
    }
}

// Searches yield a position directly. Keep it through the edit: flattening the position
// and then locating it again would walk every group before the one we found.
type Position = (usize, usize);

pub(crate) trait ChunkIndex {
    fn locate<C>(self, chunks: &Chunks<C>) -> Position;
}

impl ChunkIndex for Position {
    fn locate<C>(self, _: &Chunks<C>) -> Position {
        self
    }
}

impl ChunkIndex for usize {
    fn locate<C>(mut self, chunks: &Chunks<C>) -> Position {
        for (g, group) in chunks.groups.iter().enumerate() {
            if self < group.len() {
                return (g, self);
            }
            self -= group.len();
        }
        (chunks.groups.len(), self)
    }
}

impl<C> Chunks<C> {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, at: impl ChunkIndex) -> Option<&C> {
        let (g, i) = at.locate(self);
        self.groups.get(g).and_then(|group| group.get(i))
    }

    #[cfg(test)]
    pub fn last(&self) -> Option<&C> {
        self.groups.last().and_then(|group| group.last())
    }

    pub fn iter(&self) -> impl Iterator<Item = &C> {
        self.groups.iter().flat_map(|group| group.iter())
    }

    /// The chunks from the one at `at` on.
    pub fn iter_from(&self, at: impl ChunkIndex) -> impl Iterator<Item = &C> {
        let (g, i) = at.locate(self);
        self.groups[g..].iter().enumerate().flat_map(move |(n, group)| {
            group[if n == 0 { i } else { 0 }..].iter()
        })
    }

    fn partition(&self, before: impl Fn(&C) -> bool) -> Position {
        let g = self.groups.partition_point(|group| before(&group[group.len() - 1]));
        let i = self.groups.get(g).map_or(0, |group| group.partition_point(before));
        (g, i)
    }

    fn previous(&self, (g, i): Position) -> Option<Position> {
        if i > 0 {
            return Some((g, i - 1));
        }
        let prev = g.checked_sub(1)?;
        Some((prev, self.groups[prev].len() - 1))
    }

    fn next(&self, (g, i): Position) -> Position {
        if i + 1 < self.groups[g].len() {
            (g, i + 1)
        } else {
            (g + 1, 0)
        }
    }

    /// The place of the first chunk `before` does not hold for (`slice::partition_point`).
    pub fn partition_point(&self, before: impl Fn(&C) -> bool) -> usize {
        let (g, i) = self.partition(before);
        self.groups[..g].iter().map(|group| group.len()).sum::<usize>() + i
    }
}

impl<C: Clone> Chunks<C> {
    /// The chunk at `at` to change: the list of groups and its group are this moment's own from here on.
    pub fn make_mut(&mut self, at: impl ChunkIndex) -> &mut C {
        let (g, i) = at.locate(self);
        &mut Arc::make_mut(&mut Arc::make_mut(&mut self.groups)[g])[i]
    }

    pub fn last_mut(&mut self) -> Option<&mut C> {
        Arc::make_mut(Arc::make_mut(&mut self.groups).last_mut()?).last_mut()
    }

    pub fn push(&mut self, chunk: C) {
        let groups = Arc::make_mut(&mut self.groups);
        match groups.last_mut() {
            Some(last) if last.len() < GROUP => Arc::make_mut(last).push(chunk),
            _ => groups.push(Arc::new(vec![chunk])),
        }
        self.len += 1;
    }

    pub fn insert(&mut self, at: impl ChunkIndex, chunk: C) {
        let (g, i) = at.locate(self);
        if g == self.groups.len() {
            return self.push(chunk);
        }
        let groups = Arc::make_mut(&mut self.groups);
        let group = Arc::make_mut(&mut groups[g]);
        group.insert(i, chunk);
        if group.len() > GROUP {
            let tail = group.split_off(group.len() / 2);
            groups.insert(g + 1, Arc::new(tail));
        }
        self.len += 1;
    }

    pub fn remove(&mut self, at: impl ChunkIndex) -> C {
        let (g, i) = at.locate(self);
        let groups = Arc::make_mut(&mut self.groups);
        let group = Arc::make_mut(&mut groups[g]);
        let chunk = group.remove(i);
        if group.is_empty() {
            groups.remove(g);
        } else if group.len() < GROUP / 4 && groups.len() > 1 {
            let left = if g + 1 < groups.len() { g } else { g - 1 };
            if groups[left].len() + groups[left + 1].len() <= GROUP {
                let right = groups.remove(left + 1);
                let right = Arc::try_unwrap(right).unwrap_or_else(|shared| (*shared).clone());
                Arc::make_mut(&mut groups[left]).extend(right);
            }
        }
        self.len -= 1;
        chunk
    }

    /// Takes the first `n` chunks off the list.
    pub fn drain_front(&mut self, n: usize) -> Vec<C> {
        let mut out = Vec::with_capacity(n);
        if n == 0 {
            return out;
        }
        let groups = Arc::make_mut(&mut self.groups);
        let (mut left, mut whole) = (n, 0);
        while whole < groups.len() && groups[whole].len() <= left {
            left -= groups[whole].len();
            whole += 1;
        }
        for group in groups.drain(..whole) {
            out.extend(group.iter().cloned());
        }
        if left > 0 {
            out.extend(Arc::make_mut(&mut groups[0]).drain(..left));
        }
        self.len -= n;
        out
    }
}

impl<C> Chunks<C> {
    /// The bytes the list of chunks holds itself (row m3-an-act-is-small-in-memory): the list of groups and each group's
    /// list of chunk pointers, each with its `Arc`'s header and room, not the chunks they point to.
    pub fn list_bytes(&self) -> usize {
        let groups = ARC_HEADER + std::mem::size_of::<Vec<Arc<Vec<C>>>>() + self.groups.capacity() * std::mem::size_of::<Arc<Vec<C>>>();
        groups + self.groups.iter().map(|group| ARC_HEADER + std::mem::size_of::<Vec<C>>() + group.capacity() * std::mem::size_of::<C>()).sum::<usize>()
    }
}

impl<C: Clone> From<Vec<C>> for Chunks<C> {
    fn from(chunks: Vec<C>) -> Self {
        let len = chunks.len();
        Chunks { groups: Arc::new(chunks.chunks(GROUP).map(|group| Arc::new(group.to_vec())).collect()), len }
    }
}

impl<C> std::ops::Index<usize> for Chunks<C> {
    type Output = C;
    fn index(&self, at: usize) -> &C {
        self.get(at).expect("a chunk inside the list")
    }
}

// Editing a chunk copies pointers, not all the neighbours' keys and values.
type MapChunk<K, V> = Arc<Vec<Arc<(K, V)>>>;

/// An ordered map in sorted chunks. No chunk is empty; the chunks are in key order and do not overlap.
pub(crate) struct SharedMap<K, V> {
    chunks: Chunks<MapChunk<K, V>>,
    len: usize,
}

impl<K, V> Clone for SharedMap<K, V> {
    fn clone(&self) -> Self {
        SharedMap { chunks: self.chunks.clone(), len: self.len }
    }
}

impl<K, V> Default for SharedMap<K, V> {
    fn default() -> Self {
        SharedMap { chunks: Chunks::default(), len: 0 }
    }
}

/// The chunk to take one more entry, this moment's own, with room for that one and no more (row
/// m3-an-act-is-small-in-memory): a chunk another moment shares is copied into a vector of its length and one, not
/// copied and then doubled by the insert, so a chunk at rest holds its entries and no spare half beside them.
fn own_for_one_more<T: Clone>(chunk: &mut Arc<Vec<T>>) -> &mut Vec<T> {
    if Arc::get_mut(chunk).is_none() {
        let mut copy = Vec::with_capacity(chunk.len() + 1);
        copy.extend_from_slice(chunk);
        *chunk = Arc::new(copy);
    }
    let own = Arc::get_mut(chunk).expect("the chunk is this moment's own");
    if own.len() == own.capacity() {
        own.reserve_exact(1);
    }
    own
}

/// Last chunk whose first key is not above `key`, or the first chunk.
fn chunk_of<K: Borrow<Q>, V, Q: Ord + ?Sized>(
    chunks: &Chunks<MapChunk<K, V>>,
    key: &Q,
) -> Position {
    let end = chunks.partition(|c| c[0].0.borrow() <= key);
    chunks.previous(end).unwrap_or((0, 0))
}

/// Reuse an unshared allocation; keep a shared old entry without copying its value.
pub(crate) enum Displaced<K, V> {
    Owned(V),
    Shared(Arc<(K, V)>),
}

impl<K, V> Displaced<K, V> {
    pub fn value(&self) -> &V {
        match self {
            Self::Owned(value) => value,
            Self::Shared(entry) => &entry.1,
        }
    }
}

impl<K: Ord + Clone, V: Clone> SharedMap<K, V> {
    pub fn len(&self) -> usize {
        self.len
    }

    /// The chunk and the place in it of `key`, when the map holds it.
    fn find<Q: Ord + ?Sized>(&self, key: &Q) -> Option<(Position, usize)>
    where
        K: Borrow<Q>,
    {
        if self.chunks.is_empty() {
            return None;
        }
        let c = chunk_of(&self.chunks, key);
        let pos = self.chunks.get(c)?.binary_search_by(|entry| entry.0.borrow().cmp(key));
        pos.ok().map(|i| (c, i))
    }

    pub fn get<Q: Ord + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        let (c, i) = self.find(key)?;
        Some(&self.chunks.get(c)?[i].1)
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
        Some(self.value_mut(c, i))
    }

    fn value_mut(&mut self, c: Position, i: usize) -> &mut V {
        let entries = Arc::make_mut(self.chunks.make_mut(c));
        &mut Arc::make_mut(&mut entries[i]).1
    }

    /// The value at `key`, put there by `make` when the map has none.
    pub fn get_or_insert_with(&mut self, key: K, make: impl FnOnce() -> V) -> &mut V {
        if !self.contains_key(&key) {
            self.insert(key.clone(), make());
        }
        self.get_mut(&key).expect("the key was just put")
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<Displaced<K, V>> {
        if self.chunks.is_empty() {
            self.chunks.push(Arc::new(vec![Arc::new((key, value))]));
            self.len = 1;
            return None;
        }
        let c = chunk_of(&self.chunks, &key);
        let entries = self.chunks.get(c).expect("nonempty map");
        let at = match entries.binary_search_by(|entry| entry.0.cmp(&key)) {
            Ok(i) => {
                let entries = Arc::make_mut(self.chunks.make_mut(c));
                let entry = &mut entries[i];
                if let Some(own) = Arc::get_mut(entry) {
                    return Some(Displaced::Owned(std::mem::replace(&mut own.1, value)));
                }
                let old = std::mem::replace(entry, Arc::new((key, value)));
                return Some(Displaced::Shared(old));
            }
            Err(i) => i,
        };
        let next = self.chunks.next(c);
        let last = self.chunks.get(next).is_none();
        let chunk = own_for_one_more(self.chunks.make_mut(c));
        chunk.insert(at, Arc::new((key, value)));
        self.len += 1;
        if chunk.len() > MOST {
            // Keys that only grow (a put after the last key) leave the full chunk full.
            let split = if last && at + 1 == chunk.len() { MOST } else { chunk.len() / 2 };
            let tail = chunk.split_off(split);
            chunk.shrink_to_fit();
            self.chunks.insert(next, Arc::new(tail));
        }
        None
    }

    pub fn remove<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let (c, i) = self.find(key)?;
        let chunk = Arc::make_mut(self.chunks.make_mut(c));
        let (_, value) = Arc::unwrap_or_clone(chunk.remove(i));
        let left_in_chunk = chunk.len();
        self.len -= 1;
        if left_in_chunk == 0 {
            self.chunks.remove(c);
        } else if left_in_chunk < FEWEST && self.chunks.len() > 1 {
            self.join_neighbour(c);
        }
        Some(value)
    }

    fn join_neighbour(&mut self, c: Position) {
        let next = self.chunks.next(c);
        let (left, right) = if self.chunks.get(next).is_some() {
            (c, next)
        } else {
            (self.chunks.previous(c).expect("another chunk"), c)
        };
        let a = self.chunks.get(left).expect("left neighbour");
        let b = self.chunks.get(right).expect("right neighbour");
        if a.len() + b.len() <= MOST {
            // Join before removing: removal can merge groups and invalidate both positions.
            let tail = b.clone();
            let joined = Arc::make_mut(self.chunks.make_mut(left));
            joined.extend_from_slice(&tail);
            joined.shrink_to_fit();
            self.chunks.remove(right);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.chunks.iter().flat_map(|c| c.iter().map(|entry| (&entry.0, &entry.1)))
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.iter().map(|(_, v)| v)
    }

    /// The entries from the first key not below `start`, in key order (`BTreeMap::range(start..)`).
    pub fn range_from<Q: Ord + ?Sized>(&self, start: &Q) -> impl Iterator<Item = (&K, &V)>
    where
        K: Borrow<Q>,
    {
        let c = chunk_of(&self.chunks, start);
        let skip = self.chunks.get(c).map_or(0, |chunk| {
            chunk.partition_point(|entry| entry.0.borrow() < start)
        });
        self.chunks.iter_from(c).enumerate().flat_map(move |(n, chunk)| {
            let first = if n == 0 { skip } else { 0 };
            chunk[first..].iter().map(|entry| (&entry.0, &entry.1))
        })
    }
}

/// What a map, a table map or a list holds in memory (row m3-an-act-is-small-in-memory): its entries, the bytes they
/// take (each entry's own size in its chunk, what `heap` says it holds beside, the chunks' headers and their list), and
/// of those bytes the capacity its chunks hold beyond their entries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Held {
    pub entries: u64,
    pub bytes: u64,
    pub spare: u64,
}

/// The header of an `Arc` beside its value (two counts).
const ARC_HEADER: usize = 16;

fn held_chunks<T>(chunks: &Chunks<Arc<Vec<T>>>, heap: impl Fn(&T) -> usize) -> Held {
    let size = std::mem::size_of::<T>();
    let mut held = Held { entries: 0, bytes: chunks.list_bytes() as u64, spare: 0 };
    for chunk in chunks.iter() {
        held.entries += chunk.len() as u64;
        held.bytes += (ARC_HEADER + std::mem::size_of::<Vec<T>>() + chunk.capacity() * size) as u64;
        held.spare += ((chunk.capacity() - chunk.len()) * size) as u64;
        held.bytes += chunk.iter().map(&heap).sum::<usize>() as u64;
    }
    held
}

impl<K, V> SharedMap<K, V> {
    /// What this map holds ([`Held`]); `heap` names the bytes an entry holds outside its chunk.
    pub fn held(&self, heap: impl Fn(&K, &V) -> usize) -> Held {
        held_chunks(&self.chunks, |entry| {
            ARC_HEADER + std::mem::size_of::<(K, V)>() + heap(&entry.0, &entry.1)
        })
    }
}

impl<K: Ord + Clone, V: Clone> From<BTreeMap<K, V>> for SharedMap<K, V> {
    fn from(map: BTreeMap<K, V>) -> Self {
        let len = map.len();
        let mut chunks = Vec::with_capacity(len.div_ceil(FILL));
        let mut chunk = Vec::with_capacity(FILL);
        for entry in map {
            chunk.push(Arc::new(entry));
            if chunk.len() == FILL {
                chunks.push(Arc::new(std::mem::replace(&mut chunk, Vec::with_capacity(FILL))));
            }
        }
        if !chunk.is_empty() {
            chunks.push(Arc::new(chunk));
        }
        SharedMap { chunks: Chunks::from(chunks), len }
    }
}

/// Written as the `BTreeMap` of the same entries is: an image keeps its bytes.
impl<K: Serialize, V: Serialize> Serialize for SharedMap<K, V> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(self.len))?;
        for entry in self.chunks.iter().flat_map(|c| c.iter()) {
            map.serialize_entry(&entry.0, &entry.1)?;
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
    #[cfg(test)]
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
        // All keys in this map belong to the same table. Compare only the remaining bytes.
        let map = self.table(key.table.as_str())?;
        let chunks = &map.chunks;
        let end = chunks.partition(|c| c[0].0.key <= key.key);
        let chunk = chunks.get(chunks.previous(end)?)?;
        let at = chunk.binary_search_by(|entry| entry.0.key.cmp(&key.key)).ok()?;
        Some(&chunk[at].1)
    }

    pub fn contains_key(&self, key: &RowKey) -> bool {
        self.get(key).is_some()
    }

    /// The value at `key` to change in place.
    pub fn get_mut(&mut self, key: &RowKey) -> Option<&mut V> {
        let at = self.table_at(key.table.as_str()).ok()?;
        self.tables[at].1.contains_key(key).then_some(())?;
        Arc::make_mut(&mut self.tables)[at].1.get_mut(key)
    }

    pub fn insert(&mut self, key: RowKey, value: V) -> Option<Displaced<RowKey, V>> {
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

impl<V> TableMap<V> {
    /// What each table holds ([`Held`]), by table name.
    pub fn held_by_table(&self, heap: impl Fn(&RowKey, &V) -> usize) -> Vec<(&str, Held)> {
        self.tables.iter().map(|(name, map)| (&**name, map.held(&heap))).collect()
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
    chunks: Chunks<Arc<Vec<T>>>,
    len: usize,
}

impl<T> Clone for SharedList<T> {
    fn clone(&self) -> Self {
        SharedList { chunks: self.chunks.clone(), len: self.len }
    }
}

impl<T> Default for SharedList<T> {
    fn default() -> Self {
        SharedList { chunks: Chunks::default(), len: 0 }
    }
}

impl<T: Clone> SharedList<T> {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn push(&mut self, item: T) {
        match self.chunks.last_mut() {
            Some(last) if last.len() < MOST => own_for_one_more(last).push(item),
            _ => self.chunks.push(Arc::new(vec![item])),
        }
        self.len += 1;
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.chunks.iter().flat_map(|c| c.iter())
    }

    /// The items after the first run of those `before` holds for (the list is ordered by it, as
    /// `slice::partition_point` asks).
    pub fn after(&self, before: impl Fn(&T) -> bool) -> impl Iterator<Item = &T> {
        let c = self.chunks.partition(|chunk| before(&chunk[chunk.len() - 1]));
        let skip = self.chunks.get(c).map_or(0, |chunk| chunk.partition_point(&before));
        self.chunks.iter_from(c).enumerate().flat_map(move |(n, chunk)| chunk[if n == 0 { skip } else { 0 }..].iter())
    }

    /// Drops the first run of items `before` holds for (ordered as for [`SharedList::after`]).
    pub fn drop_front(&mut self, before: impl Fn(&T) -> bool) {
        let whole = self.chunks.partition_point(|chunk| before(&chunk[chunk.len() - 1]));
        let part = self.chunks.get(whole).map_or(0, |chunk| chunk.partition_point(&before));
        if whole == 0 && part == 0 {
            return;
        }
        let gone: usize = self.chunks.drain_front(whole).iter().map(|chunk| chunk.len()).sum();
        if part > 0 {
            Arc::make_mut(self.chunks.make_mut(0)).drain(..part);
        }
        self.len -= gone + part;
    }
}

impl<T> SharedList<T> {
    /// What this list holds ([`Held`]).
    pub fn held(&self, heap: impl Fn(&T) -> usize) -> Held {
        held_chunks(&self.chunks, heap)
    }
}

impl<T: Clone> From<Vec<T>> for SharedList<T> {
    fn from(items: Vec<T>) -> Self {
        let len = items.len();
        let chunks: Vec<Arc<Vec<T>>> = items.chunks(MOST).map(|c| Arc::new(c.to_vec())).collect();
        SharedList { chunks: Chunks::from(chunks), len }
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
mod grouped_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// The list of chunks in groups reads as a `Vec` given the same steps (row m3-write-cost-flat-in-a-big-store), and
    /// a list kept from before a step still reads as it did.
    #[test]
    fn a_list_of_chunks_in_groups_reads_as_a_vec_and_keeps_every_moment() {
        let mut list: Chunks<u32> = Chunks::default();
        let mut model: Vec<u32> = Vec::new();
        let mut kept = Vec::new();
        let mut x: u64 = 11;
        for step in 0..30_000u32 {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let r = (x >> 33) as usize;
            match r % 7 {
                0 | 1 if !model.is_empty() => {
                    let at = r % model.len();
                    assert_eq!(list.remove(at), model.remove(at));
                }
                2 => {
                    list.push(step);
                    model.push(step);
                }
                3 if !model.is_empty() => {
                    let at = r % model.len();
                    *list.make_mut(at) = step;
                    model[at] = step;
                }
                4 if model.len() > 10 && step % 50 == 0 => {
                    let n = r % 10;
                    assert_eq!(list.drain_front(n), model.drain(..n).collect::<Vec<_>>());
                }
                _ => {
                    let at = r % (model.len() + 1);
                    list.insert(at, step);
                    model.insert(at, step);
                }
            }
            assert_eq!(list.len(), model.len());
            if step % 997 == 0 {
                kept.push((list.clone(), model.clone()));
            }
            if step % 101 == 0 {
                assert!(list.iter().eq(model.iter()));
                let from = r % (model.len() + 1);
                assert!(list.iter_from(from).eq(model[from..].iter()));
                assert!(list.groups.iter().all(|g| !g.is_empty() && g.len() <= GROUP));
                assert_eq!(list.last(), model.last());
            }
        }
        assert!(list.groups.len() > 2, "the run reached more than two groups");
        for (list, model) in kept {
            assert!(list.iter().eq(model.iter()));
        }
        let sorted: Chunks<u32> = Chunks::from((0..10_000).collect::<Vec<_>>());
        for probe in [0u32, 1, 63, 64, 4095, 4096, 9999, 10_000, 20_000] {
            assert_eq!(sorted.partition_point(|v| *v < probe), probe.min(10_000) as usize);
        }
    }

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
                assert_eq!(map.insert(key, step).map(|old| *old.value()), model.insert(key, step));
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
                assert_eq!(map.insert(key.clone(), step).map(|old| *old.value()), model.insert(key.clone(), step));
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
