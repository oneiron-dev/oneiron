// SPDX-License-Identifier: Apache-2.0
//! One ONIX0001 version 2 segment as the worker is handed it: form A (flag bit 5, the packed text of Section 9
//! inside the file) or form B (v2.1, its text in a dense file beside it).
//!
//! `Segment::open` is the attach-time validation: index bytes only, no text page opened, every check O(file).
//! `Segment::verify_deep` opens every page and checks the index against the text.

use super::{
    anchor,
    codec,
    dense_text::DenseText,
    format::{
        a64, tag8, SegmentHeader, SegmentLayout, CODEC_PLAIN, PACKED_PAGE_RAW, PACKED_SUBHEADER_BYTES, PAGE_HOLE,
        PAGE_SIZE, SENTINEL,
    },
    map::Mapping,
    page_cache::{wipe, PageCache},
    xxh64::{xxh64, Xxh64},
    IndexError,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, Weak,
};

/// Children of one node of the block-maximum levels (see `BlockMaxima`).
pub(crate) const LEVEL_FANOUT: usize = 16;

static NEXT_SEGMENT_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"))
}

pub(crate) fn le64(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("8 bytes"))
}

fn invalid(why: impl Into<String>) -> IndexError {
    IndexError::Invalid(why.into())
}

/// Section 9 of a packed segment, as validated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedText {
    pub codec: u32,
    /// File offset of `packed_page_tab`.
    pub page_tab: u64,
    /// File offset of the payload.
    pub payload: u64,
    pub payload_bytes: u64,
}

/// One entry of `packed_page_tab`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedPage {
    pub packed_off: u64,
    pub packed_len: u32,
    pub page_flags: u32,
}

/// Upper bounds of anchor offsets over groups of `anchors[]`: level 0 is `blkmax[]` (the file's section, or the
/// same values derived at open for a file without BLKMAX); level `l + 1` holds the largest value of each run of
/// `LEVEL_FANOUT` entries of level `l`. A newest-first walk takes a range of blocks as a few nodes of these
/// levels, so seeding its heap never scans the range (layout page 13.4, with more levels than one).
struct BlockMaxima {
    derived_level0: Option<Vec<u32>>,
    upper: Vec<Vec<u32>>,
}

/// One validated ONIX0001 version 2 segment file.
pub struct Segment {
    map: Arc<Mapping>,
    header: SegmentHeader,
    layout: SegmentLayout,
    packed: Option<PackedText>,
    maxima: BlockMaxima,
    id: u64,
    /// Caches that hold opened pages of this segment; purged in Drop.
    caches: Mutex<Vec<Weak<PageCache>>>,
    /// One bit per page of a packed segment: a plain page (codec 0 or RAW) whose XXH64 was checked on its first
    /// read in place.
    checked_in_place: Box<[AtomicU64]>,
}

impl std::fmt::Debug for Segment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Segment").field("header", &self.header).field("packed", &self.packed).finish()
    }
}

