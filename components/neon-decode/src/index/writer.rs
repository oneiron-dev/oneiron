// SPDX-License-Identifier: Apache-2.0
//! The writer of the exact index's files, for tests and for the benchmark: one ONIX0001 v2.1 segment of one
//! scope (layout page sections 1 to 7), as the dense pair (form B: the segment and `n_pages * 16384` bytes of
//! opened text) or as one packed part (form A: Section 9 inside the segment), and one ONIXTAIL v1.
//!
//! A segment is laid as the layout page's write path does (section 11): records from relative offset 0, each
//! the turn's bytes and one 0xFF, every other byte of the range 0xFF; a page of only 0xFF is a hole, and
//! trailing holes are not in `page_tab`. A live page `k` has page id `k` (answer 27, Section 9's canonical
//! standalone rule), so the dense pair and the packed part name the same pages.

mod order;
mod packed;
mod tail;
mod verify;
#[cfg(all(feature = "index-zstd", target_os = "linux"))]
mod zstd_compress;

use super::anchor::scan_anchors;
use super::api::IndexError;
use super::format::{
    tag8, SegmentHeader, SegmentLayout, CODEC_PLAIN, CODEC_ZSTD, MAX_SPAN, PAGE_HOLE, PAGE_SIZE,
    RULE_HYBRID, RULE_WORD_CJK, SEGMENT_HEADER_BYTES, SEG_BLKMAX, SEG_FENCE, SEG_HEAD4, SEG_HEAD8,
    SEG_KNOWN_FLAGS, SEG_PACKED_TEXT, SEG_TAG8, SENTINEL,
};
use super::xxh64::{xxh64, Xxh64};

pub use packed::{check_packed_part, derive_dense_pair, PackedPart, PackedPartSummary};
pub use tail::write_tail;
pub use verify::{verify_dense_pair, DensePairSummary};

/// The zstd level a packed part is written at (Section 9: "written at level 1").
pub const ZSTD_LEVEL: i32 = 1;

/// The settings of one segment. `Default` is the vault's (answer 26, section 1): HYBRID, stride 3, key depth
/// 32, block 64, FENCE | BLKMAX | TAG8, dense (no packed text), generation 1, file id 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentOptions {
    pub anchor_rule: u32,
    /// `K`, 1..=16.
    pub stride: u32,
    /// `D`, 12..=255.
    pub key_depth: u32,
    /// `B`, a power of two in 4..=256.
    pub block: u32,
    /// `SEG_*` bits. With `SEG_PACKED_TEXT`, [`SegmentIndex::write`] gives form A with `text_codec`.
    pub flags: u32,
    /// `CODEC_*`; 0 unless `flags` has `SEG_PACKED_TEXT`.
    pub text_codec: u32,
    pub generation: u64,
    pub file_id: u64,
}

impl Default for SegmentOptions {
    fn default() -> Self {
        Self {
            anchor_rule: RULE_HYBRID,
            stride: 3,
            key_depth: 32,
            block: 64,
            flags: SEG_FENCE | SEG_BLKMAX | SEG_TAG8,
            text_codec: CODEC_PLAIN,
            generation: 1,
            file_id: 1,
        }
    }
}

impl SegmentOptions {
    fn check(&self) -> Result<(), IndexError> {
        let invalid = |why: String| Err(IndexError::Invalid(why));
        if !(RULE_WORD_CJK..=RULE_HYBRID).contains(&self.anchor_rule) {
            return invalid(format!("anchor_rule {}", self.anchor_rule));
        }
        if !(1..=16).contains(&self.stride) {
            return invalid(format!("stride {}", self.stride));
        }
        if !(12..=255).contains(&self.key_depth) {
            return invalid(format!("key_depth {}", self.key_depth));
        }
        if !(4..=256).contains(&self.block) || !self.block.is_power_of_two() {
            return invalid(format!("block {}", self.block));
        }
        if self.flags & !SEG_KNOWN_FLAGS != 0 {
            return invalid(format!("flags {:#x} hold unknown bits", self.flags));
        }
        if self.text_codec > CODEC_ZSTD {
            return invalid(format!("text_codec {}", self.text_codec));
        }
        if self.flags & SEG_PACKED_TEXT == 0 && self.text_codec != CODEC_PLAIN {
            return invalid(format!("text_codec {} without SEG_PACKED_TEXT", self.text_codec));
        }
        Ok(())
    }
}

/// One entry of `turn_tab` (layout page 4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnEntry {
    pub rel_start: u32,
    pub len: u32,
    pub turn_id: u64,
}

