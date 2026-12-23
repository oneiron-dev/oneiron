// SPDX-License-Identifier: Apache-2.0
//! Anchor-resume over verified token history. Direct lookup ranks earlier
//! occurrences of the last trigram by backward run (most recent on ties;
//! older on ties at the ranking cap for a longer available continuation).
//!
//! A run >= 28 supersedes the last long anchor. Across an edit of at most
//! 12 target tokens, first look near that anchor's *source* cursor. This can
//! choose the right row even when other recent trigrams match. Absolute
//! source displacement <= 4, <= 12 or <= 48 requires respectively 4, 6 or 7
//! consecutive verified tokens. Gate an unconfirmed alignment; never guess
//! an insertion or deletion. Outside those ranges allow plain direct copy.
//!
//! A negative tag avoids following position links on fresh text. Positive
//! tags require exact token comparison. Cap chain scans, ranks and runs;
//! collisions may lose a proposal, never change verification. Rewind pops
//! only removed positions and invalidates anchor hints. Bulk initialization
//! and rewind recover anchors from history on a subsequent short match.

// A trigram's previous bucket occupant doubles as its undo record. A
// collision may only cost a lookup; it can never confirm a token. The
// scan cap also bounds pathological, highly repetitive inputs.
const BUCKETS: usize = 1 << 15;
const SCAN_LIMIT: usize = 64;
#[derive(Debug, Clone, Copy)]
struct Link {
    pos: usize,
    tags: u64,
}

/// Minimum match length for a long anchor (`28`).
pub const RESUME_MINIMUM: usize = 28;
/// Maximum target tokens between a long anchor's end and a resumed
/// segment's start for the pair to count as one anchored transition.
pub const MAX_TARGET_GAP: usize = 12;
/// Confirm tokens required for a tight source jump (`|jump| <= 4`).
pub const CONFIRM_TIGHT: usize = 4;
/// Confirm tokens required for a local source jump (`|jump| <= 12`).
pub const CONFIRM_LOCAL: usize = 6;
/// Confirm tokens required for a wide source jump (`|jump| <= 48`).
pub const CONFIRM_WIDE: usize = 7;
/// Largest `|source jump|` counted as a tight resume.
pub const SOURCE_JUMP_TIGHT: usize = 4;
/// Largest `|source jump|` counted as a local resume.
pub const SOURCE_JUMP_LOCAL: usize = 12;
/// Largest `|source jump|` counted as a wide resume.
pub const SOURCE_JUMP_WIDE: usize = 48;
/// Most recent trigram occurrences examined per lookup.
pub const MAX_CANDIDATES_PER_KEY: usize = 8;
/// Per-candidate backward-run cap used only for ranking candidates.
pub const RANK_RUN_CAP: usize = 64;
/// Run-scan cap applied once, to the winning candidate / chosen anchor.
pub const MAX_RUN_SCAN: usize = 256;

/// A match of at least `RESUME_MINIMUM` tokens: `ids[a..target_end]`
/// equals an earlier `ids[b..source_end]` segment-wise (run-capped).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LongAnchor {
    target_end: usize,
    source_end: usize,
}

/// Verified-history suffix-copy drafter. See the module docs for the
/// exact matcher contract.
#[derive(Debug, Clone, Default)]
pub struct ContextCopy {
    ids: Vec<u32>,
    head: Vec<Link>,
    previous: Vec<Link>,
    last_long_anchor: Option<LongAnchor>,
    /// `(target_start, source_start)` of the last counted transition.
    counted_resume: Option<(usize, usize)>,
    resumes: usize,
}

impl ContextCopy {
    /// New drafter over verified `ids`; builds the trigram index.
    pub fn new(ids: &[u32]) -> Self {
        let mut this = Self {
            ids: Vec::with_capacity(ids.len() + 4096),
            previous: Vec::with_capacity(ids.len() + 4096),
            ..Self::default()
        };
        this.extend(ids);
        this
    }

