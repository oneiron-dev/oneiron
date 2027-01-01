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

// The previous occupant of a trigram's bucket doubles as its undo record.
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
/// Upper bound on the length scanned for any one run.
pub const MAX_RUN_SCAN: usize = 256;

// Once a run reaches the ranking cap, its exact length cannot affect the anchor.
const _: () = assert!(RESUME_MINIMUM <= RANK_RUN_CAP && RANK_RUN_CAP <= MAX_RUN_SCAN);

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
    pub fn new(ids: &[u32]) -> Self {
        let mut this = Self {
            ids: Vec::with_capacity(ids.len() + 4096),
            previous: Vec::with_capacity(ids.len() + 4096),
            ..Self::default()
        };
        this.extend(ids);
        this
    }

    /// Append verified tokens, retaining the previous anchor across short edits.
    pub fn extend(&mut self, verified: &[u32]) {
        if !verified.is_empty() {
            self.index(verified);
            if let Some(anchor) = self.long_anchor(self.len()) {
                self.last_long_anchor = Some(anchor);
            }
        }
    }

    fn index(&mut self, verified: &[u32]) {
        self.ids.extend_from_slice(verified);
        if self.ids.len() < 3 {
            return;
        }
        if self.head.is_empty() {
            self.head.resize(
                BUCKETS,
                Link {
                    pos: usize::MAX,
                    tags: 0,
                },
            );
        }
        for p in self.previous.len()..self.ids.len() - 2 {
            self.index_position(p);
        }
    }

    /// The live loop always queries immediately. `propose` itself refreshes
    /// the long anchor on a hit, so don't run the same lookup twice.
    pub(crate) fn extend_and_propose(&mut self, verified: &[u32], width: usize) -> Vec<u32> {
        self.index(verified);
        self.propose(width)
    }

    /// Rewind verified history to `len` tokens (no-op if `len >= len()`).
    /// Removes only the truncated trigram positions from the index and
    /// clears tracked anchor state. `resumes` is cumulative.
    pub fn truncate(&mut self, len: usize) {
        if len >= self.len() {
            return;
        }
        for p in (len.saturating_sub(2)..self.previous.len()).rev() {
            let (key, _) = self.key(p);
            debug_assert_eq!(self.head[key].pos, p);
            self.head[key] = self.previous.pop().unwrap();
        }
        self.ids.truncate(len);
        self.last_long_anchor = None;
        self.counted_resume = None;
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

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

    fn long_anchor(&self, target_end: usize) -> Option<LongAnchor> {
        if target_end < RESUME_MINIMUM {
            return None;
        }
        let (source_end, run) = self.best_match(target_end)?;
        (run >= RESUME_MINIMUM).then_some(LongAnchor {
            target_end,
            source_end,
        })
    }

    fn recover(&mut self, tail_start: usize) -> Option<(usize, usize, bool)> {
        for gap in 0..=MAX_TARGET_GAP {
            let Some(anchor) = self.long_anchor(tail_start.checked_sub(gap)?) else {
                continue;
            };
            if let Some(found) = self.local_alignment(anchor) {
                self.last_long_anchor = Some(anchor);
                return Some(found);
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

    fn best_match(&self, n: usize) -> Option<(usize, usize)> {
        let mut best = None;
        for source_end in self.candidates(n) {
            let mut run = 3;
            while run < RANK_RUN_CAP
                && run < source_end
                && self.ids[n - 1 - run] == self.ids[source_end - 1 - run]
            {
                run += 1;
            }
            // Newest first. At the cap prefer the older tie for its longer continuation.
            if run == RANK_RUN_CAP || best.is_none_or(|(_, longest)| run > longest) {
                best = Some((source_end, run));
            }
        }
        best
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
