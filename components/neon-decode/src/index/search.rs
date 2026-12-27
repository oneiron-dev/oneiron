// SPDX-License-Identifier: Apache-2.0
//! The bounded newest-first lookup of a whole anchor over one generation (layout page sections 12 and 13;
//! answer 29 point N1 and answer 28 point B4).
//!
//! Every attached file of the granted scopes is one source of occurrences, newest first: a tail by a reverse
//! Horspool scan of its stream from the end; a segment by the plans of section 13 (prefix ranges from the heads
//! and `fence[]`, the tag scan of `tag8[]`, three-way searches on the text through pages; the K-shift plan or
//! the one-probe plan) with its candidates taken best-first from one max-heap seeded from `blkmax[]`. The
//! sources are merged by one heap in the order (turn_id DESC, scope DESC, off DESC) on keys that are exact for
//! a found occurrence and upper bounds otherwise; a source is advanced only while its bound leads. The lookup
//! stops at its `max_hits`-th occurrence: no further candidate is taken and no further page is opened.

use super::{
    anchor::{guaranteed_anchor, guaranteed_positions},
    api::{AnchorHit, ExactText, IndexError, LookupStats},
    dense_text::{DenseText, SENTINEL_PAGE},
    format::{tag8, PAGE_SIZE, RULE_HYBRID, RULE_STRIDE_K, RULE_WORD_CJK, SENTINEL},
    generation::{Generation, SegmentPart, SourceRef, TailPart},
    page_cache::{OpenedPage, PageCache},
    segment::{Segment, LEVEL_FANOUT},
    tail::TailIndexMode,
};
use std::{cmp::Ordering, collections::BinaryHeap, sync::Arc};

/// Section 13.3: a guaranteed anchor past the shifts is probed alone when its range holds at most this many.
const ONE_PROBE_MAX_RANGE: u32 = 64;
/// Section 13.1: the tag scan lists at most this many blocks of entries.
const TAG_SCAN_MAX_BLOCKS: u32 = 4;
/// WORD_CJK without a guaranteed anchor probes every unit start of the cue, at most this many (best effort).
const WORD_CJK_MAX_PROBES: usize = 4096;
/// The index-only plan looks at the windows of at most this many guaranteed positions of a cue.
const MAX_PLANNED_POSITIONS: usize = 64;
/// Ranks of the heap's items at one position: with `proved_first` every node at a position is expanded before
/// any entry there is taken, and an entry its key proves is taken before one that needs the text.
const RANKS_AS_WRITTEN: Ranks = Ranks { unproved: 1, proved: 1, node: 0 };
const RANKS_PROVED_FIRST: Ranks = Ranks { unproved: 0, proved: 1, node: 2 };
/// The CPU of the 255 index-only windows of the back window's shift -1, in page opens (measured on the 1,000,000-turn vault).
const BACK_WINDOW_SCAN_OPENS: u64 = 20;
const PAGE_SHIFT: u32 = 14;
const PAGE_MASK: u64 = PAGE_SIZE as u64 - 1;

fn corrupt(why: impl Into<String>) -> IndexError {
    IndexError::Corrupt(why.into())
}

/// Why a page is read: each page open is counted under one of these (`LookupStats`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    Range,
    VerifyBeforeAnchor,
    VerifyPastDepth,
    Bytes,
}

/// The work of one segment's walk in one lookup, sorted into the lookup's counters when it ends.
#[derive(Clone, Copy, Debug, Default)]
struct WalkCounts {
    range_opens: u32,
    opens: u32,
    found: bool,
    ranges_empty: bool,
}

/// The text of one segment, page by page: from its dense file (form B), in place from the mapping (a plain
/// packed page), or opened through the cache (form A). Holds the page it opened last.
struct PageReader<'a> {
    segment: &'a Segment,
    dense: Option<&'a DenseText>,
    cache: &'a Arc<PageCache>,
    pinned: &'a mut Option<(u32, Arc<OpenedPage>)>,
    stats: &'a mut LookupStats,
    counts: &'a mut WalkCounts,
    purpose: Purpose,
    in_place: bool,
}

impl PageReader<'_> {
    fn page(&mut self, k: u32) -> Result<&[u8], IndexError> {
        if self.segment.is_hole(k) {
            return Ok(&SENTINEL_PAGE);
        }
        if let Some(dense) = self.dense {
            return Ok(dense.page(k));
        }
        if self.in_place {
            if let Some(bytes) = self.segment.page_in_place(k)? {
                self.stats.pages_read_in_place += 1;
                return Ok(bytes);
            }
        }
        if !matches!(self.pinned, Some((pinned, _)) if *pinned == k) {
            let before = self.stats.page_opens;
            let page = self.cache.page(self.segment, k, self.stats)?;
            if self.stats.page_opens != before {
                self.counts.opens += 1;
                match self.purpose {
                    Purpose::Range => self.counts.range_opens += 1,
                    Purpose::VerifyBeforeAnchor => self.stats.verify_opens_before_anchor += 1,
                    Purpose::VerifyPastDepth => self.stats.verify_opens_past_depth += 1,
                    Purpose::Bytes => self.stats.bytes_opens += 1,
                }
            }
            *self.pinned = Some((k, page));
        }
        Ok(&self.pinned.as_ref().expect("a pinned page").1.bytes()[..])
    }

    /// `key(rel)` cut to the key depth against `p[..min(|p|, D)]`: `Less` when the key is smaller, `Equal` when
    /// it starts with it, `Greater` when larger. An ended key sorts below every byte (section 5).
    fn key_cmp(&mut self, rel: u32, p: &[u8]) -> Result<Ordering, IndexError> {
        self.stats.key_compares += 1;
        let span = u64::from(self.segment.header().span);
        let mm = p.len().min(self.segment.header().key_depth as usize);
        let mut i = 0usize;
        while i < mm {
            let pos = u64::from(rel) + i as u64;
            if pos >= span {
                return Ok(Ordering::Less);
            }
            let o = (pos & PAGE_MASK) as usize;
            let n = (PAGE_SIZE - o).min(mm - i);
            let page = self.page((pos >> PAGE_SHIFT) as u32)?;
            if let Some(j) = page[o..o + n].iter().zip(&p[i..i + n]).position(|(a, b)| a != b) {
                let (b, c) = (page[o + j], p[i + j]);
                return Ok(if b == SENTINEL || b < c { Ordering::Less } else { Ordering::Greater });
            }
            i += n;
        }
        Ok(Ordering::Equal)
    }

    /// `text[rel .. rel + |p|] == p` (`p` holds no 0xFF, so a match never crosses the end of a turn).
    fn text_eq(&mut self, rel: u32, p: &[u8]) -> Result<bool, IndexError> {
        let span = u64::from(self.segment.header().span);
        let mut i = 0usize;
        while i < p.len() {
            let pos = u64::from(rel) + i as u64;
            if pos >= span {
                return Ok(false);
            }
            let o = (pos & PAGE_MASK) as usize;
            let n = (PAGE_SIZE - o).min(p.len() - i);
            if self.page((pos >> PAGE_SHIFT) as u32)?[o..o + n] != p[i..i + n] {
                return Ok(false);
            }
            i += n;
        }
        Ok(true)
    }

    /// Appends `text[from .. to)` to `out`.
    fn copy(&mut self, from: u64, to: u64, out: &mut Vec<u8>) -> Result<(), IndexError> {
        let mut pos = from;
        while pos < to {
            let o = (pos & PAGE_MASK) as usize;
            let n = (PAGE_SIZE - o).min((to - pos) as usize);
            out.extend_from_slice(&self.page((pos >> PAGE_SHIFT) as u32)?[o..o + n]);
            pos += n as u64;
        }
        Ok(())
    }
}