    /// Append verified tokens and index only the new trigram positions.
    /// Refreshes `last_long_anchor` if the new tail is a long match.
    pub fn extend(&mut self, verified: &[u32]) {
        if verified.is_empty() {
            return;
        }
        self.index(verified);
        let n = self.len();
        if n >= RESUME_MINIMUM {
            if let Some((source_end, run)) = self.best_match(n) {
                if run >= RESUME_MINIMUM {
                    self.last_long_anchor = Some(LongAnchor {
                        target_end: n,
                        source_end,
                    });
                }
            }
        }
    }

    fn index(&mut self, verified: &[u32]) {
        if self.head.is_empty() {
            self.head.resize(
                BUCKETS,
                Link {
                    pos: usize::MAX,
                    tags: 0,
                },
            );
        }
        let old_len = self.ids.len();
        self.ids.extend_from_slice(verified);
        let n = self.ids.len();
        if n >= 3 {
            let start = old_len.saturating_sub(2);
            for p in start..=n - 3 {
                self.index_position(p);
            }
        }
    }

    /// The live loop always queries immediately. `propose` itself refreshes
    /// the long anchor on a hit, so don't run the same lookup twice.
    pub(crate) fn extend_and_propose(&mut self, verified: &[u32], width: usize) -> Vec<u32> {
        if !verified.is_empty() {
            self.index(verified);
        }
        self.propose(width)
    }

    /// Rewind verified history to `len` tokens (no-op if `len >= len()`).
    /// Removes only the truncated trigram positions from the index and
    /// clears tracked anchor state. `resumes` is cumulative.
    pub fn truncate(&mut self, len: usize) {
        let old_len = self.ids.len();
        if len >= old_len {
            return;
        }
        if old_len >= 3 {
            let start = len.saturating_sub(2);
            for p in (start..=old_len - 3).rev() {
                let (key, _) = self.key(p);
                debug_assert_eq!(self.head[key].pos, p);
                self.head[key] = self.previous.pop().unwrap();
            }
        }
        self.ids.truncate(len);
        self.last_long_anchor = None;
        self.counted_resume = None;
    }

    /// Verified history length.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// True iff the verified history is empty.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Cumulative confirmed anchor-resume transitions proposed so far.
    /// Counted once per transition alignment; plain direct copies and
    /// gated (unconfirmed) resumes do not count.
    pub fn resumes(&self) -> usize {
        self.resumes
    }

    /// Propose up to `width` draft tokens continuing the best copy match
    /// of the history tail. Never mutates the verified history or index;
    /// only tracked-anchor state and the resume counter may change.
    pub fn propose(&mut self, width: usize) -> Vec<u32> {
        if width == 0 || self.ids.len() < 3 {
            return Vec::new();
        }
        // Fresh fast path: best_match starts with a single trigram lookup
        // when the tail trigram is unseen; no gap scan happens here.
        let Some((source_end, run)) = self.best_match(self.len()) else {
            return Vec::new();
        };
        let n = self.ids.len();
        // A table can have several near-identical rows. Prefer the continuation
        // local to the long match, even if its trigram is buried by decoys.
        // Recover from verified history after a rewind or a bulk extend.
        if run < RESUME_MINIMUM {
            let nearby = self.last_long_anchor.and_then(|a| self.local_alignment(a));
            if let Some((start, src, confirmed)) = nearby.or_else(|| self.recover(n - run)) {
                if !confirmed {
                    return Vec::new();
                }
                self.count_resume(start, src);
                return self.continuation(src + n - start, width);
            }
        } else {
            self.last_long_anchor = Some(LongAnchor {
                target_end: n,
                source_end,
            });
        }
        self.continuation(source_end, width)
    }