/// Lays the records of one segment of one scope: `[base, base + span)` of the scope's stream.
pub struct SegmentWriter {
    scope: u64,
    base: u64,
    span: u32,
    options: SegmentOptions,
    /// The range's bytes: 0xFF wherever no turn lies.
    text: Vec<u8>,
    turns: Vec<TurnEntry>,
    /// The first relative offset after the last record or gap page.
    used: u32,
}

impl SegmentWriter {
    /// A segment of `span` bytes (a multiple of 16384 in 16384..=64 MiB) at `base` (a multiple of 16384).
    pub fn new(scope: u64, base: u64, span: u32, options: SegmentOptions) -> Result<Self, IndexError> {
        options.check()?;
        let page = PAGE_SIZE as u32;
        if span < page || span > MAX_SPAN || span % page != 0 {
            return Err(IndexError::Invalid(format!("span {span}")));
        }
        if base % PAGE_SIZE as u64 != 0 || base.checked_add(u64::from(span)).is_none() {
            return Err(IndexError::Invalid(format!("base {base}")));
        }
        Ok(Self { scope, base, span, options, text: vec![SENTINEL; span as usize], turns: Vec::new(), used: 0 })
    }

    pub fn span(&self) -> u32 { self.span }
    pub fn used(&self) -> u32 { self.used }
    pub fn turns(&self) -> &[TurnEntry] { &self.turns }

    /// Whether a turn of `len` bytes still fits as the next record (`used + len + 1 <= span`).
    pub fn fits(&self, len: usize) -> bool {
        u64::from(self.used) + len as u64 + 1 <= u64::from(self.span)
    }

    /// Lays the turn as the next record, at `used`, and returns its relative offset.
    pub fn push_turn(&mut self, turn_id: u64, bytes: &[u8]) -> Result<u32, IndexError> {
        let rel = self.used;
        self.push_turn_at(rel, turn_id, bytes)?;
        Ok(rel)
    }

    /// Lays the turn at relative offset `rel` (at or after `used`); the bytes between stay 0xFF.
    pub fn push_turn_at(&mut self, rel: u32, turn_id: u64, bytes: &[u8]) -> Result<(), IndexError> {
        if rel < self.used {
            return Err(IndexError::Invalid(format!("turn {turn_id} at {rel} overlaps the record ending at {}", self.used)));
        }
        if let Some(last) = self.turns.last() {
            if turn_id <= last.turn_id {
                return Err(IndexError::Invalid(format!("turn id {turn_id} does not exceed {}", last.turn_id)));
            }
        }
        if bytes.contains(&SENTINEL) {
            return Err(IndexError::Invalid(format!("turn {turn_id} holds the byte 0xFF")));
        }
        // The sentinel lies inside the range: rel + len < span (layout page 4.2).
        let end = u64::from(rel) + bytes.len() as u64;
        if end >= u64::from(self.span) {
            return Err(IndexError::Invalid(format!(
                "turn {turn_id} of {} bytes at {rel} does not fit the span {}", bytes.len(), self.span)));
        }
        let (start, end) = (rel as usize, end as usize);
        self.text[start..end].copy_from_slice(bytes);
        self.turns.push(TurnEntry { rel_start: rel, len: bytes.len() as u32, turn_id });
        self.used = end as u32 + 1;
        Ok(())
    }

    /// `onix_append_gap`: rounds `used` up to a page, then adds `n_pages` pages that hold no turn.
    pub fn skip_pages(&mut self, n_pages: u32) -> Result<(), IndexError> {
        let next = round_up_to_page(u64::from(self.used)) + u64::from(n_pages) * PAGE_SIZE as u64;
        if next > u64::from(self.span) {
            return Err(IndexError::Invalid(format!("{n_pages} gap pages pass the span {}", self.span)));
        }
        self.used = next as u32;
        Ok(())
    }

    /// Closes the range at the page that holds the last record: `span = roundup(used, 16384)`, at least one page
    /// (layout page section 1: a segment closes at `roundup(used)` when the next record does not fit).
    pub fn close_span_at_used(&mut self) {
        let span = round_up_to_page(u64::from(self.used)).max(PAGE_SIZE as u64) as u32;
        self.span = span;
        self.text.truncate(span as usize);
    }

