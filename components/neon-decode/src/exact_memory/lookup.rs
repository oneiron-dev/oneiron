// SPDX-License-Identifier: Apache-2.0
//! The window (B5) and the bounded lookup of one step: rule page 4.3 with N1 of answer 29.
use super::params::Params;
use super::wiped::WipedBuf;
use crate::index::{AnchorHit, ExactText, IndexError, LookupStats};

/// The window of B5: the last `suffix_window_bytes` bytes of the cursor; if they hold the byte 0xFF, the
/// window starts strictly behind the last 0xFF.
pub fn window<'a>(cursor: &'a [u8], params: &Params) -> &'a [u8] {
    let tail = &cursor[cursor.len().saturating_sub(params.suffix_window_bytes as usize)..];
    match tail.iter().rposition(|&b| b == 0xFF) {
        Some(i) => &tail[i + 1..],
        None => tail,
    }
}

/// A hit with a byte after its anchor in its own turn, and its matched length L.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScoredHit {
    pub hit: AnchorHit,
    /// `min_len_bytes` plus the bytes that agree going backwards from the anchor, at most the window's length
    /// and never past byte 0 of the turn.
    pub matched_len: u32,
}

/// The result of one lookup, reused from step to step.
#[derive(Clone, Debug, Default)]
pub struct Lookup {
    examined: Vec<AnchorHit>,
    continuing: Vec<ScoredHit>,
    l_max: u32,
    tied: Vec<ScoredHit>,
    /// Continuation bytes of the tied hits: stored text, wiped (see [`WipedBuf`]).
    tail_bytes: WipedBuf<u8>,
    tail_ends: Vec<usize>,
    stats: LookupStats,
    /// The buffer every `turn_bytes` call fills (backward bytes and continuations): stored text, wiped.
    scratch: WipedBuf<u8>,
}

impl Lookup {
    pub(super) fn clear(&mut self) {
        self.examined.clear();
        self.continuing.clear();
        self.l_max = 0;
        self.tied.clear();
        self.tail_bytes.clear();
        self.tail_ends.clear();
        self.scratch.clear();
        self.stats = LookupStats::default();
    }

    /// The occurrences of the anchor the index gave: the `max_hits_examined` learned last, turn-ending ones
    /// included, in the order of B4.
    pub fn examined(&self) -> &[AnchorHit] { &self.examined }

    /// The examined hits with at least one byte after the anchor in their turn, in the order of B4 (N1: the
    /// turn-ending ones are dropped after the cut).
    pub fn continuing(&self) -> &[ScoredHit] { &self.continuing }

    /// The largest matched length among the continuing hits; 0 when there is none.
    pub fn l_max(&self) -> u32 { self.l_max }

    /// The first `max_tied_hits` continuing hits with L == L_max, in the order of B4.
    pub fn tied(&self) -> &[ScoredHit] { &self.tied }

    /// The continuation bytes of the tied hit `i`: up to `lookahead_bytes` after the anchor, ending where its
    /// turn ends (B5).
    pub fn tail(&self, i: usize) -> &[u8] {
        let start = if i == 0 { 0 } else { self.tail_ends[i - 1] };
        &self.tail_bytes[start..self.tail_ends[i]]
    }

    /// The index's work of this lookup, all calls added up.
    pub fn stats(&self) -> LookupStats { self.stats }

    /// The allocations that hold stored text, as (address, bytes), for the wipe tests.
    #[cfg(test)]
    pub(super) fn text_regions(&self) -> [(usize, usize); 2] { [self.tail_bytes.region(), self.scratch.region()] }
}