    fn recover(&mut self, tail_start: usize) -> Option<(usize, usize, bool)> {
        for gap in 0..=MAX_TARGET_GAP {
            let end = tail_start.checked_sub(gap)?;
            if end < RESUME_MINIMUM {
                break;
            }
            if let Some((source_end, run)) = self.best_match(end) {
                if run >= RESUME_MINIMUM {
                    let a = LongAnchor {
                        source_end,
                        target_end: end,
                    };
                    if let Some(found) = self.local_alignment(a) {
                        self.last_long_anchor = Some(a);
                        return Some(found);
                    }
                }
            }
        }
        None
    }

    // Only the short ambiguity window after a tracked long match needs a
    // source-range scan. Prefer longest evidence, then least displacement.
    fn local_alignment(&self, a: LongAnchor) -> Option<(usize, usize, bool)> {
        let n = self.len();
        let since = n.checked_sub(a.target_end)?;
        if !(3..RESUME_MINIMUM + MAX_TARGET_GAP).contains(&since) {
            return None;
        }
        for gap in 0..=MAX_TARGET_GAP.min(since - 3) {
            let start = a.target_end + gap;
            let run = n - start;
            let mut best = None;
            for src in
                a.source_end.saturating_sub(SOURCE_JUMP_WIDE)..=a.source_end + SOURCE_JUMP_WIDE
            {
                if src + run >= n || self.ids[src..src + run] != self.ids[start..] {
                    continue;
                }
                let jump = src.abs_diff(a.source_end);
                // A continuous match takes precedence over an apparent edit.
                if gap == 0 && jump == 0 {
                    return None;
                }
                if best.is_none_or(|(d, _)| jump < d) {
                    best = Some((jump, src));
                }
            }
            if let Some((jump, src)) = best {
                return Some((start, src, run >= confirm_for_jump(jump)));
            }
        }
        None
    }

    fn count_resume(&mut self, tail_start: usize, source_start: usize) {
        let alignment = (tail_start, source_start);
        if self.counted_resume != Some(alignment) {
            self.counted_resume = Some(alignment);
            self.resumes += 1;
        }
    }

    fn key(&self, p: usize) -> (usize, u64) {
        let mixed = self.ids[p].wrapping_mul(0x9e3779b1)
            ^ self.ids[p + 1].rotate_left(11)
            ^ self.ids[p + 2].rotate_left(21);
        let h = mixed.wrapping_mul(0x85ebca6b);
        (
            (h >> (u32::BITS - BUCKETS.ilog2())) as usize,
            1u64 << ((h >> 11) & 63),
        )
    }
    fn index_position(&mut self, p: usize) {
        let (key, tag) = self.key(p);
        let old = self.head[key];
        self.previous.push(old);
        self.head[key] = Link {
            pos: p,
            tags: old.tags | tag,
        };
    }
    // Each undo record also has a cheap negative test for its *entire*
    // earlier chain. A positive tag always needs exact trigram comparison.
    fn candidates(&self, end: usize) -> impl Iterator<Item = usize> + '_ {
        let i = end - 3;
        let (_, tag) = self.key(i);
        let mut link = self.previous[i];
        std::iter::from_fn(move || {
            if link.tags & tag == 0 {
                return None;
            }
            let p = link.pos;
            link = self.previous[p];
            Some(p)
        })
        .take(SCAN_LIMIT)
        .filter(move |&p| self.ids[p..p + 3] == self.ids[i..end])
        .take(MAX_CANDIDATES_PER_KEY)
        .map(|p| p + 3)
    }

    /// Length of the common suffix ending at `target_end`/`source_end`,
    /// counting from `already` matched tokens, capped at `cap`.
    fn backward_run(
        &self,
        target_end: usize,
        source_end: usize,
        already: usize,
        cap: usize,
    ) -> usize {
        let mut run = already;
        while run < cap
            && run < target_end
            && run < source_end
            && self.ids[target_end - 1 - run] == self.ids[source_end - 1 - run]
        {
            run += 1;
        }
        run
    }

    /// Winning tail match `(source_end, run)`: most recent candidates
    /// ranked by a capped run, winner extended once to `MAX_RUN_SCAN`.
    /// `None` on a fresh tail trigram (one lookup, no candidate scan).
    fn best_match(&self, n: usize) -> Option<(usize, usize)> {
        if n < 3 {
            return None;
        }
        let mut best: Option<(usize, usize)> = None;
        for source_end in self.candidates(n) {
            let run = self.backward_run(n, source_end, 3, RANK_RUN_CAP);
            // Iterating most-recent first, strict improvement keeps the
            // most recent source on run ties (deterministic). At the
            // rank cap, equal capped runs are indistinguishable by
            // length, so prefer the older source: it has more
            // continuation tokens available
            // (a source ending at n-1 would propose a single token).
            let better = match best {
                None => true,
                Some((best_source_end, best_run)) => {
                    run > best_run
                        || (run == best_run && run >= RANK_RUN_CAP && source_end < best_source_end)
                }
            };
            if better {
                best = Some((source_end, run));
            }
        }
        let (source_end, run) = best?;
        if run >= RANK_RUN_CAP {
            let run = self.backward_run(n, source_end, run, MAX_RUN_SCAN);
            Some((source_end, run))
        } else {
            Some((source_end, run))
        }
    }

    fn continuation(&self, source_end: usize, width: usize) -> Vec<u32> {
        let end = source_end.saturating_add(width).min(self.ids.len());
        self.ids[source_end..end].to_vec()
    }
}