/// The smallest index of `lo..hi` where `pred` is false (pred true on a prefix).
fn partition(mut lo: u32, mut hi: u32, mut pred: impl FnMut(u32) -> bool) -> u32 {
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if pred(mid) { lo = mid + 1 } else { hi = mid }
    }
    lo
}

fn projection(p: &[u8], mm: usize, width: u32, fill: u8) -> u64 {
    (0..width as usize).fold(0u64, |v, i| (v << 8) | u64::from(if i < mm { p[i] } else { fill }))
}

/// Index-only bounds `[lo, hi)` holding every entry whose key starts with `p[..min(|p|, D)]` (section 13.1).
#[derive(Clone, Copy)]
struct Bounds {
    lo: u32,
    hi: u32,
    exact: bool,
    /// Two entries known to match (the first and last fenced blocks inside the range).
    known: Option<(u32, u32)>,
}

fn index_bounds(s: &Segment, p: &[u8]) -> Bounds {
    let h = s.header();
    let n = h.n_anchors;
    let mm = p.len().min(h.key_depth as usize);
    let no_zero = !p[..mm].contains(&0);
    let (mut lo, mut hi, mut known) = (0u32, n, None);
    if n == 0 {
        return Bounds { lo: 0, hi: 0, exact: true, known };
    }
    if let Some((section, width)) = s.head_width() {
        let (low, high) = (projection(p, mm, width, 0x00), projection(p, mm, width, 0xFF));
        // head_width returns only 4 or 8. Specialize both searches outside the probe loops.
        if width == 8 {
            lo = partition(0, n, |i| s.head_at_8(section, i) < low);
            hi = partition(lo, n, |i| s.head_at_8(section, i) <= high);
        } else {
            lo = partition(0, n, |i| s.head_at_4(section, i) < low);
            hi = partition(lo, n, |i| s.head_at_4(section, i) <= high);
        }
        if (mm <= width as usize && no_zero) || lo >= hi {
            return Bounds { lo, hi, exact: true, known };
        }
    }
    if s.has_fence() && h.n_blocks > 0 {
        let (mut low, mut high) = ([0x00u8; 12], [0xFFu8; 12]);
        low[..mm.min(12)].copy_from_slice(&p[..mm.min(12)]);
        high[..mm.min(12)].copy_from_slice(&p[..mm.min(12)]);
        let block = u64::from(h.block);
        let lo_blk = partition(0, h.n_blocks, |b| s.fence_at(b) < &low[..]);
        // Most probes miss the fence keys entirely. The lower bound already touched
        // the first possible match; do not binary-search the rest on a miss.
        let hi_blk = if lo_blk == h.n_blocks || s.fence_at(lo_blk) > &high[..] {
            lo_blk
        } else {
            partition(lo_blk + 1, h.n_blocks, |b| s.fence_at(b) <= &high[..])
        };
        if lo_blk > 0 {
            lo = lo.max(((u64::from(lo_blk) - 1) * block + 1).min(u64::from(n)) as u32);
        }
        hi = hi.min((u64::from(hi_blk) * block).min(u64::from(n)) as u32);
        if mm <= 12 && no_zero && hi_blk > lo_blk {
            let (first, last) = (u64::from(lo_blk) * block, u64::from(hi_blk - 1) * block);
            if first >= u64::from(lo) && last < u64::from(hi) {
                known = Some((first as u32, last as u32));
            }
        }
    }
    lo = lo.min(hi);
    Bounds { lo, hi, exact: lo >= hi, known }
}

/// What the index alone (heads, `fence[]`, `tag8[]`) tells of the range of one probe, with no text compare.
#[derive(Clone, Copy)]
struct Window {
    bounds: Bounds,
    /// The range holds at most this many entries: its exact size, the length of its tag list, or the
    /// size of its index bounds.
    most: u32,
    /// The range holds at least this many entries (the run between two fenced entries known to match).
    least: u32,
}

impl Window {
    fn is_empty(&self) -> bool {
        self.most == 0
    }
}

fn window(s: &Segment, p: &[u8]) -> Window {
    let h = s.header();
    let bounds = index_bounds(s, p);
    let size = bounds.hi - bounds.lo;
    if bounds.exact {
        return Window { bounds, most: size, least: size };
    }
    let least = bounds.known.map_or(0, |(first, last)| last - first + 1);
    let mm = p.len().min(h.key_depth as usize);
    let most = if s.has_tag8() && mm >= 8 && size <= TAG_SCAN_MAX_BLOCKS * h.block {
        let tag = tag8(&p[..8]);
        (bounds.lo..bounds.hi).filter(|&i| s.tag8_at(i) == tag).count() as u32
    } else {
        size
    };
    Window { bounds, most, least }
}

