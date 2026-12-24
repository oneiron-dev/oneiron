// SPDX-License-Identifier: Apache-2.0
//! A deep check of a dense pair (form B) against every rule of the layout page's sections 3 to 7, the way
//! `onix_verify(h, 1)` checks a segment: header, padding, page table and page hashes, turn table, the text
//! outside the turns, the anchor set and its order, blkmax, fence, heads, tags and the digest. The writer's
//! tests and the benchmark's builder run it on what they write; a reader does its own checks.

use super::super::anchor::scan_anchors;
use super::super::api::IndexError;
use super::super::format::{
    tag8, u32_at, u64_at, SegmentHeader, SegmentLayout, PAGE_HOLE, PAGE_SIZE, SEGMENT_HEADER_BYTES, SENTINEL,
};
use super::super::xxh64::xxh64;
use super::{key_prefix, v21_digest};

/// What a dense pair holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DensePairSummary {
    pub n_pages: u32,
    /// Pages below `n_pages` that are holes.
    pub interior_holes: u32,
    pub n_turns: u32,
    pub n_anchors: u32,
    pub text_bytes: u64,
}

fn corrupt(why: String) -> IndexError {
    IndexError::Invalid(why)
}

/// The present sections as `(offset, bytes)`, in file order.
pub(super) fn sections(header: &SegmentHeader, layout: &SegmentLayout) -> Vec<(u64, u64)> {
    let (pages, turns) = (u64::from(header.n_pages), u64::from(header.n_turns));
    let (anchors, blocks) = (u64::from(header.n_anchors), u64::from(header.n_blocks));
    let mut out = vec![(layout.page_tab, 16 * pages), (layout.turn_tab, 16 * turns), (layout.anchors, 4 * anchors)];
    let optional = [(layout.blkmax, 4 * blocks), (layout.fence, 12 * blocks), (layout.head4, 4 * anchors),
                    (layout.head8, 8 * anchors), (layout.tag8, anchors)];
    out.extend(optional.iter().filter_map(|&(at, len)| at.map(|at| (at, len))));
    out
}

/// Every byte between the v2.1 sections and after the last one, up to `v21_file_bytes`, is 0x00 (section 2).
pub(super) fn check_section_padding(file: &[u8], header: &SegmentHeader, layout: &SegmentLayout)
    -> Result<(), IndexError> {
    let mut at = SEGMENT_HEADER_BYTES as u64;
    for (start, len) in sections(header, layout).into_iter().chain([(layout.v21_file_bytes, 0)]) {
        if file[at as usize..start as usize].iter().any(|&b| b != 0) {
            return Err(corrupt(format!("padding before offset {start} is not 0x00")));
        }
        at = start + len;
    }
    Ok(())
}

/// The key of the anchor at `rel` cut to `depth` (section 5).
fn key(text: &[u8], rel: u32, depth: usize) -> &[u8] {
    let rest = text.get(rel as usize..).unwrap_or(&[]);
    let end = rest.iter().take(depth).position(|&b| b == SENTINEL).unwrap_or(rest.len().min(depth));
    &rest[..end]
}