impl Segment {
    /// Validates the file of `map` as an ONIX0001 version 2 segment (layout page sections 3, 4 and 7; packed-text
    /// page sections 2 to 4; wire v3.4 section 1 Form A). No text page is opened.
    pub fn open(map: Arc<Mapping>) -> Result<Self, IndexError> {
        let bytes = map.bytes();
        let header = SegmentHeader::parse(bytes).map_err(IndexError::Invalid)?;
        if header.is_packed() && !codec::is_supported(header.text_codec) {
            return Err(IndexError::UnsupportedCodec(header.text_codec));
        }
        let layout = header.layout();
        let len = bytes.len() as u64;
        let packed = if header.is_packed() { Some(packed_section(bytes, &header, &layout)?) } else { None };
        let expected = match packed {
            Some(p) => layout.packed_file_bytes(header.n_pages, p.payload_bytes),
            None => Some(layout.v21_file_bytes),
        };
        if expected != Some(len) {
            return Err(invalid(format!("segment of {len} bytes, its sections give {expected:?}")));
        }
        check_padding(bytes, &header, &layout, packed.as_ref())?;
        check_page_tables(bytes, &header, &layout, packed.as_ref())?;
        check_turn_tab(bytes, &header, &layout)?;
        if u64::from(header.n_anchors) > header.text_bytes {
            return Err(invalid(format!("segment n_anchors {} exceeds its text_bytes {}", header.n_anchors,
                header.text_bytes)));
        }
        let digest = digest(bytes, &header, &layout, packed.as_ref());
        if digest != header.digest {
            return Err(invalid(format!("segment digest {:016x} does not match its bytes ({digest:016x})",
                header.digest)));
        }
        let maxima = block_maxima(bytes, &header, &layout)?;
        let words = if packed.is_some() { header.n_pages.div_ceil(64) as usize } else { 0 };
        Ok(Self {
            map, header, layout, packed, maxima,
            id: NEXT_SEGMENT_ID.fetch_add(1, Ordering::Relaxed),
            caches: Mutex::new(Vec::new()),
            checked_in_place: (0..words).map(|_| AtomicU64::new(0)).collect(),
        })
    }

    pub fn header(&self) -> &SegmentHeader {
        &self.header
    }

    pub fn layout(&self) -> &SegmentLayout {
        &self.layout
    }

    pub fn is_packed(&self) -> bool {
        self.packed.is_some()
    }

    pub fn packed_text(&self) -> Option<&PackedText> {
        self.packed.as_ref()
    }

    pub fn file_bytes(&self) -> u64 {
        self.map.len() as u64
    }

    pub fn mapping(&self) -> &Arc<Mapping> {
        &self.map
    }

    /// A number no other segment of this process carries: the cache's key for this segment's pages.
    pub fn unique_id(&self) -> u64 {
        self.id
    }

    fn bytes(&self) -> &[u8] {
        self.map.bytes()
    }

    pub(crate) fn anchor(&self, i: u32) -> u32 {
        le32(self.bytes(), self.layout.anchors as usize + 4 * i as usize)
    }

    pub(crate) fn turn_start(&self, j: u32) -> u32 {
        le32(self.bytes(), self.layout.turn_tab as usize + 16 * j as usize)
    }

    pub(crate) fn turn_len(&self, j: u32) -> u32 {
        le32(self.bytes(), self.layout.turn_tab as usize + 16 * j as usize + 4)
    }

    pub(crate) fn turn_id(&self, j: u32) -> u64 {
        le64(self.bytes(), self.layout.turn_tab as usize + 16 * j as usize + 8)
    }

