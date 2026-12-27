// SPDX-License-Identifier: Apache-2.0
//! The opened-page cache: a bounded LRU of opened 16384-byte text pages of packed segments, one per vault and
//! shared by its generations, keyed by (segment, relative page). O(1) a lookup, an insertion and an eviction.
//!
//! An opened page is plain text. Its buffer is wiped (volatile zeroing) when the last holder lets it go: on
//! eviction, when its segment drops (the segment purges its pages, layout of answer 26 section 2: the cache
//! is cleared on detach), on `close_pages()`, and when the cache drops. A lookup holds at most one page of a
//! segment while it reads it.

use super::{api::LookupStats, format::PAGE_SIZE, segment::Segment, IndexError};
use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hasher},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, MutexGuard,
    },
};

/// Overwrites `bytes` with zeros in a way the compiler may not remove.
pub(crate) fn wipe(bytes: &mut [u8]) {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: `bytes` is a live, exclusively borrowed buffer of `bytes.len()` bytes.
    unsafe {
        libc::explicit_bzero(bytes.as_mut_ptr().cast(), bytes.len());
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    for byte in bytes.iter_mut() {
        // SAFETY: `byte` is a valid, aligned, exclusive reference.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    std::sync::atomic::compiler_fence(Ordering::SeqCst);
}

#[derive(Default)]
struct Counters {
    opens: AtomicU64,
    hits: AtomicU64,
    evictions: AtomicU64,
    wiped_pages: AtomicU64,
}

/// One opened page. Dropping the last holder wipes it.
pub struct OpenedPage {
    bytes: Box<[u8; PAGE_SIZE]>,
    counters: Arc<Counters>,
}

impl OpenedPage {
    pub fn bytes(&self) -> &[u8; PAGE_SIZE] {
        &self.bytes
    }
}

impl Drop for OpenedPage {
    fn drop(&mut self) {
        wipe(&mut self.bytes[..]);
        self.counters.wiped_pages.fetch_add(1, Ordering::Relaxed);
    }
}

/// The work of a cache since it was made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    /// Pages opened (cache misses).
    pub opens: u64,
    /// Lookups served from the cache.
    pub hits: u64,
    /// Pages pushed out by the capacity.
    pub evictions: u64,
    /// Opened page buffers wiped (evicted, purged, closed, or dropped by their last holder).
    pub wiped_pages: u64,
    pub held_pages: usize,
    pub capacity_pages: usize,
}

type PageKey = (u64, u32);

/// A multiplicative hash of the cache key (the default SipHash costs more than the lookup it serves).
#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(5) ^ x).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    fn write_u32(&mut self, x: u32) {
        self.write_u64(u64::from(x));
    }
}

const NONE: u32 = u32::MAX;

struct Slot {
    key: PageKey,
    page: Arc<OpenedPage>,
    prev: u32,
    next: u32,
}

/// The LRU list: `head` is the most recently used slot.
struct Lru {
    slots: Vec<Slot>,
    index: HashMap<PageKey, u32, BuildHasherDefault<KeyHasher>>,
    head: u32,
    tail: u32,
    capacity: usize,
}

impl Lru {
    fn unlink(&mut self, s: u32) {
        let (prev, next) = (self.slots[s as usize].prev, self.slots[s as usize].next);
        if prev == NONE { self.head = next } else { self.slots[prev as usize].next = next }
        if next == NONE { self.tail = prev } else { self.slots[next as usize].prev = prev }
    }

    fn push_front(&mut self, s: u32) {
        self.slots[s as usize].prev = NONE;
        self.slots[s as usize].next = self.head;
        if self.head != NONE {
            self.slots[self.head as usize].prev = s;
        }
        self.head = s;
        if self.tail == NONE {
            self.tail = s;
        }
    }

    /// Removes slot `s` and gives back its page. The last slot moves into its place and keeps its position in
    /// the LRU order.
    fn remove(&mut self, s: u32) -> Arc<OpenedPage> {
        self.unlink(s);
        self.index.remove(&self.slots[s as usize].key);
        let last = self.slots.len() as u32 - 1;
        if s != last {
            self.slots.swap(s as usize, last as usize);
            let (prev, next, key) = {
                let moved = &self.slots[s as usize];
                (moved.prev, moved.next, moved.key)
            };
            if prev == NONE { self.head = s } else { self.slots[prev as usize].next = s }
            if next == NONE { self.tail = s } else { self.slots[next as usize].prev = s }
            self.index.insert(key, s);
        }
        self.slots.pop().expect("a slot").page
    }
}

pub struct PageCache {
    lru: Mutex<Lru>,
    counters: Arc<Counters>,
}

impl std::fmt::Debug for PageCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageCache").field("stats", &self.stats()).finish()
    }
}