/// Max-heap item of one segment's walk: a node of the block maxima (`entry == false`) or one entry of
/// `anchors[]`. `key` is an upper bound (node) or the exact occurrence position `anchor - d` (entry); at equal
/// keys the larger `rank` comes first (`Ranks`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Candidate {
    key: u32,
    rank: u8,
    entry: bool,
    level: u8,
    index: u32,
    probe: u16,
}

#[derive(Clone, Copy, Debug, Default)]
struct Ranks {
    unproved: u8,
    proved: u8,
    node: u8,
}

/// One probe of a plan: the range `[lo, hi)` of `anchors[]` whose key starts with `P[d..]` (shift `d >= 0`), or
/// with one byte and then `P` (shift -1: the anchor sits on the byte before the cue). An entry at anchor `a` is
/// a candidate at `a - d`. `proved`: the key alone holds the whole cue, so no text is read for it.
#[derive(Clone, Copy, Debug)]
struct Probe {
    d: i32,
    lo: u32,
    hi: u32,
    proved: bool,
}

impl Probe {
    fn new(d: i32, (lo, hi): (u32, u32), m: usize, key_depth: u32) -> Self {
        let proved = d <= 0 && m + d.unsigned_abs() as usize <= key_depth as usize;
        Self { d, lo, hi, proved }
    }

    /// The candidate position of anchor `a`, when it lies at or after the start of the segment's text.
    fn position(&self, a: u32) -> Option<u32> {
        if self.d >= 0 { a.checked_sub(self.d as u32) } else { a.checked_add(self.d.unsigned_abs()) }
    }

    fn size(&self) -> u64 {
        u64::from(self.hi - self.lo)
    }
}

/// The walk of one segment in one lookup. Kept in the reader so its buffers are reused.
#[derive(Default)]
struct SegmentWalk {
    probes: Vec<Probe>,
    heap: BinaryHeap<Candidate>,
    last_position: Option<u32>,
    pinned: Option<(u32, Arc<OpenedPage>)>,
    counts: WalkCounts,
    ranks: Ranks,
}

/// The merge key: larger is learned later. `exact` marks a found occurrence; at equal places it precedes a
/// bound, which only says that nothing later can follow from its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct MergeKey {
    turn_id: u64,
    scope: u64,
    off: u64,
    exact: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct MergeItem {
    key: MergeKey,
    source: u32,
}

enum SourceFile {
    Segment(SegmentPart),
    Tail(TailPart),
}

struct Source {
    file: SourceFile,
    scope: u64,
    /// The smallest key any occurrence of this source can have.
    floor: MergeKey,
    started: bool,
    pending: Option<AnchorHit>,
    /// Tail: the start of the next window to compare, and the stream position down to which bytes are counted.
    window: Option<u64>,
    counted_from: u64,
    /// A tail walked through its derived index as a segment.
    by_tail_index: bool,
}

enum Step {
    Found(MergeKey),
    Bound(MergeKey),
    Exhausted,
}

/// Switches of the exact page-open reductions, to measure them against the plans of section 13 as written
/// (tests and benchmarks). Every setting gives the same hits in the same order; only the work differs. The
/// default has every reduction on.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReaderTuning {
    /// Plan each segment from its index first: no probe when one guaranteed position, or every shift, has an
    /// empty index-only window; the index's own answer to the one-probe question when it has one.
    pub index_only_plan: bool,
    /// Read plain packed pages (codec 0, RAW pages) in place from the mapping, not through the cache.
    pub pages_in_place: bool,
    /// At one position take an entry its key proves before one that needs the text.
    pub proved_first: bool,
    /// When to also try the back window of shifts {-1, 0, .., K-2} (`None`: never). It is kept only when its
    /// index-only estimate and then its ranges leave fewer candidates that need the text.
    pub back_window: Option<BackWindowRule>,
    /// Answer a tail through its derived index (built at attach) when the cue is at least its stride long.
    pub tail_index: TailIndexMode,
}

/// The plan of a segment leaves more than `min_unproved` candidates that need the text, and more than
/// `per_proved` times as many as the candidates its keys prove: the mark of a rare cue whose short suffix is
/// common. Then the back window is taken when its estimate is cheaper, or always with `regardless_of_cost`
/// (tests).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackWindowRule {
    pub min_unproved: u32,
    pub per_proved: u32,
    pub regardless_of_cost: bool,
}

impl Default for ReaderTuning {
    fn default() -> Self {
        Self {
            index_only_plan: true,
            pages_in_place: true,
            proved_first: true,
            back_window: Some(BackWindowRule { min_unproved: 64, per_proved: 4, regardless_of_cost: false }),
            tail_index: TailIndexMode::Attach,
        }
    }
}

impl ReaderTuning {
    /// The plans of section 13 as written and every page through the cache.
    pub const PLANS_AS_WRITTEN: Self = Self {
        index_only_plan: false,
        pages_in_place: false,
        proved_first: false,
        back_window: None,
        tail_index: TailIndexMode::Off,
    };
}

/// A reader of one generation; one per session or round. Its buffers are reused from lookup to lookup.
pub struct Reader {
    generation: Arc<Generation>,
    granted: Vec<u64>,
    sources: Vec<Source>,
    walks: Vec<SegmentWalk>,
    merge: BinaryHeap<MergeItem>,
    shifts: Vec<u32>,
    tag_list: Vec<u32>,
    positions: Vec<u32>,
    skip: Box<[u32; 256]>,
    // Repeated byte windows of one immutable turn. No text or page is retained.
    turn_cache: Option<(u64, u64, u32, u32)>, // (segment id, turn id, relative start, length)
    tuning: ReaderTuning,
}

impl std::fmt::Debug for Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader").field("generation", &self.generation).finish()
    }
}

/// The cue and its derived data for one lookup.
struct Cue<'a> {
    bytes: &'a [u8],
    guaranteed: Option<usize>,
    /// Its guaranteed positions (the first is `guaranteed`), at most `MAX_PLANNED_POSITIONS`.
    positions: &'a [u32],
}

impl Reader {
    pub fn new(generation: Arc<Generation>) -> Self {
        Self {
            generation,
            granted: Vec::new(),
            sources: Vec::new(),
            walks: Vec::new(),
            merge: BinaryHeap::new(),
            shifts: Vec::new(),
            tag_list: Vec::new(),
            positions: Vec::new(),
            skip: Box::new([0; 256]),
            turn_cache: None,
            tuning: ReaderTuning::default(),
        }
    }