/// Checks a dense segment and its dense text (`n_pages * 16384` bytes) as one pair.
pub fn verify_dense_pair(segment: &[u8], text: &[u8]) -> Result<DensePairSummary, IndexError> {
    let header = SegmentHeader::parse(segment).map_err(IndexError::Invalid)?;
    if header.is_packed() {
        return Err(corrupt("a dense segment has no packed text (bit 5)".into()));
    }
    let layout = header.layout();
    if segment.len() as u64 != layout.v21_file_bytes {
        return Err(corrupt(format!("segment of {} bytes, the layout gives {}", segment.len(), layout.v21_file_bytes)));
    }
    check_section_padding(segment, &header, &layout)?;
    if text.len() != header.n_pages as usize * PAGE_SIZE {
        return Err(corrupt(format!("dense text of {} bytes for {} pages", text.len(), header.n_pages)));
    }
    let digest = v21_digest(segment, &header, &layout).finish();
    if digest != header.digest {
        return Err(corrupt(format!("digest {digest:#018x}, the header holds {:#018x}", header.digest)));
    }

    let mut summary = DensePairSummary {
        n_pages: header.n_pages,
        n_turns: header.n_turns,
        n_anchors: header.n_anchors,
        text_bytes: header.text_bytes,
        ..DensePairSummary::default()
    };
    for (k, page) in text.chunks_exact(PAGE_SIZE).enumerate() {
        let at = layout.page_tab as usize + 16 * k;
        let (page_id, hash) = (u64_at(segment, at), u64_at(segment, at + 8));
        if page.iter().all(|&b| b == SENTINEL) {
            if (page_id, hash) != (PAGE_HOLE, 0) {
                return Err(corrupt(format!("page {k} is all 0xFF but is not a hole")));
            }
            summary.interior_holes += 1;
        } else if page_id != k as u64 || hash != xxh64(page) {
            return Err(corrupt(format!("page {k}: id {page_id:#x} hash {hash:#x} (a live page has id k)")));
        }
    }

    // Turn table (4.2) and the text: the turns hold no 0xFF, every other byte of the range is 0xFF.
    let span = u64::from(header.span);
    let byte = |rel: u64| text.get(rel as usize).copied().unwrap_or(SENTINEL);
    let mut text_bytes = 0u64;
    let mut next_free = 0u64;
    let mut previous_id = None;
    let mut turns = Vec::with_capacity(header.n_turns as usize);
    for j in 0..header.n_turns as usize {
        let at = layout.turn_tab as usize + 16 * j;
        let (rel, len, turn_id) = (u64::from(u32_at(segment, at)), u64::from(u32_at(segment, at + 4)), u64_at(segment, at + 8));
        if rel < next_free || rel + len >= span {
            return Err(corrupt(format!("turn {j} at {rel} of {len} bytes")));
        }
        if previous_id.is_some_and(|p| turn_id <= p) {
            return Err(corrupt(format!("turn {j}: id {turn_id} does not increase")));
        }
        if (next_free..rel).any(|p| byte(p) != SENTINEL) || byte(rel + len) != SENTINEL {
            return Err(corrupt(format!("a byte before or after turn {j} is not 0xFF")));
        }
        if (rel..rel + len).any(|p| byte(p) == SENTINEL) {
            return Err(corrupt(format!("turn {j} holds 0xFF")));
        }
        previous_id = Some(turn_id);
        text_bytes += len;
        next_free = rel + len + 1;
        turns.push((rel as u32, len as u32, turn_id));
    }
    if (next_free..text.len() as u64).any(|p| byte(p) != SENTINEL) {
        return Err(corrupt("a byte after the last turn is not 0xFF".into()));
    }
    let (min_id, max_id) = (turns.first().map_or(0, |t| t.2), turns.last().map_or(0, |t| t.2));
    if text_bytes != header.text_bytes || min_id != header.min_turn_id || max_id != header.max_turn_id {
        return Err(corrupt("text_bytes, min_turn_id or max_turn_id does not match the turn table".into()));
    }

    // anchors[]: the anchor rule over the text (section 6), in the order of section 5.
    let n_anchors = header.n_anchors as usize;
    let stored: Vec<u32> = (0..n_anchors).map(|i| u32_at(segment, layout.anchors as usize + 4 * i)).collect();
    let mut seen = vec![0u64; (header.span as usize).div_ceil(64)];
    for &a in &stored {
        let (word, bit) = (a as usize / 64, 1u64 << (a % 64));
        if a >= header.span || seen[word] & bit != 0 {
            return Err(corrupt(format!("anchor {a} is outside the span or repeated")));
        }
        seen[word] |= bit;
    }
    let mut expected = 0usize;
    let mut of_turn = Vec::new();
    for &(rel, len, _) in &turns {
        scan_anchors(header.anchor_rule, header.stride, &text[rel as usize..(rel + len) as usize], &mut of_turn);
        expected += of_turn.len();
        for &p in &of_turn {
            let a = rel + p;
            if seen[a as usize / 64] & (1u64 << (a % 64)) == 0 {
                return Err(corrupt(format!("anchor {a} of the rule is missing")));
            }
        }
    }
    if expected != n_anchors {
        return Err(corrupt(format!("{n_anchors} anchors stored, the rule gives {expected}")));
    }
    let depth = header.key_depth as usize;
    for (i, pair) in stored.windows(2).enumerate() {
        let (x, y) = (key(text, pair[0], depth), key(text, pair[1], depth));
        if x > y || (x == y && pair[0] < pair[1]) {
            return Err(corrupt(format!("anchors {i} and {} are out of order", i + 1)));
        }
    }

    let block = header.block as usize;
    for (b, entries) in stored.chunks(block).enumerate() {
        if let Some(at) = layout.blkmax {
            if u32_at(segment, at as usize + 4 * b) != entries.iter().copied().max().unwrap_or(0) {
                return Err(corrupt(format!("blkmax {b}")));
            }
        }
        if let Some(at) = layout.fence {
            let at = at as usize + 12 * b;
            if segment[at..at + 12] != key_prefix::<12>(text, entries[0]) {
                return Err(corrupt(format!("fence {b}")));
            }
        }
    }
    for (i, &a) in stored.iter().enumerate() {
        let prefix = key_prefix::<8>(text, a);
        let head4 = layout.head4.is_some_and(|at| segment[at as usize + 4 * i..at as usize + 4 * i + 4] != prefix[..4]);
        let head8 = layout.head8.is_some_and(|at| segment[at as usize + 8 * i..at as usize + 8 * i + 8] != prefix);
        let tag = layout.tag8.is_some_and(|at| segment[at as usize + i] != tag8(&prefix));
        if head4 || head8 || tag {
            return Err(corrupt(format!("head or tag of anchor {i}")));
        }
    }
    Ok(summary)
}