    /// Hashes the pages, computes the anchors and their order, and assembles the v2.1 sections.
    pub fn build(self) -> Result<SegmentIndex, IndexError> {
        let Self { scope, base, span, options, text, turns, .. } = self;
        let n_range_pages = span as usize / PAGE_SIZE;
        let mut page_tab = vec![(PAGE_HOLE, 0u64); n_range_pages];
        let mut n_pages = 0usize;
        for (k, page) in text.chunks_exact(PAGE_SIZE).enumerate() {
            if page.iter().all(|&b| b == SENTINEL) {
                continue;
            }
            page_tab[k] = (k as u64, xxh64(page));
            n_pages = k + 1;
        }
        page_tab.truncate(n_pages);

        let mut anchors = Vec::new();
        let mut of_turn = Vec::new();
        for turn in &turns {
            let start = turn.rel_start as usize;
            scan_anchors(options.anchor_rule, options.stride, &text[start..start + turn.len as usize], &mut of_turn);
            anchors.extend(of_turn.iter().map(|&p| turn.rel_start + p));
        }
        if anchors.len() > span as usize {
            return Err(IndexError::Invalid(format!("{} anchors exceed the span {span}", anchors.len())));
        }
        order::sort_anchors(&text, &mut anchors, options.key_depth);

        let n_anchors = anchors.len() as u32;
        let header = SegmentHeader {
            flags: options.flags & !SEG_PACKED_TEXT,
            scope,
            generation: options.generation,
            base,
            span,
            n_pages: n_pages as u32,
            n_turns: turns.len() as u32,
            n_anchors,
            anchor_rule: options.anchor_rule,
            stride: options.stride,
            key_depth: options.key_depth,
            block: options.block,
            n_blocks: n_anchors.div_ceil(options.block),
            text_codec: CODEC_PLAIN,
            min_turn_id: turns.first().map_or(0, |t| t.turn_id),
            max_turn_id: turns.last().map_or(0, |t| t.turn_id),
            text_bytes: turns.iter().map(|t| u64::from(t.len)).sum(),
            file_id: options.file_id,
            digest: 0,
        };
        let image = assemble(&header, &page_tab, &turns, &anchors, &text);
        drop(anchors);
        Ok(SegmentIndex { header, image, text, options })
    }
}

/// A built segment: the v2.1 image (form B's segment) and the range's text, from which form A is packed.
pub struct SegmentIndex {
    header: SegmentHeader,
    /// The dense segment file: sections 1 to 8, digest over items 1 to 13.
    image: Vec<u8>,
    /// `span` bytes of the range.
    text: Vec<u8>,
    options: SegmentOptions,
}

/// The files of one segment as [`SegmentIndex::write`] gives them.
pub enum SegmentFiles {
    /// Form B: the segment (kind 1) and its dense text (kind 2).
    Dense { segment: Vec<u8>, text: Vec<u8> },
    /// Form A: the part as one file (kind 1, bit 5).
    Packed(PackedPart),
}

impl SegmentIndex {
    /// The dense segment's header (no packed text, `text_codec` 0).
    pub fn header(&self) -> &SegmentHeader { &self.header }

    /// The dense segment file (form B, kind 1).
    pub fn dense_segment(&self) -> &[u8] { &self.image }

    /// The dense text (form B, kind 2): `n_pages * 16384` bytes, an interior hole as 16384 bytes of 0xFF.
    pub fn dense_text(&self) -> &[u8] { &self.text[..self.header.n_pages as usize * PAGE_SIZE] }

    /// The whole range's text, `span` bytes.
    pub fn range_text(&self) -> &[u8] { &self.text }

    /// The anchors in index order (section 5), read back from the image.
    pub fn anchors(&self) -> Vec<u32> {
        let at = self.header.layout().anchors as usize;
        self.image[at..at + 4 * self.header.n_anchors as usize]
            .chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
    }

    /// Form B as two new buffers.
    pub fn dense_pair(&self) -> (Vec<u8>, Vec<u8>) {
        (self.image.clone(), self.dense_text().to_vec())
    }

    /// Form A with `text_codec`: Section 9 after the v2.1 sections, bit 5 set, digest over items 1 to 14c.
    pub fn packed_part(&self, text_codec: u32) -> Result<PackedPart, IndexError> {
        packed::pack(&self.header, &self.image, &self.text, text_codec)
    }

    /// The form the options name: form A with their `text_codec` when they hold `SEG_PACKED_TEXT`, else form B.
    pub fn write(&self) -> Result<SegmentFiles, IndexError> {
        if self.options.flags & SEG_PACKED_TEXT != 0 {
            Ok(SegmentFiles::Packed(self.packed_part(self.options.text_codec)?))
        } else {
            let (segment, text) = self.dense_pair();
            Ok(SegmentFiles::Dense { segment, text })
        }
    }
}