    pub fn generation(&self) -> &Arc<Generation> {
        &self.generation
    }

    #[doc(hidden)]
    pub fn set_tuning(&mut self, tuning: ReaderTuning) {
        self.tuning = tuning;
    }

    #[doc(hidden)]
    pub fn tuning(&self) -> ReaderTuning {
        self.tuning
    }

    /// Whether this reader answers tails through their derived indexes (`Attach`, the default) or scans them
    /// (`Off`, the behaviour without the index). The hits are the same either way.
    pub fn set_tail_index(&mut self, mode: TailIndexMode) {
        self.tuning.tail_index = mode;
    }

    fn release(&mut self) {
        for walk in &mut self.walks {
            walk.pinned = None;
            walk.heap.clear();
        }
        self.sources.clear();
        self.merge.clear();
    }

    fn lookup(&mut self, anchor: &[u8], max_hits: usize, out: &mut Vec<AnchorHit>, stats: &mut LookupStats)
        -> Result<(), IndexError> {
        let generation = self.generation.clone();
        let granted = std::mem::take(&mut self.granted);
        for &scope in &granted {
            let Some(files) = generation.scope_files(scope) else { continue };
            if let Some(tail) = &files.tail {
                let h = tail.tail.header();
                let index = tail.tail.index().filter(|ix| self.tuning.tail_index == TailIndexMode::Attach
                    && anchor.len() >= ix.segment.header().stride as usize);
                let file = match index {
                    Some(ix) => SourceFile::Segment(SegmentPart {
                        entry: tail.entry,
                        segment: ix.segment.clone(),
                        text: Some(ix.text.clone()),
                    }),
                    None => SourceFile::Tail(tail.clone()),
                };
                self.push_source(Source {
                    file,
                    scope,
                    floor: MergeKey { turn_id: h.min_turn_id, scope, off: 0, exact: true },
                    started: false,
                    pending: None,
                    window: None,
                    counted_from: 0,
                    by_tail_index: index.is_some(),
                }, h.max_turn_id);
            }
            for part in files.segments.iter().filter(|p| p.segment.header().n_turns > 0) {
                let h = part.segment.header();
                self.push_source(Source {
                    file: SourceFile::Segment(part.clone()),
                    scope,
                    floor: MergeKey { turn_id: h.min_turn_id, scope, off: 0, exact: true },
                    started: false,
                    pending: None,
                    window: None,
                    counted_from: 0,
                    by_tail_index: false,
                }, h.max_turn_id);
            }
        }
        self.granted = granted;
        let mut positions = std::mem::take(&mut self.positions);
        positions.clear();
        positions.extend(guaranteed_positions(anchor).take(MAX_PLANNED_POSITIONS).map(|b| b as u32));
        let result = self.merge_sources(anchor, &positions, max_hits, out, stats);
        self.positions = positions;
        result?;
        for (source, walk) in self.sources.iter().zip(&self.walks) {
            if !source.started || !matches!(source.file, SourceFile::Segment(_)) {
                continue;
            }
            let c = walk.counts;
            if c.found {
                stats.range_opens_found += c.range_opens;
            } else {
                stats.range_opens_miss += c.range_opens;
            }
            if c.ranges_empty && c.opens == 0 {
                stats.segments_empty_without_pages += 1;
            }
        }
        Ok(())
    }

    fn merge_sources(&mut self, anchor: &[u8], positions: &[u32], max_hits: usize, out: &mut Vec<AnchorHit>,
        stats: &mut LookupStats) -> Result<(), IndexError> {
        let cue = Cue { bytes: anchor, guaranteed: guaranteed_anchor(anchor), positions };
        debug_assert_eq!(cue.guaranteed.map(|g| g as u32), positions.first().copied());
        let mut skip_ready = false;
        while out.len() < max_hits {
            let Some(item) = self.merge.pop() else { break };
            let source = item.source as usize;
            if item.key.exact {
                let hit = self.sources[source].pending.take().expect("a found occurrence");
                out.push(hit);
                stats.hits_examined += 1;
                self.merge.push(MergeItem { key: MergeKey { exact: false, ..item.key }, source: item.source });
                continue;
            }
            let rival = self.merge.peek().map(|i| i.key);
            let step = if matches!(self.sources[source].file, SourceFile::Tail(_)) {
                if !skip_ready {
                    horspool_skip(cue.bytes, &mut self.skip);
                    skip_ready = true;
                }
                self.advance_tail(source, &cue, stats)?
            } else {
                self.advance_segment(source, &cue, rival, stats)?
            };
            match step {
                Step::Found(key) => self.merge.push(MergeItem { key, source: item.source }),
                Step::Bound(key) => self.merge.push(MergeItem { key, source: item.source }),
                Step::Exhausted => {}
            }
        }
        Ok(())
    }

    fn push_source(&mut self, source: Source, max_turn_id: u64) {
        let index = self.sources.len() as u32;
        let key = MergeKey { turn_id: max_turn_id, scope: source.scope, off: u64::MAX, exact: false };
        self.sources.push(source);
        self.merge.push(MergeItem { key, source: index });
    }

    /// Scans the tail's stream backwards to its next occurrence of the whole cue (reverse Horspool: the window
    /// moves left by the distance from its first byte to that byte's nearest later place in the cue).
    fn advance_tail(&mut self, source: usize, cue: &Cue<'_>, stats: &mut LookupStats) -> Result<Step, IndexError> {
        let src = &mut self.sources[source];
        let SourceFile::Tail(part) = &src.file else { unreachable!("a tail source") };
        let tail = &part.tail;
        let stream = tail.stream();
        let m = cue.bytes.len() as u64;
        if !src.started {
            src.started = true;
            src.counted_from = stream.len() as u64;
            src.window = (stream.len() as u64).checked_sub(m);
        }
        while let Some(i) = src.window {
            stats.tail_bytes_scanned += src.counted_from - i;
            src.counted_from = i;
            let at = i as usize;
            let matched = stream[at..at + cue.bytes.len()] == *cue.bytes;
            src.window = i.checked_sub(u64::from(self.skip[usize::from(stream[at])]));
            if matched {
                let rel = at as u32;
                let j = tail.turn_at_or_before(rel).ok_or_else(|| corrupt("a tail occurrence before its first turn"))?;
                let (start, len) = (tail.turn_start(j), tail.turn_len(j));
                if u64::from(rel) + m > u64::from(start) + u64::from(len) {
                    return Err(corrupt("a tail occurrence crosses the end of its turn"));
                }
                let h = tail.header();
                let hit = AnchorHit {
                    scope: src.scope,
                    turn_id: tail.turn_id(j),
                    off: rel - start,
                    turn_len: len,
                    global_off: h.base + u64::from(rel),
                    source: part.entry as u32,
                    turn_rel_start: start,
                };
                let key = MergeKey { turn_id: hit.turn_id, scope: hit.scope, off: u64::from(hit.off), exact: true };
                src.pending = Some(hit);
                return Ok(Step::Found(key));
            }
        }
        stats.tail_bytes_scanned += src.counted_from;
        src.counted_from = 0;
        Ok(Step::Exhausted)
    }