impl PageCache {
    /// 4096 pages = 64 MiB (layout of answer 26 section 2; 1024 = 16 MiB for a small machine).
    pub const DEFAULT_PAGES: usize = 4096;

    /// A cache of `capacity_pages` opened pages; 0 is taken as 1.
    pub fn new(capacity_pages: usize) -> Arc<Self> {
        Arc::new(Self {
            lru: Mutex::new(Lru {
                slots: Vec::new(),
                index: HashMap::default(),
                head: NONE,
                tail: NONE,
                capacity: capacity_pages.max(1),
            }),
            counters: Arc::new(Counters::default()),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Lru> {
        self.lru.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn capacity_pages(&self) -> usize {
        self.lock().capacity
    }

    /// Sets the capacity (0 is taken as 1) and evicts, with wiping, down to it.
    pub fn set_capacity_pages(&self, pages: usize) {
        let mut evicted = Vec::new();
        {
            let mut lru = self.lock();
            lru.capacity = pages.max(1);
            while lru.slots.len() > lru.capacity {
                let tail = lru.tail;
                evicted.push(lru.remove(tail));
                self.counters.evictions.fetch_add(1, Ordering::Relaxed);
            }
        }
        drop(evicted);
    }

    pub fn stats(&self) -> CacheStats {
        let lru = self.lock();
        CacheStats {
            opens: self.counters.opens.load(Ordering::Relaxed),
            hits: self.counters.hits.load(Ordering::Relaxed),
            evictions: self.counters.evictions.load(Ordering::Relaxed),
            wiped_pages: self.counters.wiped_pages.load(Ordering::Relaxed),
            held_pages: lru.slots.len(),
            capacity_pages: lru.capacity,
        }
    }

    /// Wipes and drops every opened page; the next reads open their pages again.
    pub fn close_pages(&self) {
        let slots = {
            let mut lru = self.lock();
            lru.index.clear();
            lru.head = NONE;
            lru.tail = NONE;
            std::mem::take(&mut lru.slots)
        };
        drop(slots);
    }

    /// Wipes and drops every opened page of one segment (its Drop calls this).
    pub(crate) fn purge_segment(&self, segment_id: u64) {
        let mut purged = Vec::new();
        {
            let mut lru = self.lock();
            let mut s = 0;
            while s < lru.slots.len() {
                if lru.slots[s].key.0 == segment_id {
                    purged.push(lru.remove(s as u32));
                } else {
                    s += 1;
                }
            }
        }
        drop(purged);
    }

    /// Opened page `k` of the packed segment `segment` (a live page below `n_pages`), from the cache or opened
    /// now and kept. A page that does not open, or whose XXH64 does not match `page_tab`, is `Corrupt`.
    pub(crate) fn page(self: &Arc<Self>, segment: &Segment, k: u32, stats: &mut LookupStats)
        -> Result<Arc<OpenedPage>, IndexError> {
        let key = (segment.unique_id(), k);
        {
            let mut lru = self.lock();
            // Repeated turn windows often use the most recently opened page. Under
            // the same lock it is already in position and needs no hash lookup.
            let head = lru.head;
            let slot = if head != NONE && lru.slots[head as usize].key == key {
                Some(head)
            } else {
                lru.index.get(&key).copied()
            };
            if let Some(s) = slot {
                if head != s {
                    lru.unlink(s);
                    lru.push_front(s);
                }
                self.counters.hits.fetch_add(1, Ordering::Relaxed);
                stats.page_hits += 1;
                return Ok(lru.slots[s as usize].page.clone());
            }
        }
        let mut opened = OpenedPage { bytes: Box::new([0u8; PAGE_SIZE]), counters: self.counters.clone() };
        self.counters.opens.fetch_add(1, Ordering::Relaxed);
        stats.page_opens += 1;
        segment.open_packed_page(k, &mut opened.bytes)?;
        segment.bind_cache(self);
        let page = Arc::new(opened);
        let mut evicted = None;
        let mut lru = self.lock();
        if let Some(&s) = lru.index.get(&key) {
            // Another reader opened it meanwhile: keep theirs, ours is wiped when it drops here.
            return Ok(lru.slots[s as usize].page.clone());
        }
        if lru.slots.len() >= lru.capacity {
            let tail = lru.tail;
            evicted = Some(lru.remove(tail));
            self.counters.evictions.fetch_add(1, Ordering::Relaxed);
        }
        let s = lru.slots.len() as u32;
        lru.slots.push(Slot { key, page: page.clone(), prev: NONE, next: NONE });
        lru.index.insert(key, s);
        lru.push_front(s);
        drop(lru);
        drop(evicted);
        Ok(page)
    }

    /// The keys from most to least recently used (tests).
    #[cfg(test)]
    fn order(&self) -> Vec<PageKey> {
        let lru = self.lock();
        let mut out = Vec::new();
        let mut s = lru.head;
        while s != NONE {
            out.push(lru.slots[s as usize].key);
            s = lru.slots[s as usize].next;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wipe_zeroes_the_buffer() {
        let mut bytes = vec![0xA5u8; PAGE_SIZE];
        wipe(&mut bytes);
        assert!(bytes.iter().all(|&b| b == 0));
    }

    /// Pages of a real packed segment: LRU order, eviction, counters, and the wipe of every page on Drop.
    #[test]
    fn eviction_order_counters_and_wipe_on_drop() {
        use crate::index::{format::CODEC_LZ4, map::Mapping, writer::{SegmentOptions, SegmentWriter}};
        let mut writer = SegmentWriter::new(1, 0, 6 * PAGE_SIZE as u32, SegmentOptions::default()).unwrap();
        for id in 0..6u64 {
            let body: Vec<u8> = (0..PAGE_SIZE - 1).map(|i| b"cached page text "[(i + id as usize) % 17]).collect();
            writer.push_turn(id + 1, &body).unwrap();
        }
        let file = writer.build().unwrap().packed_part(CODEC_LZ4).unwrap().file;
        let segment = Segment::open(Arc::new(Mapping::from_vec(file))).unwrap();
        let cache = PageCache::new(3);
        let counters = cache.counters.clone();
        let mut stats = LookupStats::default();
        let id = segment.unique_id();
        for k in [0, 1, 2] {
            drop(cache.page(&segment, k, &mut stats).unwrap());
        }
        assert_eq!(cache.order(), vec![(id, 2), (id, 1), (id, 0)]);
        let first = cache.page(&segment, 0, &mut stats).unwrap();
        assert_eq!(first.bytes()[..6], *b"cached");
        drop(first);
        assert_eq!(cache.order(), vec![(id, 0), (id, 2), (id, 1)]);
        drop(cache.page(&segment, 3, &mut stats).unwrap());
        assert_eq!(cache.order(), vec![(id, 3), (id, 0), (id, 2)], "the least recently used page went");
        let held = cache.page(&segment, 4, &mut stats).unwrap();
        assert_eq!(cache.order(), vec![(id, 4), (id, 3), (id, 0)]);
        let s = cache.stats();
        assert_eq!((s.opens, s.hits, s.evictions, s.wiped_pages, s.held_pages), (5, 1, 2, 2, 3));
        assert_eq!((stats.page_opens, stats.page_hits), (5, 1));
        // A page a reader still holds is wiped when the reader lets it go.
        cache.close_pages();
        assert_eq!(counters.wiped_pages.load(Ordering::Relaxed), 4);
        drop(held);
        assert_eq!(counters.wiped_pages.load(Ordering::Relaxed), 5);
        for k in [0, 1] {
            drop(cache.page(&segment, k, &mut stats).unwrap());
        }
        drop(cache);
        assert_eq!(counters.wiped_pages.load(Ordering::Relaxed), 7, "Drop of the cache wipes its pages");
        drop(segment);
    }

    #[test]
    fn lru_removal_keeps_the_index_consistent() {
        let cache = PageCache::new(8);
        let counters = cache.counters.clone();
        {
            let mut lru = cache.lock();
            for k in 0..5u32 {
                let page = Arc::new(OpenedPage { bytes: Box::new([k as u8; PAGE_SIZE]), counters: counters.clone() });
                let s = lru.slots.len() as u32;
                lru.slots.push(Slot { key: (1, k), page, prev: NONE, next: NONE });
                lru.index.insert((1, k), s);
                lru.push_front(s);
            }
        }
        assert_eq!(cache.order(), vec![(1, 4), (1, 3), (1, 2), (1, 1), (1, 0)]);
        cache.purge_segment(2);
        assert_eq!(cache.stats().held_pages, 5);
        {
            let mut lru = cache.lock();
            let s = lru.index[&(1, 1)];
            drop(lru.remove(s));
            for (key, &s) in lru.index.iter() {
                assert_eq!(lru.slots[s as usize].key, *key);
                assert_eq!(lru.slots[s as usize].page.bytes()[0], key.1 as u8);
            }
        }
        assert_eq!(counters.wiped_pages.load(Ordering::Relaxed), 1);
        assert_eq!(cache.order(), vec![(1, 4), (1, 3), (1, 2), (1, 0)]);
        cache.set_capacity_pages(2);
        assert_eq!(cache.stats().held_pages, 2);
        cache.purge_segment(1);
        let stats = cache.stats();
        assert_eq!((stats.held_pages, stats.wiped_pages, stats.evictions), (0, 5, 2));
    }
}