    /// The last turn whose `rel_start <= rel`, if any.
    pub(crate) fn turn_at_or_before(&self, rel: u32) -> Option<u32> {
        let (mut lo, mut hi) = (0u32, self.header.n_turns);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.turn_start(mid) <= rel { lo = mid + 1 } else { hi = mid }
        }
        lo.checked_sub(1)
    }

    /// The turn that holds the byte `rel` (`rel_start <= rel < rel_start + len`).
    pub(crate) fn turn_holding(&self, rel: u32) -> Option<u32> {
        let j = self.turn_at_or_before(rel)?;
        (u64::from(rel) < u64::from(self.turn_start(j)) + u64::from(self.turn_len(j))).then_some(j)
    }

    /// `page_tab[k]`: (page_id, page_xxh64).
    pub(crate) fn page_entry(&self, k: u32) -> (u64, u64) {
        let at = self.layout.page_tab as usize + 16 * k as usize;
        (le64(self.bytes(), at), le64(self.bytes(), at + 8))
    }

    /// Relative page `k` is stored nowhere and reads as 16384 bytes 0xFF.
    pub(crate) fn is_hole(&self, k: u32) -> bool {
        k >= self.header.n_pages || self.page_entry(k).0 == PAGE_HOLE
    }

    pub(crate) fn packed_page(&self, k: u32) -> Option<PackedPage> {
        let p = self.packed?;
        let at = p.page_tab as usize + 16 * k as usize;
        let bytes = self.bytes();
        Some(PackedPage { packed_off: le64(bytes, at), packed_len: le32(bytes, at + 8), page_flags: le32(bytes, at + 12) })
    }

    /// Opens live page `k` of a packed segment into `out` and checks its XXH64 against `page_tab[k]`.
    pub(crate) fn open_packed_page(&self, k: u32, out: &mut [u8; PAGE_SIZE]) -> Result<(), IndexError> {
        let (Some(section), Some(entry)) = (self.packed, self.packed_page(k)) else {
            return Err(IndexError::Corrupt(format!("page {k} is not a packed page")));
        };
        let start = (section.payload + entry.packed_off) as usize;
        let stored = &self.bytes()[start..start + entry.packed_len as usize];
        codec::unpack_page(section.codec, entry.page_flags, stored, out)
            .map_err(|why| IndexError::Corrupt(format!("page {k} of segment {:016x}: {why}", self.header.file_id)))?;
        if xxh64(&out[..]) != self.page_entry(k).1 {
            return Err(self.hash_mismatch(k));
        }
        Ok(())
    }

    fn hash_mismatch(&self, k: u32) -> IndexError {
        IndexError::Corrupt(format!("page {k} of segment {:016x}: its XXH64 does not match page_tab", self.header.file_id))
    }

    /// Live page `k` of a packed segment when it is stored plain (codec 0, or a RAW page of another codec):
    /// its 16384 bytes in place in the mapping, with no copy and no cache. Its XXH64 is checked against
    /// `page_tab[k]` on its first read only (a page that fails is `Corrupt` on every read). `None` for a
    /// compressed page.
    pub(crate) fn page_in_place(&self, k: u32) -> Result<Option<&[u8]>, IndexError> {
        let (Some(section), Some(entry)) = (self.packed, self.packed_page(k)) else { return Ok(None) };
        if entry.page_flags & PACKED_PAGE_RAW == 0 && section.codec != CODEC_PLAIN {
            return Ok(None);
        }
        let start = (section.payload + entry.packed_off) as usize;
        let bytes = &self.bytes()[start..start + PAGE_SIZE];
        let (word, bit) = (&self.checked_in_place[(k / 64) as usize], 1u64 << (k % 64));
        if word.load(Ordering::Acquire) & bit == 0 {
            if xxh64(bytes) != self.page_entry(k).1 {
                return Err(self.hash_mismatch(k));
            }
            word.fetch_or(bit, Ordering::AcqRel);
        }
        Ok(Some(bytes))
    }

    pub(crate) fn has_tag8(&self) -> bool {
        self.layout.tag8.is_some()
    }

    pub(crate) fn tag8_at(&self, i: u32) -> u8 {
        self.bytes()[self.layout.tag8.expect("tag8 section") as usize + i as usize]
    }

    /// The key projection of `head8` (else `head4`) of entry `i`, big-endian, and its width.
    pub(crate) fn head_width(&self) -> Option<(u64, u32)> {
        match (self.layout.head8, self.layout.head4) {
            (Some(at), _) => Some((at, 8)),
            (None, Some(at)) => Some((at, 4)),
            _ => None,
        }
    }

    #[inline]
    pub(crate) fn head_at_4(&self, section: u64, i: u32) -> u64 {
        let at = section as usize + 4 * i as usize;
        u64::from(u32::from_be_bytes(self.bytes()[at..at + 4].try_into().expect("4 bytes")))
    }

    #[inline]
    pub(crate) fn head_at_8(&self, section: u64, i: u32) -> u64 {
        let at = section as usize + 8 * i as usize;
        u64::from_be_bytes(self.bytes()[at..at + 8].try_into().expect("8 bytes"))
    }

    pub(crate) fn fence_at(&self, b: u32) -> &[u8] {
        let at = self.layout.fence.expect("fence section") as usize + 12 * b as usize;
        &self.bytes()[at..at + 12]
    }

    pub(crate) fn has_fence(&self) -> bool {
        self.layout.fence.is_some()
    }

    /// Number of entries of level `level` of the block maxima (level 0 = blocks).
    pub(crate) fn maxima_len(&self, level: usize) -> usize {
        if level == 0 { self.header.n_blocks as usize } else { self.maxima.upper[level - 1].len() }
    }

    pub(crate) fn maxima_levels(&self) -> usize {
        1 + self.maxima.upper.len()
    }

    /// Largest anchor offset under node `index` of `level`.
    pub(crate) fn maxima_at(&self, level: usize, index: usize) -> u32 {
        if level > 0 {
            return self.maxima.upper[level - 1][index];
        }
        match (&self.maxima.derived_level0, self.layout.blkmax) {
            (Some(derived), _) => derived[index],
            (None, Some(at)) => le32(self.bytes(), at as usize + 4 * index),
            (None, None) => unreachable!("block maxima of level 0 exist"),
        }
    }

    pub(crate) fn bind_cache(&self, cache: &Arc<PageCache>) {
        let mut caches = self.caches.lock().unwrap_or_else(|e| e.into_inner());
        if !caches.iter().any(|w| std::ptr::eq(w.as_ptr(), Arc::as_ptr(cache))) {
            caches.retain(|w| w.strong_count() > 0);
            caches.push(Arc::downgrade(cache));
        }
    }

    /// Opens every text page and checks the index against the text: page hashes (and, form B, hole pages of
    /// 0xFF), no 0xFF inside a turn and only 0xFF outside the turns, `anchors[]` equal to the anchor rule over
    /// the text in the key order of section 5, `blkmax`, `fence`, `head4`, `head8`, `tag8`. Form B passes its
    /// dense text; form A and a segment with `n_pages == 0` pass `None`.
    pub fn verify_deep(&self, text: Option<&DenseText>) -> Result<(), IndexError> {
        let h = &self.header;
        match (self.is_packed(), h.n_pages, text) {
            (true, _, Some(_)) => return Err(invalid("a packed segment has no text file")),
            (false, 0, Some(_)) => return Err(invalid("a segment with n_pages 0 has no text file")),
            (false, n, None) if n > 0 => return Err(invalid("a dense segment needs its text file")),
            (false, n, Some(t)) if t.file_bytes() != u64::from(n) * PAGE_SIZE as u64 => {
                return Err(invalid(format!("text of {} bytes for {n} pages", t.file_bytes())))
            }
            _ => {}
        }
        let mut whole = Scratch(vec![SENTINEL; h.span as usize]);
        self.read_all_pages(text, &mut whole.0)?;
        let t = &whole.0[..];
        let mut cursor = 0usize;
        for j in 0..h.n_turns {
            let (start, len) = (self.turn_start(j) as usize, self.turn_len(j) as usize);
            if t[cursor..start].iter().any(|&b| b != SENTINEL) {
                return Err(corrupt_deep(format!("a byte before turn {j} is not 0xFF")));
            }
            if t[start..start + len].contains(&SENTINEL) {
                return Err(corrupt_deep(format!("turn {j} holds the byte 0xFF")));
            }
            cursor = start + len;
        }
        if t[cursor..].iter().any(|&b| b != SENTINEL) {
            return Err(corrupt_deep("a byte after the last turn is not 0xFF"));
        }
        self.verify_anchors(t)?;
        self.verify_projections(t)
    }

    fn read_all_pages(&self, text: Option<&DenseText>, whole: &mut [u8]) -> Result<(), IndexError> {
        let mut page = Scratch(vec![0u8; PAGE_SIZE]);
        for k in 0..self.header.n_pages {
            let at = k as usize * PAGE_SIZE;
            let (page_id, hash) = self.page_entry(k);
            let opened: &[u8] = match text {
                Some(dense) => dense.page(k),
                None => {
                    if page_id == PAGE_HOLE {
                        continue;
                    }
                    let buf: &mut [u8; PAGE_SIZE] = (&mut page.0[..]).try_into().expect("one page");
                    self.open_packed_page(k, buf)?;
                    &page.0
                }
            };
            if page_id == PAGE_HOLE {
                if opened.iter().any(|&b| b != SENTINEL) {
                    return Err(corrupt_deep(format!("hole page {k} of the text is not 0xFF")));
                }
                continue;
            }
            if text.is_some() && xxh64(opened) != hash {
                return Err(corrupt_deep(format!("page {k}: its XXH64 does not match page_tab")));
            }
            whole[at..at + PAGE_SIZE].copy_from_slice(opened);
        }
        Ok(())
    }

    fn verify_anchors(&self, t: &[u8]) -> Result<(), IndexError> {
        let h = &self.header;
        let mut expected = Vec::with_capacity(h.n_anchors as usize);
        let mut of_turn = Vec::new();
        for j in 0..h.n_turns {
            let (start, len) = (self.turn_start(j), self.turn_len(j) as usize);
            anchor::scan_anchors(h.anchor_rule, h.stride, &t[start as usize..start as usize + len], &mut of_turn);
            expected.extend(of_turn.iter().map(|&p| start + p));
        }
        let stored: Vec<u32> = (0..h.n_anchors).map(|i| self.anchor(i)).collect();
        let mut sorted = stored.clone();
        sorted.sort_unstable();
        if sorted != expected {
            return Err(corrupt_deep("anchors[] is not the anchor rule over the text"));
        }
        let depth = h.key_depth as usize;
        let key = |a: u32| -> &[u8] {
            let rest = &t[a as usize..];
            let end = rest.iter().take(depth).position(|&b| b == SENTINEL).unwrap_or(rest.len().min(depth));
            &rest[..end]
        };
        for (i, pair) in stored.windows(2).enumerate() {
            let in_order = match key(pair[0]).cmp(key(pair[1])) {
                std::cmp::Ordering::Less => true,
                std::cmp::Ordering::Equal => pair[0] > pair[1],
                std::cmp::Ordering::Greater => false,
            };
            if !in_order {
                return Err(corrupt_deep(format!("anchors[{i}] and anchors[{}] are out of key order", i + 1)));
            }
        }
        Ok(())
    }

    fn verify_projections(&self, t: &[u8]) -> Result<(), IndexError> {
        let h = &self.header;
        let key_bytes = |a: u32, n: usize| -> [u8; 12] {
            let mut out = [0u8; 12];
            for (i, slot) in out.iter_mut().take(n).enumerate() {
                match t.get(a as usize + i) {
                    Some(&b) if b != SENTINEL => *slot = b,
                    _ => break,
                }
            }
            out
        };
        if self.layout.fence.is_some() {
            for b in 0..h.n_blocks {
                if self.fence_at(b) != key_bytes(self.anchor(b * h.block), 12) {
                    return Err(corrupt_deep(format!("fence[{b}] is not the key of its block's first entry")));
                }
            }
        }
        for i in 0..h.n_anchors {
            let k8 = key_bytes(self.anchor(i), 8);
            let first8 = &k8[..8];
            if let Some(at) = self.layout.head4 {
                let at = at as usize + 4 * i as usize;
                if self.bytes()[at..at + 4] != first8[..4] {
                    return Err(corrupt_deep(format!("head4[{i}] is not its key")));
                }
            }
            if let Some(at) = self.layout.head8 {
                let at = at as usize + 8 * i as usize;
                if self.bytes()[at..at + 8] != *first8 {
                    return Err(corrupt_deep(format!("head8[{i}] is not its key")));
                }
            }
            if self.has_tag8() && self.tag8_at(i) != tag8(first8) {
                return Err(corrupt_deep(format!("tag8[{i}] is not the tag of its key")));
            }
        }
        Ok(())
    }
}