    fn advance_segment(&mut self, source: usize, cue: &Cue<'_>, rival: Option<MergeKey>, stats: &mut LookupStats)
        -> Result<Step, IndexError> {
        let cache = self.generation.cache();
        if self.walks.len() <= source {
            self.walks.resize_with(source + 1, SegmentWalk::default);
        }
        let Source { file, scope, floor, started, pending, by_tail_index, .. } = &mut self.sources[source];
        let SourceFile::Segment(part) = file else { unreachable!("a segment source") };
        let scope = *scope;
        let fast = rival.is_none_or(|r| *floor > r);
        let walk = &mut self.walks[source];
        let segment = &*part.segment;
        if !*started {
            walk.counts = WalkCounts::default();
        }
        let mut reader = PageReader {
            segment,
            dense: part.text.as_deref(),
            cache,
            pinned: &mut walk.pinned,
            stats,
            counts: &mut walk.counts,
            purpose: Purpose::Range,
            in_place: self.tuning.pages_in_place,
        };
        if !*started {
            *started = true;
            walk.heap.clear();
            walk.probes.clear();
            walk.last_position = None;
            walk.ranks = if self.tuning.proved_first { RANKS_PROVED_FIRST } else { RANKS_AS_WRITTEN };
            if *by_tail_index {
                reader.stats.tails_by_index += 1;
            } else {
                reader.stats.segments_probed += 1;
            }
            plan_and_seed(&mut reader, cue, self.tuning, &mut self.shifts, &mut self.tag_list, &mut walk.probes)?;
            for (index, probe) in walk.probes.iter().enumerate() {
                seed(segment, index as u16, *probe, walk.ranks, &mut walk.heap);
            }
            reader.counts.ranges_empty = walk.probes.iter().all(|probe| probe.lo >= probe.hi);
        }
        let h = segment.header();
        let m = cue.bytes.len();
        loop {
            let Some(top) = walk.heap.pop() else { return Ok(Step::Exhausted) };
            let probe = walk.probes[top.probe as usize];
            if !top.entry {
                expand(segment, top, probe, walk.ranks, &mut walk.heap);
            } else if walk.last_position != Some(top.key) {
                let t = top.key;
                walk.last_position = Some(t);
                match segment.turn_holding(t) {
                    // A key that starts at or before the cue's first byte holds that byte: it lies in a turn.
                    None if probe.d <= 0 => {
                        return Err(corrupt(format!("anchor {t} of segment {:016x} lies outside every turn", h.file_id)))
                    }
                    None => {}
                    Some(j) => {
                        let (start, len) = (segment.turn_start(j), segment.turn_len(j));
                        let proved = probe.proved;
                        let fits = u64::from(t) + m as u64 <= u64::from(start) + u64::from(len);
                        if !fits && proved {
                            return Err(corrupt(format!("segment {:016x}: an entry matches past the end of turn {j}",
                                h.file_id)));
                        }
                        let matched = fits && (proved || {
                            reader.stats.candidates_checked += 1;
                            reader.purpose = if probe.d > 0 { Purpose::VerifyBeforeAnchor } else { Purpose::VerifyPastDepth };
                            reader.text_eq(t, cue.bytes)?
                        });
                        if matched {
                            reader.counts.found = true;
                            let hit = AnchorHit {
                                scope,
                                turn_id: segment.turn_id(j),
                                off: t - start,
                                turn_len: len,
                                global_off: h.base + u64::from(t),
                                source: part.entry as u32,
                                turn_rel_start: start,
                            };
                            let key = MergeKey { turn_id: hit.turn_id, scope, off: u64::from(hit.off), exact: true };
                            *pending = Some(hit);
                            return Ok(Step::Found(key));
                        }
                    }
                }
            }
            if !fast {
                let Some(next) = walk.heap.peek() else { return Ok(Step::Exhausted) };
                let Some(j) = segment.turn_at_or_before(next.key) else { return Ok(Step::Exhausted) };
                let bound = MergeKey {
                    turn_id: segment.turn_id(j),
                    scope,
                    off: u64::from(next.key - segment.turn_start(j)),
                    exact: false,
                };
                if rival.is_some_and(|r| bound < r) {
                    return Ok(Step::Bound(bound));
                }
            }
        }
    }
}

/// The reverse Horspool table: for byte `c`, the smallest `j >= 1` with `cue[j] == c`, else `|cue|`.
fn horspool_skip(cue: &[u8], skip: &mut [u32; 256]) {
    skip.fill(cue.len() as u32);
    for j in (1..cue.len()).rev() {
        skip[usize::from(cue[j])] = j as u32;
    }
}

/// Section 13.1: the range `[lo, hi)` of `anchors[]` whose key starts with `p[..min(|p|, D)]`.
fn segment_range(reader: &mut PageReader<'_>, p: &[u8], tag_list: &mut Vec<u32>, bounds: Option<Bounds>)
    -> Result<(u32, u32), IndexError> {
    reader.stats.probes += 1;
    reader.purpose = Purpose::Range;
    let s = reader.segment;
    let h = s.header();
    let bounds = bounds.unwrap_or_else(|| index_bounds(s, p));
    if bounds.exact {
        return Ok((bounds.lo, bounds.hi));
    }
    let mm = p.len().min(h.key_depth as usize);
    if s.has_tag8() && mm >= 8 && bounds.hi - bounds.lo <= TAG_SCAN_MAX_BLOCKS * h.block {
        return tag_range(reader, p, bounds.lo, bounds.hi, tag_list);
    }
    let (mut lo, mut hi) = (bounds.lo, bounds.hi);
    let (first, last) = match bounds.known {
        Some(known) => known,
        None => {
            let mut found = None;
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                match reader.key_cmp(s.anchor(mid), p)? {
                    Ordering::Less => lo = mid + 1,
                    Ordering::Greater => hi = mid,
                    Ordering::Equal => {
                        found = Some(mid);
                        break;
                    }
                }
            }
            let Some(mid) = found else { return Ok((lo, lo)) };
            (mid, mid)
        }
    };
    let (mut a, mut b) = (lo, first);
    while a < b {
        let mid = a + (b - a) / 2;
        if reader.key_cmp(s.anchor(mid), p)? == Ordering::Less { a = mid + 1 } else { b = mid }
    }
    let range_lo = a;
    let (mut a, mut b) = (last + 1, hi);
    while a < b {
        let mid = a + (b - a) / 2;
        if reader.key_cmp(s.anchor(mid), p)? == Ordering::Equal { a = mid + 1 } else { b = mid }
    }
    Ok((range_lo, a))
}

/// Section 13.1, tag scan: the entries of `[lo, hi)` whose tag is the tag of `p[..8]`; the matches are one
/// contiguous run of that list, found by three-way search with text compares.
fn tag_range(reader: &mut PageReader<'_>, p: &[u8], lo: u32, hi: u32, list: &mut Vec<u32>)
    -> Result<(u32, u32), IndexError> {
    let s = reader.segment;
    let tag = tag8(&p[..8]);
    list.clear();
    list.extend((lo..hi).filter(|&i| s.tag8_at(i) == tag));
    list_range(reader, p, list, lo)
}

/// The range of the entries whose key starts with `p`, given `list`: ascending entries that hold every such
/// entry (and others); `(lo, lo)` when none does.
fn list_range(reader: &mut PageReader<'_>, p: &[u8], list: &[u32], lo: u32) -> Result<(u32, u32), IndexError> {
    let s = reader.segment;
    let (mut a, mut b) = (0usize, list.len());
    let mut found = None;
    while a < b {
        let mid = a + (b - a) / 2;
        match reader.key_cmp(s.anchor(list[mid]), p)? {
            Ordering::Less => a = mid + 1,
            Ordering::Greater => b = mid,
            Ordering::Equal => {
                found = Some(mid);
                break;
            }
        }
    }
    let Some(mid) = found else { return Ok((lo, lo)) };
    let (mut x, mut y) = (a, mid);
    while x < y {
        let m = x + (y - x) / 2;
        if reader.key_cmp(s.anchor(list[m]), p)? == Ordering::Less { x = m + 1 } else { y = m }
    }
    let first = x;
    let (mut x, mut y) = (mid + 1, b);
    while x < y {
        let m = x + (y - x) / 2;
        if reader.key_cmp(s.anchor(list[m]), p)? == Ordering::Equal { x = m + 1 } else { y = m }
    }
    Ok((list[first], list[x - 1] + 1))
}

/// Whether the index alone proves that the segment holds no occurrence of the cue. One
/// guaranteed position whose window is empty suffices (that position alone is a complete plan); so does a
/// complete set of shifts whose windows are all empty (the K shifts; for WORD_CJK without a guaranteed anchor,
/// the unit starts its plan probes).
fn proven_empty(s: &Segment, cue: &Cue<'_>) -> bool {
    let h = s.header();
    let p = cue.bytes;
    let m = p.len();
    if h.anchor_rule != RULE_STRIDE_K && cue.positions.iter().any(|&b| window(s, &p[b as usize..]).is_empty()) {
        return true;
    }
    match h.anchor_rule {
        RULE_WORD_CJK if cue.guaranteed.is_some() => false,
        RULE_WORD_CJK => {
            let mut starts = (0..m).filter(|&d| !(0x80..=0xBF).contains(&p[d])).take(WORD_CJK_MAX_PROBES).peekable();
            starts.peek().is_some() && starts.all(|d| window(s, &p[d..]).is_empty())
        }
        _ => (0..(h.stride as usize).min(m)).all(|d| window(s, &p[d..]).is_empty()),
    }
}

/// Sections 13.2 and 13.3: the shifts to probe in this segment, their ranges, and the heap seeded with the
/// block-maximum nodes that cover each range. With `tuning.index_only_plan` the index is asked first: a
/// segment it proves empty gets no probe, and the one-probe question of section 13.3 (is the range of
/// `P[g..]` at most 64?) is answered from the window of `P[g..]` when its bounds settle it. The plan chosen is
/// always one of section 13's complete plans, so the hits do not change.
fn plan_and_seed(reader: &mut PageReader<'_>, cue: &Cue<'_>, tuning: ReaderTuning, shifts: &mut Vec<u32>,
    tag_list: &mut Vec<u32>, probes: &mut Vec<Probe>) -> Result<(), IndexError> {
    let s = reader.segment;
    let h = s.header();
    let (p, m) = (cue.bytes, cue.bytes.len());
    let k = h.stride as usize;
    let g = if h.anchor_rule == RULE_STRIDE_K { None } else { cue.guaranteed };
    shifts.clear();
    if tuning.index_only_plan && proven_empty(s, cue) {
        reader.stats.plans_none += 1;
        return Ok(());
    }
    let mut known_range = None;
    let mut one_probe = false;
    match h.anchor_rule {
        RULE_WORD_CJK => match g {
            Some(g) => {
                one_probe = true;
                shifts.push(g as u32);
            }
            None => shifts.extend((0..m).filter(|&d| !(0x80..=0xBF).contains(&p[d])).take(WORD_CJK_MAX_PROBES)
                .map(|d| d as u32)),
        },
        RULE_HYBRID => {
            let mut tag_shifts = false;
            let mut one = None;
            if s.has_tag8() {
                if let Some(g) = g.filter(|&g| m - g >= 8) {
                    let mut take = g < k;
                    if !take && m >= k - 1 + 8 {
                        let w = tuning.index_only_plan.then(|| window(s, &p[g..]));
                        let settled = w.and_then(|w| {
                            if w.most <= ONE_PROBE_MAX_RANGE {
                                Some(true)
                            } else if w.least > ONE_PROBE_MAX_RANGE {
                                Some(false)
                            } else {
                                None
                            }
                        });
                        take = match settled {
                            Some(take) => take,
                            None => {
                                let range = segment_range(reader, &p[g..], tag_list, w.map(|w| w.bounds))?;
                                known_range = Some(range);
                                range.1 - range.0 <= ONE_PROBE_MAX_RANGE
                            }
                        };
                    }
                    if take || m < k - 1 + 8 {
                        one = Some(g);
                    }
                }
                tag_shifts = one.is_none() && m >= k - 1 + 8;
            }
            if one.is_none() && !tag_shifts {
                if let Some(g) = g {
                    let mut take = g < k;
                    if !take {
                        let b = index_bounds(s, &p[g..]);
                        let narrowing = s.has_fence() || s.head_width().is_some();
                        take = narrowing && b.hi - b.lo <= ONE_PROBE_MAX_RANGE;
                    }
                    if take {
                        one = Some(g);
                    }
                }
            }
            match one {
                Some(g) => {
                    one_probe = true;
                    shifts.push(g as u32);
                }
                None => {
                    known_range = None;
                    shifts.extend(0..k.min(m) as u32);
                }
            }
        }
        _ => shifts.extend(0..k.min(m) as u32),
    }
    let depth = h.key_depth;
    for &d in shifts.iter() {
        let range = match known_range.take() {
            Some(range) if shifts.len() == 1 => range,
            _ => segment_range(reader, &p[d as usize..], tag_list, None)?,
        };
        probes.push(Probe::new(d as i32, range, m, depth));
    }
    let unproved = |probes: &[Probe]| probes.iter().filter(|p| !p.proved).map(Probe::size).sum::<u64>();
    let current = unproved(probes);
    let proved: u64 = probes.iter().filter(|p| p.proved).map(Probe::size).sum();
    let rule = tuning.back_window.filter(|rule| h.anchor_rule != RULE_WORD_CJK && k >= 2 && m >= k && depth >= 2
        && current > u64::from(rule.min_unproved) && current > u64::from(rule.per_proved) * proved);
    let back = match rule {
        Some(rule) => try_back_window(reader, p, tag_list, probes, current, rule.regardless_of_cost)?,
        None => false,
    };
    if back {
        reader.stats.plans_back_window += 1;
    } else if one_probe {
        reader.stats.plans_one_probe += 1;
    } else {
        reader.stats.plans_shifts += 1;
    }
    Ok(())
}

/// The back window. In a turn of a HYBRID or STRIDE_K segment two neighbouring anchors lie at most K
/// bytes apart and the turn's first byte is an anchor, so an occurrence at `t` has an anchor at one of
/// `t - 1, t, .., t + K - 2` (at `t` itself when `t` starts its turn): the shifts {-1, 0, .., K-2} are a
/// complete plan, as {0, .., K-1} is. Shift -1 asks for keys `c P` for each byte `c` other than 0xFF; nearly
/// every one of them is empty from the index alone, and its entries hold the whole cue in their key when
/// `m + 1 <= D`. Decided from the ranges already searched and the index-only windows of the rest, before any
/// further text is read; replaces `probes` and returns true when kept.
fn try_back_window(reader: &mut PageReader<'_>, p: &[u8], tag_list: &mut Vec<u32>, probes: &mut Vec<Probe>,
    current: u64, regardless_of_cost: bool) -> Result<bool, IndexError> {
    let s = reader.segment;
    let h = s.header();
    let (m, depth, k) = (p.len(), h.key_depth, h.stride as usize);
    // At most this many candidates of the back window need the text, and its searches still to run cost about
    // `estimate` compares: `bits(n) + 1` for a window or tag list of n entries (three times that when the key
    // is found: its two boundary searches), nothing for one the index settles. On the 1M vault about half of
    // the candidates that need the text open a page and nearly every compare does; the window scan itself
    // costs about as much CPU as BACK_WINDOW_SCAN_OPENS page opens.
    let (mut unproved, mut estimate) = (0u64, 0u64);
    let mut forward = Vec::with_capacity(k);
    for d in 0..k - 1 {
        match probes.iter().find(|probe| probe.d == d as i32) {
            Some(probe) => {
                unproved += if probe.proved { 0 } else { probe.size() };
                forward.push((d, Ok(*probe)));
            }
            None => {
                let w = window(s, &p[d..]);
                if !Probe::new(d as i32, (0, 0), m, depth).proved {
                    unproved += u64::from(w.most);
                }
                if !w.bounds.exact {
                    estimate += u64::from(32 - w.most.leading_zeros()) + 1;
                }
                forward.push((d, Err(w.bounds)));
            }
        }
    }
    let too_dear = |unproved: u64, estimate: u64| {
        !regardless_of_cost && unproved + 3 * estimate + BACK_WINDOW_SCAN_OPENS >= current
    };
    if too_dear(unproved, estimate) {
        return Ok(false);
    }
    let width = m.min(depth as usize - 1);
    let mut keys = Vec::new();
    let mut key = Vec::with_capacity(width + 1);
    for c in 0..SENTINEL {
        key.clear();
        key.push(c);
        key.extend_from_slice(&p[..width]);
        let w = window(s, &key);
        if w.is_empty() {
            continue;
        }
        if !w.bounds.exact {
            estimate += u64::from(32 - w.most.leading_zeros()) + 1;
        }
        if m + 1 > depth as usize {
            unproved += u64::from(w.most);
        }
        keys.push((c, w.bounds));
    }
    if too_dear(unproved, estimate) || forward.len() + keys.len() > usize::from(u16::MAX) {
        return Ok(false);
    }
    let mut back = Vec::with_capacity(forward.len() + keys.len());
    for (d, known) in forward {
        back.push(match known {
            Ok(probe) => probe,
            Err(bounds) => Probe::new(d as i32, segment_range(reader, &p[d..], tag_list, Some(bounds))?, m, depth),
        });
    }
    for (c, bounds) in keys {
        key.clear();
        key.push(c);
        key.extend_from_slice(&p[..width]);
        let range = segment_range(reader, &key, tag_list, Some(bounds))?;
        if range.0 < range.1 {
            back.push(Probe::new(-1, range, m, depth));
        }
    }
    *probes = back;
    Ok(true)
}

fn push_node(s: &Segment, level: usize, index: usize, probe_index: u16, probe: Probe, ranks: Ranks,
    heap: &mut BinaryHeap<Candidate>) {
    if let Some(key) = probe.position(s.maxima_at(level, index)) {
        heap.push(Candidate { key, rank: ranks.node, entry: false, level: level as u8, index: index as u32,
            probe: probe_index });
    }
}

/// Covers the blocks of `[lo, hi)` with the fewest nodes of the block-maximum levels.
fn seed(s: &Segment, probe_index: u16, probe: Probe, ranks: Ranks, heap: &mut BinaryHeap<Candidate>) {
    if probe.lo >= probe.hi {
        return;
    }
    let block = s.header().block as usize;
    let (mut a, mut b) = (probe.lo as usize / block, (probe.hi as usize).div_ceil(block));
    let top = s.maxima_levels() - 1;
    let mut level = 0usize;
    while a < b {
        if level == top {
            (a..b).for_each(|x| push_node(s, level, x, probe_index, probe, ranks, heap));
            break;
        }
        let a_up = a.next_multiple_of(LEVEL_FANOUT).min(b);
        (a..a_up).for_each(|x| push_node(s, level, x, probe_index, probe, ranks, heap));
        if a_up >= b {
            break;
        }
        let b_down = (b / LEVEL_FANOUT * LEVEL_FANOUT).max(a_up);
        (b_down..b).for_each(|x| push_node(s, level, x, probe_index, probe, ranks, heap));
        (a, b) = (a_up / LEVEL_FANOUT, b_down / LEVEL_FANOUT);
        level += 1;
    }
}

/// Replaces a node by its children: the nodes of the level below, or the entries of its block inside the range.
fn expand(s: &Segment, node: Candidate, probe: Probe, ranks: Ranks, heap: &mut BinaryHeap<Candidate>) {
    let level = node.level as usize;
    let index = node.index as usize;
    if level == 0 {
        let block = s.header().block;
        let from = (node.index * block).max(probe.lo);
        let to = node.index.saturating_add(1).saturating_mul(block).min(probe.hi);
        let rank = if probe.proved { ranks.proved } else { ranks.unproved };
        for e in from..to {
            if let Some(key) = probe.position(s.anchor(e)) {
                heap.push(Candidate { key, rank, entry: true, level: 0, index: e, probe: node.probe });
            }
        }
        return;
    }
    let below = s.maxima_len(level - 1);
    let first = index * LEVEL_FANOUT;
    for child in first..(first + LEVEL_FANOUT).min(below) {
        push_node(s, level - 1, child, node.probe, probe, ranks, heap);
    }
}

#[cfg(test)]
mod format_simulation;

fn is_bad_cue(anchor: &[u8]) -> bool {
    anchor.is_empty() || anchor.contains(&SENTINEL)
}

impl ExactText for Reader {
    fn anchor_hits(&mut self, scopes: &[u64], anchor: &[u8], max_hits: usize, out: &mut Vec<AnchorHit>)
        -> Result<LookupStats, IndexError> {
        out.clear();
        if is_bad_cue(anchor) {
            return Err(IndexError::BadCue);
        }
        let stride = self.generation.max_stride(scopes);
        if (anchor.len() as u64) < u64::from(stride) {
            return Err(IndexError::MinLen { cue_len: anchor.len().min(u32::MAX as usize) as u32, stride });
        }
        let mut stats = LookupStats::default();
        if max_hits == 0 {
            return Ok(stats);
        }
        self.granted.clear();
        self.granted.extend_from_slice(scopes);
        self.granted.sort_unstable();
        self.granted.dedup();
        let result = self.lookup(anchor, max_hits, out, &mut stats);
        self.release();
        if result.is_err() {
            out.clear();
        }
        result.map(|()| stats)
    }

    fn turn_bytes(&mut self, hit: &AnchorHit, from: u32, len: u32, out: &mut Vec<u8>)
        -> Result<LookupStats, IndexError> {
        out.clear();
        let mut stats = LookupStats::default();
        let unknown = || IndexError::Invalid("the hit names no turn of this generation".into());
        let source = self.generation.source(hit.source).ok_or_else(unknown)?;
        let end = u64::from(hit.turn_len).min(u64::from(from) + u64::from(len));
        match source {
            SourceRef::Segment(s, dense) => {
                // Only a previously validated hit in this immutable segment can skip the turn table.
                let key = (s.unique_id(), hit.turn_id, hit.turn_rel_start, hit.turn_len);
                if s.header().scope != hit.scope { return Err(unknown()); }
                if self.turn_cache != Some(key) {
                    let j = s.turn_at_or_before(hit.turn_rel_start).ok_or_else(unknown)?;
                    if s.turn_start(j) != hit.turn_rel_start || s.turn_id(j) != hit.turn_id || s.turn_len(j) != hit.turn_len {
                        return Err(unknown());
                    }
                    self.turn_cache = Some(key);
                }
                if u64::from(from) < end {
                    let mut pinned = None;
                    let mut counts = WalkCounts::default();
                    let mut reader = PageReader { segment: s, dense, cache: self.generation.cache(),
                        pinned: &mut pinned, stats: &mut stats, counts: &mut counts, purpose: Purpose::Bytes,
                        in_place: self.tuning.pages_in_place };
                    let start = u64::from(hit.turn_rel_start);
                    reader.copy(start + u64::from(from), start + end, out)?;
                }
            }
            SourceRef::Tail(t) => {
                let j = t.turn_at_or_before(hit.turn_rel_start).ok_or_else(unknown)?;
                if t.header().scope != hit.scope || t.turn_start(j) != hit.turn_rel_start || t.turn_id(j) != hit.turn_id
                    || t.turn_len(j) != hit.turn_len {
                    return Err(unknown());
                }
                if u64::from(from) < end {
                    let start = u64::from(hit.turn_rel_start);
                    out.extend_from_slice(&t.stream()[(start + u64::from(from)) as usize..(start + end) as usize]);
                }
            }
        }
        Ok(stats)
    }

    fn max_stride(&self, scopes: &[u64]) -> u32 {
        self.generation.max_stride(scopes)
    }
}