/// Adds the work of one index call to the step's, field by field. Both the pattern and the result name every
/// field without `..`, so a field added to `LookupStats` later is a compile error here until it is summed.
fn add(total: &mut LookupStats, s: LookupStats) {
    let LookupStats {
        hits_examined,
        page_opens,
        page_hits,
        probes,
        segments_probed,
        tail_bytes_scanned,
        range_opens_miss,
        range_opens_found,
        verify_opens_before_anchor,
        verify_opens_past_depth,
        bytes_opens,
        plans_one_probe,
        plans_shifts,
        plans_none,
        plans_back_window,
        segments_empty_without_pages,
        key_compares,
        candidates_checked,
        pages_read_in_place,
        tails_by_index,
    } = s;
    let t = *total;
    *total = LookupStats {
        hits_examined: t.hits_examined.saturating_add(hits_examined),
        page_opens: t.page_opens.saturating_add(page_opens),
        page_hits: t.page_hits.saturating_add(page_hits),
        probes: t.probes.saturating_add(probes),
        segments_probed: t.segments_probed.saturating_add(segments_probed),
        tail_bytes_scanned: t.tail_bytes_scanned.saturating_add(tail_bytes_scanned),
        range_opens_miss: t.range_opens_miss.saturating_add(range_opens_miss),
        range_opens_found: t.range_opens_found.saturating_add(range_opens_found),
        verify_opens_before_anchor: t.verify_opens_before_anchor.saturating_add(verify_opens_before_anchor),
        verify_opens_past_depth: t.verify_opens_past_depth.saturating_add(verify_opens_past_depth),
        bytes_opens: t.bytes_opens.saturating_add(bytes_opens),
        plans_one_probe: t.plans_one_probe.saturating_add(plans_one_probe),
        plans_shifts: t.plans_shifts.saturating_add(plans_shifts),
        plans_none: t.plans_none.saturating_add(plans_none),
        plans_back_window: t.plans_back_window.saturating_add(plans_back_window),
        segments_empty_without_pages: t.segments_empty_without_pages.saturating_add(segments_empty_without_pages),
        key_compares: t.key_compares.saturating_add(key_compares),
        candidates_checked: t.candidates_checked.saturating_add(candidates_checked),
        pages_read_in_place: t.pages_read_in_place.saturating_add(pages_read_in_place),
        tails_by_index: t.tails_by_index.saturating_add(tails_by_index),
    };
}

/// First chunk of a backward read; each further chunk doubles. Most hits of a common anchor disagree within
/// the first bytes, so a hit reads twice its matched length at most, plus this.
const FIRST_BACKWARD_CHUNK: usize = 16;