impl Drop for Segment {
    fn drop(&mut self) {
        let caches = std::mem::take(self.caches.get_mut().unwrap_or_else(|e| e.into_inner()));
        for cache in caches.iter().filter_map(Weak::upgrade) {
            cache.purge_segment(self.id);
        }
    }
}

/// A text buffer of the deep check, wiped when it goes.
struct Scratch(Vec<u8>);

impl Drop for Scratch {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

fn corrupt_deep(why: impl Into<String>) -> IndexError {
    IndexError::Corrupt(why.into())
}

fn packed_section(bytes: &[u8], h: &SegmentHeader, layout: &SegmentLayout) -> Result<PackedText, IndexError> {
    let at = layout.v21_file_bytes;
    if (bytes.len() as u64) < at + PACKED_SUBHEADER_BYTES {
        return Err(invalid(format!("packed segment of {} bytes ends before its Section 9 sub-header", bytes.len())));
    }
    let at = at as usize;
    let (codec_id, page_size, payload_bytes) = (le32(bytes, at), le32(bytes, at + 4), le64(bytes, at + 8));
    if codec_id != h.text_codec {
        return Err(invalid(format!("Section 9 codec_id {codec_id} is not the header's text_codec {}", h.text_codec)));
    }
    if page_size as usize != PAGE_SIZE {
        return Err(invalid(format!("Section 9 page_size {page_size} is not 16384")));
    }
    Ok(PackedText {
        codec: codec_id,
        page_tab: layout.packed_page_tab(),
        payload: layout.packed_payload(h.n_pages),
        payload_bytes,
    })
}

/// The present sections as (start, length) in file order, Section 9 included.
fn sections(h: &SegmentHeader, layout: &SegmentLayout, packed: Option<&PackedText>) -> Vec<(u64, u64)> {
    let (pages, turns, anchors, blocks) =
        (u64::from(h.n_pages), u64::from(h.n_turns), u64::from(h.n_anchors), u64::from(h.n_blocks));
    let mut out = vec![(layout.page_tab, 16 * pages), (layout.turn_tab, 16 * turns), (layout.anchors, 4 * anchors)];
    let optional = [(layout.blkmax, 4 * blocks), (layout.fence, 12 * blocks), (layout.head4, 4 * anchors),
        (layout.head8, 8 * anchors), (layout.tag8, anchors)];
    out.extend(optional.iter().filter_map(|&(at, n)| at.map(|at| (at, n))));
    if let Some(p) = packed {
        out.push((layout.v21_file_bytes, PACKED_SUBHEADER_BYTES + 16 * pages));
        out.push((p.payload, p.payload_bytes));
    }
    out
}

/// Every byte between two sections and after the last one is 0x00 (layout page section 2; Section 9, 2.3).
fn check_padding(bytes: &[u8], h: &SegmentHeader, layout: &SegmentLayout, packed: Option<&PackedText>)
    -> Result<(), IndexError> {
    for (start, len) in sections(h, layout, packed) {
        let end = (start + len) as usize;
        let padded = a64(start + len) as usize;
        if bytes[end..padded].iter().any(|&b| b != 0) {
            return Err(invalid(format!("segment padding at {end}..{padded} is not 0x00")));
        }
    }
    Ok(())
}

/// `page_tab` (a hole has hash 0) and, with bit 5, `packed_page_tab` and the five-way hole contract of the
/// packed-text page section 3; in a packed part a live page `k` has page_id `k` (answer 27, point 1).
fn check_page_tables(bytes: &[u8], h: &SegmentHeader, layout: &SegmentLayout, packed: Option<&PackedText>)
    -> Result<(), IndexError> {
    for k in 0..h.n_pages {
        let at = layout.page_tab as usize + 16 * k as usize;
        let (page_id, hash) = (le64(bytes, at), le64(bytes, at + 8));
        if page_id == PAGE_HOLE && hash != 0 {
            return Err(invalid(format!("hole page {k} has page_xxh64 {hash:016x}, not 0")));
        }
        let Some(p) = packed else { continue };
        let at = p.page_tab as usize + 16 * k as usize;
        let (off, len, flags) = (le64(bytes, at), le32(bytes, at + 8), le32(bytes, at + 12));
        if flags & !PACKED_PAGE_RAW != 0 {
            return Err(invalid(format!("packed page {k} has reserved page_flags bits {flags:#x}")));
        }
        if len == 0 {
            if off != 0 || flags != 0 || page_id != PAGE_HOLE {
                return Err(invalid(format!("packed hole {k} breaks the hole contract (packed_off {off}, \
                    page_flags {flags}, page_id {page_id:#x})")));
            }
            continue;
        }
        if page_id == PAGE_HOLE {
            return Err(invalid(format!("page {k} is a hole in page_tab but stores {len} packed bytes")));
        }
        if page_id != u64::from(k) {
            return Err(invalid(format!("live page {k} of a packed part has page_id {page_id}, not {k}")));
        }
        if len as usize > PAGE_SIZE {
            return Err(invalid(format!("packed page {k} has packed_len {len} above 16384")));
        }
        if off.checked_add(u64::from(len)).is_none_or(|end| end > p.payload_bytes) {
            return Err(invalid(format!("packed page {k} at {off}+{len} runs past payload_bytes {}", p.payload_bytes)));
        }
        if (flags & PACKED_PAGE_RAW != 0 || p.codec == CODEC_PLAIN) && len as usize != PAGE_SIZE {
            return Err(invalid(format!("raw or plain packed page {k} has packed_len {len}, not 16384")));
        }
    }
    Ok(())
}

/// The turn table of section 4.2 in u64 arithmetic, `text_bytes`, `min_turn_id`, `max_turn_id`, and every
/// byte of a turn on a stored page (a page holding a turn byte is not all 0xFF, so it is never a hole).
fn check_turn_tab(bytes: &[u8], h: &SegmentHeader, layout: &SegmentLayout) -> Result<(), IndexError> {
    let (mut next_ok, mut sum, mut last_id) = (0u64, 0u64, None::<u64>);
    let is_hole = |k: u64| k >= u64::from(h.n_pages) || le64(bytes, layout.page_tab as usize + 16 * k as usize) == PAGE_HOLE;
    for j in 0..h.n_turns as usize {
        let at = layout.turn_tab as usize + 16 * j;
        let (start, len, id) = (u64::from(le32(bytes, at)), u64::from(le32(bytes, at + 4)), le64(bytes, at + 8));
        if start < next_ok {
            return Err(invalid(format!("turn {j} starts at {start}, before the end of the previous record {next_ok}")));
        }
        if start + len >= u64::from(h.span) {
            return Err(invalid(format!("turn {j} at {start}+{len} leaves no room for its sentinel in span {}", h.span)));
        }
        if last_id.is_some_and(|last| id <= last) {
            return Err(invalid(format!("turn {j} has turn_id {id}, not above the previous one")));
        }
        if len > 0 {
            let (first, last) = (start / PAGE_SIZE as u64, (start + len - 1) / PAGE_SIZE as u64);
            if let Some(k) = (first..=last).find(|&k| is_hole(k)) {
                return Err(invalid(format!("turn {j} has bytes on page {k}, which is a hole")));
            }
        }
        next_ok = start + len + 1;
        sum += len;
        last_id = Some(id);
    }
    if sum != h.text_bytes {
        return Err(invalid(format!("segment text_bytes {} is not the sum of its turn lengths {sum}", h.text_bytes)));
    }
    if h.n_turns > 0 {
        let first = le64(bytes, layout.turn_tab as usize + 8);
        let last = le64(bytes, layout.turn_tab as usize + 16 * (h.n_turns as usize - 1) + 8);
        if (h.min_turn_id, h.max_turn_id) != (first, last) {
            return Err(invalid(format!("segment min/max_turn_id {}/{} are not turn_tab's {first}/{last}",
                h.min_turn_id, h.max_turn_id)));
        }
    }
    Ok(())
}

/// XXH64 of items 1 to 13 of the layout page's section 7, and 14a, 14b, 14c with bit 5.
fn digest(bytes: &[u8], h: &SegmentHeader, layout: &SegmentLayout, packed: Option<&PackedText>) -> u64 {
    let mut x = Xxh64::new();
    x.update(&bytes[16..24]);
    x.update(&bytes[24..32]);
    x.update(&bytes[12..16]);
    x.update(&bytes[8..12]);
    x.update(&bytes[32..112]);
    for (start, len) in sections(h, layout, packed) {
        x.update(&bytes[start as usize..(start + len) as usize]);
    }
    x.finish()
}

/// Every anchor lies below the span; `blkmax[b]` is the largest anchor of block `b`; the levels above.
fn block_maxima(bytes: &[u8], h: &SegmentHeader, layout: &SegmentLayout) -> Result<BlockMaxima, IndexError> {
    let block = h.block as usize;
    let mut level0 = Vec::with_capacity(h.n_blocks as usize);
    let anchors = &bytes[layout.anchors as usize..layout.anchors as usize + 4 * h.n_anchors as usize];
    for (b, chunk) in anchors.chunks(4 * block).enumerate() {
        let mut max = 0u32;
        for a in chunk.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().expect("4 bytes"))) {
            if a >= h.span {
                return Err(invalid(format!("an anchor of block {b} lies at {a}, not below the span {}", h.span)));
            }
            max = max.max(a);
        }
        if let Some(at) = layout.blkmax {
            let stored = le32(bytes, at as usize + 4 * b);
            if stored != max {
                return Err(invalid(format!("blkmax[{b}] is {stored}, its block's largest anchor is {max}")));
            }
        }
        level0.push(max);
    }
    let mut upper: Vec<Vec<u32>> = Vec::new();
    let mut below = &level0;
    while below.len() > 1 {
        let next: Vec<u32> = below.chunks(LEVEL_FANOUT).map(|c| c.iter().copied().max().unwrap_or(0)).collect();
        upper.push(next);
        below = upper.last().expect("pushed");
    }
    let derived_level0 = if layout.blkmax.is_some() { None } else { Some(level0) };
    Ok(BlockMaxima { derived_level0, upper })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cost of opening every page of one packed part named by `NEON_INDEX_PART`: unpacking alone, XXH64
    /// alone, and both through `open_packed_page`. Skipped when the variable is not set.
    #[test]
    #[ignore = "needs NEON_INDEX_PART, a packed part"]
    fn page_open_cost() {
        let Ok(path) = std::env::var("NEON_INDEX_PART") else { return };
        let segment = Segment::open(Arc::new(Mapping::from_vec(std::fs::read(path).unwrap()))).unwrap();
        let n = segment.header().n_pages;
        let mut out = Box::new([0u8; PAGE_SIZE]);
        let section = segment.packed_text().copied().unwrap();
        let clock = std::time::Instant::now();
        for k in 0..n {
            let e = segment.packed_page(k).unwrap();
            let start = (section.payload + e.packed_off) as usize;
            codec::unpack_page(section.codec, e.page_flags, &segment.bytes()[start..start + e.packed_len as usize], &mut out)
                .unwrap();
        }
        let unpack = clock.elapsed();
        let clock = std::time::Instant::now();
        let mut sum = 0u64;
        for _ in 0..n {
            sum = sum.wrapping_add(xxh64(&out[..]));
        }
        let hash = clock.elapsed();
        let clock = std::time::Instant::now();
        for k in 0..n {
            segment.open_packed_page(k, &mut out).unwrap();
        }
        let both = clock.elapsed();
        eprintln!("{n} pages: unpack {:?} ({:.1} us a page, {:.2} GB/s), xxh64 {:?} ({:.1} us a page), open_packed_page \
            {:?} ({:.1} us a page) [{sum:x}]", unpack, unpack.as_secs_f64() * 1e6 / f64::from(n),
            f64::from(n) * PAGE_SIZE as f64 / unpack.as_secs_f64() / 1e9, hash, hash.as_secs_f64() * 1e6 / f64::from(n),
            both, both.as_secs_f64() * 1e6 / f64::from(n));
    }
}