fn confirm_for_jump(jump: usize) -> usize {
    if jump <= SOURCE_JUMP_TIGHT {
        CONFIRM_TIGHT
    } else if jump <= SOURCE_JUMP_LOCAL {
        CONFIRM_LOCAL
    } else {
        CONFIRM_WIDE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seq(start: u32, len: usize) -> Vec<u32> {
        (start..start + len as u32).collect()
    }

    fn cat(parts: &[&[u32]]) -> Vec<u32> {
        parts.iter().flat_map(|p| p.iter().copied()).collect()
    }

    #[test]
    fn constants_match_brief() {
        assert_eq!(RESUME_MINIMUM, 28);
        assert_eq!(MAX_TARGET_GAP, 12);
        assert_eq!((CONFIRM_TIGHT, CONFIRM_LOCAL, CONFIRM_WIDE), (4, 6, 7));
    }

    #[test]
    fn empty_and_short_histories_propose_nothing() {
        let mut empty = ContextCopy::new(&[]);
        assert_eq!(empty.len(), 0);
        assert!(empty.is_empty());
        assert!(empty.propose(4).is_empty());
        assert_eq!(empty.resumes(), 0);

        let mut short = ContextCopy::new(&[1, 2]);
        assert_eq!(short.len(), 2);
        assert!(short.propose(4).is_empty());
        short.extend(&[3]);
        // Still no earlier source with a continuation.
        assert!(short.propose(4).is_empty());
    }

    #[test]
    fn width_zero_proposes_nothing_and_counts_nothing() {
        let src = seq(10, 7);
        let ids = cat(&[&src, &[900], &src[0..3]]);
        let mut cc = ContextCopy::new(&ids);
        assert!(cc.propose(0).is_empty());
        assert_eq!(cc.resumes(), 0);
        assert_eq!(cc.propose(3), vec![13, 14, 15]);
    }

    #[test]
    fn plain_direct_trigram_copy() {
        let src = seq(10, 7); // 10..=16
        let ids = cat(&[&src, &[900, 901], &src[0..3]]);
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(3), vec![13, 14, 15]);
        assert_eq!(cc.resumes(), 0);
        // propose does not mutate verified history and is repeatable.
        assert_eq!(cc.len(), ids.len());
        assert_eq!(cc.propose(3), vec![13, 14, 15]);
        assert_eq!(cc.len(), ids.len());
    }

    #[test]
    fn proposal_truncated_at_history_end() {
        let src = seq(10, 7);
        // Source occurrence continuation runs to the history end:
        // ids[3..] = remainder + the repeated prefix itself.
        let ids = cat(&[&src, &src[0..3]]);
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(100), vec![13, 14, 15, 16, 10, 11, 12]);
    }

    #[test]
    fn fresh_tail_no_match() {
        let mut cc = ContextCopy::new(&seq(5000, 200));
        assert!(cc.propose(8).is_empty());
        assert_eq!(cc.resumes(), 0);
        cc.extend(&[999_001, 999_002, 999_003]);
        assert!(cc.propose(8).is_empty());
        assert_eq!(cc.resumes(), 0);
    }

    #[test]
    fn most_recent_candidate_wins_run_tie() {
        let ids = vec![1, 2, 3, 100, 101, 900, 1, 2, 3, 200, 201, 901, 1, 2, 3];
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(2), vec![200, 201]);
        assert_eq!(cc.resumes(), 0);
    }

    #[test]
    fn longer_run_beats_more_recent_candidate() {
        // Older occurrence shares a 5-token run with the tail; the newer
        // occurrence shares only the trigram (preceding token differs).
        let ids = vec![
            7, 8, 1, 2, 3, 111, 112, // older: run 5
            900, 9, 1, 2, 3, 222, 223, // newer: run 3
            901, 7, 8, 1, 2, 3, // tail
        ];
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(2), vec![111, 112]);
    }

    #[test]
    fn extend_indexes_boundary_crossing_trigrams() {
        let src = seq(10, 7);
        let mut cc = ContextCopy::new(&src[0..2]);
        cc.extend(&src[2..]);
        cc.extend(&[]);
        assert_eq!(cc.len(), 7);
        cc.extend(&[900]);
        cc.extend(&[10]);
        cc.extend(&[11, 12]);
        assert_eq!(cc.propose(3), vec![13, 14, 15]);
    }

    #[test]
    fn truncate_rewinds_index_deterministically() {
        let src = seq(10, 7);
        let ids = cat(&[&src, &[900, 901], &src[0..3]]);
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(2), vec![13, 14]);
        cc.truncate(ids.len() - 3); // drop the repeated prefix
        assert!(cc.propose(2).is_empty());
        cc.truncate(999); // beyond len: no-op
        assert_eq!(cc.len(), 9);
        cc.truncate(0);
        assert_eq!(cc.len(), 0);
        assert!(cc.propose(2).is_empty());
        // Rebuild after a full rewind works exactly as before.
        cc.extend(&ids);
        assert_eq!(cc.propose(2), vec![13, 14]);
    }

    #[test]
    fn speculative_reject_then_correction() {
        let src = seq(10, 7);
        let verified = cat(&[&src, &[900, 901]]);
        let mut cc = ContextCopy::new(&verified);
        cc.extend(&[10, 11, 12]); // accepted copy prefix
        assert_eq!(cc.propose(2), vec![13, 14]); // draft
                                                 // Reject the draft: rewind to accepted prefix, add correction.
        cc.truncate(verified.len() + 2);
        cc.extend(&[77, 78]);
        assert!(cc.propose(2).is_empty()); // no stale [13, 14]
                                           // Replaying the accepted prefix reproduces the same draft.
        cc.truncate(verified.len());
        cc.extend(&[10, 11, 12]);
        assert_eq!(cc.propose(2), vec![13, 14]);
        assert_eq!(cc.resumes(), 0);
    }

    #[test]
    fn edit_gap_without_resumed_tokens_proposes_nothing() {
        // No insertion guessing: a long anchor followed only by edit
        // tokens must not fabricate a resumed draft.
        let a = seq(1000, 40);
        let ids = cat(&[&a, &[9000, 9001], &a[0..30], &[5555, 5556, 5557]]);
        let mut cc = ContextCopy::new(&ids);
        assert!(cc.propose(4).is_empty());
        assert_eq!(cc.resumes(), 0);
    }

    #[test]
    fn short_anchor_edit_gap_proposes_nothing() {
        let a = seq(1000, 40);
        let ids = cat(&[&a, &[9000, 9001], &a[0..10], &[5555, 5556, 5557]]);
        let mut cc = ContextCopy::new(&ids);
        assert!(cc.propose(4).is_empty());
        assert_eq!(cc.resumes(), 0);
    }

    #[test]
    fn anchor_beats_recent_decoy_rows() {
        let source = seq(1000, 90);
        let mut cc = ContextCopy::new(&source);
        cc.extend(&[9090; 64]);
        for i in 0..16 {
            cc.extend(&source[40..46]);
            cc.extend(&[9990 + i]);
        }
        cc.extend(&source[..32]);
        cc.extend(&[700, 701]);
        cc.extend(&source[40..46]);
        assert_eq!(cc.propose(5), source[46..51]);
        assert_eq!(cc.resumes(), 1);
        let n = cc.len();
        cc.extend(&[400, 401, 402]);
        cc.truncate(n);
        assert_eq!(cc.propose(5), source[46..51]);
        let mut rebuilt = ContextCopy::new(&cc.ids);
        assert_eq!(rebuilt.propose(5), source[46..51]);
    }

    #[test]
    fn confirmed_resume_after_deletion_local_tier() {
        // Copy A[0..30], edit 2 tokens, resume at A[35..41]:
        // source jump 5 (local) needs 6 confirm tokens; run is 6.
        let a = seq(2000, 60);
        let ids = cat(&[&a, &[9100], &a[0..30], &[7777, 7778], &a[35..41]]);
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(3), vec![2041, 2042, 2043]);
        assert_eq!(cc.resumes(), 1);
        // Same transition alignment: repeatable tokens, counted once.
        assert_eq!(cc.propose(3), vec![2041, 2042, 2043]);
        assert_eq!(cc.resumes(), 1);
    }

    #[test]
    fn confirmed_resume_tight_tier() {
        // Jump 2 (tight) needs 4 confirm tokens; run is exactly 4.
        let a = seq(2000, 60);
        let ids = cat(&[&a, &[9100], &a[0..30], &[8888], &a[32..36]]);
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(2), vec![2036, 2037]);
        assert_eq!(cc.resumes(), 1);
    }

    #[test]
    fn confirmed_resume_wide_tier_and_gating_until_confirm() {
        // Jump 20 (wide) needs 7 confirm tokens.
        let a = seq(2000, 80);
        let gated = cat(&[&a, &[9100], &a[0..30], &[7777, 7778], &a[50..56]]);
        let mut cc = ContextCopy::new(&gated);
        assert!(cc.propose(3).is_empty()); // run 6 < confirm 7
        assert_eq!(cc.resumes(), 0);
        // One more verified resumed token reaches the tier.
        cc.extend(&[a[56]]);
        assert_eq!(cc.propose(3), vec![2057, 2058, 2059]);
        assert_eq!(cc.resumes(), 1);

        let passed = cat(&[&a, &[9100], &a[0..30], &[7777, 7778], &a[50..57]]);
        let mut cc = ContextCopy::new(&passed);
        assert_eq!(cc.propose(2), vec![2057, 2058]);
        assert_eq!(cc.resumes(), 1);
    }

    #[test]
    fn tracked_anchor_from_streaming_extends_drives_resume() {
        // Chunked extends ending on the anchor refresh last_long_anchor,
        // so the resume is found via the tracked path.
        let a = seq(2000, 60);
        let mut cc = ContextCopy::new(&a);
        cc.extend(&[9100]);
        cc.extend(&a[0..30]);
        cc.extend(&[7777, 7778]);
        cc.extend(&a[35..41]);
        assert_eq!(cc.propose(3), vec![2041, 2042, 2043]);
        assert_eq!(cc.resumes(), 1);
    }

    #[test]
    fn second_transition_after_first_resume_counts_again() {
        let a = seq(3000, 100);
        let ids = cat(&[&a, &[9100], &a[0..30], &[7777, 7778], &a[35..41]]);
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(2), vec![a[41], a[42]]);
        assert_eq!(cc.resumes(), 1);
        // Grow the resumed segment past the long-anchor minimum, then
        // edit again and resume after a second jump of 5.
        cc.extend(&a[41..70]);
        cc.extend(&[7779, 7780]);
        cc.extend(&a[75..81]);
        assert_eq!(cc.propose(2), vec![a[81], a[82]]);
        assert_eq!(cc.resumes(), 2);
    }

    #[test]
    fn large_source_jump_is_plain_direct_not_resume() {
        // Jump 60 > wide bound: no resume relationship, but the tail
        // segment still copies directly.
        let a = seq(3000, 100);
        let ids = cat(&[&a, &[9100], &a[0..30], &[7777, 7778], &a[90..97]]);
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(2), vec![a[97], a[98]]);
        assert_eq!(cc.resumes(), 0);
    }

    #[test]
    fn target_gap_over_12_is_plain_direct_not_resume() {
        let a = seq(3000, 80);
        let edit = seq(7777, 13);
        let ids = cat(&[&a, &[9100], &a[0..30], &edit, &a[35..42]]);
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(2), vec![a[42], a[43]]);
        assert_eq!(cc.resumes(), 0);
    }

    #[test]
    fn long_plain_copy_is_not_a_resume() {
        let a = seq(4000, 60);
        let ids = cat(&[&a, &[9000, 9001], &a[0..6]]);
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(3), vec![a[6], a[7], a[8]]);
        assert_eq!(cc.resumes(), 0);
    }

    #[test]
    fn truncate_clears_tracked_anchor_and_replay_recounts() {
        let a = seq(2000, 60);
        let ids = cat(&[&a, &[9100], &a[0..30], &[7777, 7778], &a[35..41]]);
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.propose(2), vec![2041, 2042]);
        assert_eq!(cc.resumes(), 1);
        cc.truncate(cc.len() - 1);
        // One resumed token gone: run 5 < local confirm 6, gated.
        assert!(cc.propose(2).is_empty());
        cc.extend(&[a[40]]);
        assert_eq!(cc.propose(2), vec![2041, 2042]);
        // Rewind cleared the counted alignment, so the replayed
        // transition counts as a new one in the new timeline.
        assert_eq!(cc.resumes(), 2);
    }

    #[test]
    fn repetitive_history_terminates_with_copy() {
        let mut cc = ContextCopy::new(&vec![42u32; 500]);
        assert_eq!(cc.propose(4), vec![42, 42, 42, 42]);
        let mut alt = ContextCopy::new(&[1u32, 2].repeat(250));
        assert_eq!(alt.propose(3), vec![1, 2, 1]);
    }

    #[test]
    fn exact_gap_limit_and_bidirectional_wide_search() {
        let src = seq(3000, 160);
        for cursor in [32, 128] {
            // 80 ends the anchor; search both backward and forward by 48.
            let mut cc = ContextCopy::new(&src);
            cc.extend(&[60000]);
            cc.extend(&src[40..80]);
            cc.extend(&[60001; 12]);
            cc.extend(&src[cursor..cursor + 6]);
            assert!(cc.propose(3).is_empty());
            cc.extend(&[src[cursor + 6]]);
            assert_eq!(cc.propose(3), src[cursor + 7..cursor + 10]);
            assert_eq!(cc.resumes(), 1);
        }
    }

    #[test]
    fn large_history_indexing_and_copy() {
        // 128k unique tokens: the opening block repeated at the tail.
        let mut ids: Vec<u32> = (0..128_000u32).map(|i| 100_000 + i).collect();
        let head: Vec<u32> = ids[0..10].to_vec();
        ids.push(4_000_000_000);
        ids.extend_from_slice(&head);
        let mut cc = ContextCopy::new(&ids);
        assert_eq!(cc.len(), 128_011);
        assert_eq!(
            cc.propose(5),
            vec![100_010, 100_011, 100_012, 100_013, 100_014]
        );
        assert_eq!(cc.resumes(), 0);
    }
}