pub(crate) fn round_up_to_page(x: u64) -> u64 {
    x.div_ceil(PAGE_SIZE as u64) * PAGE_SIZE as u64
}

/// The first `N` key bytes of the anchor at `rel` (section 5: up to the first 0xFF or the range's end), then
/// 0x00 up to `N` bytes. `N <= 12 <= D`, so the key depth never cuts them.
pub(crate) fn key_prefix<const N: usize>(text: &[u8], rel: u32) -> [u8; N] {
    let mut out = [0u8; N];
    for (slot, &b) in out.iter_mut().zip(text.iter().skip(rel as usize)) {
        if b == SENTINEL {
            break;
        }
        *slot = b;
    }
    out
}

fn put_u32(out: &mut [u8], at: usize, v: u32) { out[at..at + 4].copy_from_slice(&v.to_le_bytes()); }
fn put_u64(out: &mut [u8], at: usize, v: u64) { out[at..at + 8].copy_from_slice(&v.to_le_bytes()); }

/// The v2.1 file of sections 3 and 4 with its digest (section 7).
fn assemble(header: &SegmentHeader, page_tab: &[(u64, u64)], turns: &[TurnEntry], anchors: &[u32], text: &[u8])
    -> Vec<u8> {
    let layout = header.layout();
    let mut file = vec![0u8; layout.v21_file_bytes as usize];
    file[..SEGMENT_HEADER_BYTES].copy_from_slice(&header.encode());
    for (k, &(page_id, hash)) in page_tab.iter().enumerate() {
        let at = layout.page_tab as usize + 16 * k;
        put_u64(&mut file, at, page_id);
        put_u64(&mut file, at + 8, hash);
    }
    for (j, turn) in turns.iter().enumerate() {
        let at = layout.turn_tab as usize + 16 * j;
        put_u32(&mut file, at, turn.rel_start);
        put_u32(&mut file, at + 4, turn.len);
        put_u64(&mut file, at + 8, turn.turn_id);
    }
    let at = layout.anchors as usize;
    for (slot, &a) in file[at..at + 4 * anchors.len()].chunks_exact_mut(4).zip(anchors) {
        slot.copy_from_slice(&a.to_le_bytes());
    }
    let block = header.block as usize;
    for (b, entries) in anchors.chunks(block).enumerate() {
        if let Some(at) = layout.blkmax {
            put_u32(&mut file, at as usize + 4 * b, entries.iter().copied().max().unwrap_or(0));
        }
        if let Some(at) = layout.fence {
            let at = at as usize + 12 * b;
            file[at..at + 12].copy_from_slice(&key_prefix::<12>(text, entries[0]));
        }
    }
    if header.flags & (SEG_HEAD4 | SEG_HEAD8 | SEG_TAG8) != 0 {
        for (i, &a) in anchors.iter().enumerate() {
            let key = key_prefix::<8>(text, a);
            if let Some(at) = layout.head4 {
                file[at as usize + 4 * i..at as usize + 4 * i + 4].copy_from_slice(&key[..4]);
            }
            if let Some(at) = layout.head8 {
                file[at as usize + 8 * i..at as usize + 8 * i + 8].copy_from_slice(&key);
            }
            if let Some(at) = layout.tag8 {
                file[at as usize + i] = tag8(&key);
            }
        }
    }
    let digest = v21_digest(&file, header, &layout).finish();
    put_u64(&mut file, 112, digest);
    file
}

/// The digest stream of items 1 to 13 (section 7) of a file whose v2.1 sections lie as `layout` says.
pub(crate) fn v21_digest(file: &[u8], header: &SegmentHeader, layout: &SegmentLayout) -> Xxh64 {
    let mut state = Xxh64::new();
    state.update(&file[16..24]);
    state.update(&file[24..32]);
    state.update(&file[12..16]);
    state.update(&file[8..12]);
    state.update(&file[32..112]);
    let (pages, turns) = (u64::from(header.n_pages), u64::from(header.n_turns));
    let (anchors, blocks) = (u64::from(header.n_anchors), u64::from(header.n_blocks));
    let mut item = |at: u64, len: u64| state.update(&file[at as usize..(at + len) as usize]);
    item(layout.page_tab, 16 * pages);
    item(layout.turn_tab, 16 * turns);
    item(layout.anchors, 4 * anchors);
    let optional = [(layout.blkmax, 4 * blocks), (layout.fence, 12 * blocks), (layout.head4, 4 * anchors),
                    (layout.head8, 8 * anchors), (layout.tag8, anchors)];
    for (at, len) in optional {
        if let Some(at) = at {
            item(at, len);
        }
    }
    state
}