/// The lookup of one step over a window (already cut by [`window`]). A window shorter than `min_len_bytes`
/// asks the index nothing. One step asks for at most `max_hits_examined` hits, reads backward bytes of at most
/// that many and continuation bytes of at most `max_tied_hits`. The index's answer is checked against the
/// seam's promises (count, order, granted scopes, an occurrence inside its turn, exact reads); a broken promise
/// is an error, never a silent skip.
pub fn lookup(
    text: &mut dyn ExactText, scopes: &[u64], window: &[u8], params: &Params, out: &mut Lookup,
) -> Result<(), IndexError> {
    out.clear();
    let min_len = params.min_len_bytes as usize;
    if window.len() < min_len || min_len == 0 {
        return Ok(());
    }
    let anchor = &window[window.len() - min_len..];
    let max_hits = params.max_hits_examined as usize;
    let s = text.anchor_hits(scopes, anchor, max_hits, &mut out.examined)?;
    add(&mut out.stats, s);
    if out.examined.len() > max_hits {
        return Err(IndexError::Invalid(format!(
            "the index gave {} hits to a lookup of at most {max_hits}", out.examined.len())));
    }
    for (i, hit) in out.examined.iter().enumerate() {
        if !scopes.contains(&hit.scope) {
            return Err(IndexError::Invalid(format!("the index gave a hit in scope {}, which is not granted",
                hit.scope)));
        }
        if u64::from(hit.off) + min_len as u64 > u64::from(hit.turn_len) {
            return Err(IndexError::Invalid(format!("the index gave a hit at {} of a turn of {} bytes",
                hit.off, hit.turn_len)));
        }
        if i > 0 && out.examined[i - 1].newest_first_key() >= hit.newest_first_key() {
            return Err(IndexError::Invalid("the index gave hits out of the order turn_id, scope, offset \
                descending".into()));
        }
    }
    let prefix = window.len() - min_len;
    for &hit in &out.examined {
        // N1: the cut came first; now drop the occurrences with no byte after them in their own turn.
        if u64::from(hit.off) + min_len as u64 >= u64::from(hit.turn_len) {
            continue;
        }
        let limit = (hit.off as usize).min(prefix);
        let mut extra = 0usize;
        let mut chunk = FIRST_BACKWARD_CHUNK;
        while extra < limit {
            let want = chunk.min(limit - extra);
            let from = hit.off as usize - extra - want;
            add(&mut out.stats, text.turn_bytes(&hit, from as u32, want as u32, out.scratch.vec_for_fill(want))?);
            if out.scratch.len() != want {
                return Err(IndexError::Invalid(format!("the index gave {} bytes of {want} inside a turn",
                    out.scratch.len())));
            }
            let agree = out.scratch.iter().rev().zip(window[..prefix - extra].iter().rev())
                .take_while(|(a, b)| a == b).count();
            extra += agree;
            if agree < want {
                break;
            }
            chunk = chunk.saturating_mul(2);
        }
        let matched_len = (min_len + extra) as u32;
        out.l_max = out.l_max.max(matched_len);
        out.continuing.push(ScoredHit { hit, matched_len });
    }
    let l_max = out.l_max;
    out.tied.extend(out.continuing.iter().filter(|h| h.matched_len == l_max).take(params.max_tied_hits as usize));
    for i in 0..out.tied.len() {
        let hit = out.tied[i].hit;
        let from = hit.off + params.min_len_bytes;
        let want = (hit.turn_len - from).min(params.lookahead_bytes);
        let room = want as usize;
        add(&mut out.stats, text.turn_bytes(&hit, from, params.lookahead_bytes, out.scratch.vec_for_fill(room))?);
        if out.scratch.len() != want as usize {
            return Err(IndexError::Invalid(format!("the index gave {} continuation bytes where the turn holds {want}",
                out.scratch.len())));
        }
        out.tail_bytes.extend_from_slice(&out.scratch);
        out.tail_ends.push(out.tail_bytes.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_sums_every_field_of_the_stats() {
        // A literal without `..`: a new field of `LookupStats` must be given here as well.
        let one = LookupStats {
            hits_examined: 1, page_opens: 2, page_hits: 3, probes: 4, segments_probed: 5, tail_bytes_scanned: 6,
            range_opens_miss: 7, range_opens_found: 8, verify_opens_before_anchor: 9, verify_opens_past_depth: 10,
            bytes_opens: 11, plans_one_probe: 12, plans_shifts: 13, plans_none: 14, plans_back_window: 15,
            segments_empty_without_pages: 16, key_compares: 17, candidates_checked: 18, pages_read_in_place: 19,
            tails_by_index: 20,
        };
        let mut total = LookupStats::default();
        add(&mut total, one);
        assert_eq!(total, one);
        add(&mut total, one);
        let twice = LookupStats {
            hits_examined: 2, page_opens: 4, page_hits: 6, probes: 8, segments_probed: 10, tail_bytes_scanned: 12,
            range_opens_miss: 14, range_opens_found: 16, verify_opens_before_anchor: 18, verify_opens_past_depth: 20,
            bytes_opens: 22, plans_one_probe: 24, plans_shifts: 26, plans_none: 28, plans_back_window: 30,
            segments_empty_without_pages: 32, key_compares: 34, candidates_checked: 36, pages_read_in_place: 38,
            tails_by_index: 40,
        };
        assert_eq!(total, twice);
        let mut full = LookupStats { page_opens: u32::MAX, tail_bytes_scanned: u64::MAX, ..LookupStats::default() };
        add(&mut full, one);
        assert_eq!((full.page_opens, full.tail_bytes_scanned, full.hits_examined), (u32::MAX, u64::MAX, 1));
    }

    #[test]
    fn window_starts_behind_the_last_0xff() {
        let p = Params { suffix_window_bytes: 16, ..Params::default() };
        let cursor: Vec<u8> = (0u8..40).collect();
        assert_eq!(window(&cursor, &p), &cursor[24..]);
        let mut c = cursor.clone();
        c[30] = 0xFF;
        assert_eq!(window(&c, &p), &c[31..]);
        c[39] = 0xFF;
        assert!(window(&c, &p).is_empty());
        c[39] = 1;
        c[20] = 0xFF;
        c[30] = 2;
        assert_eq!(window(&c, &p), &c[24..]);
        assert!(window(&[], &p).is_empty());
    }
}
