//! COPY of the old `crates/oneiron/src/edit_distance/myers.rs` (imports changed). The text lane's
//! measuring instrument, a word diff refined to characters, for amendments
//! that arrived with no op log to replay.
//!
//! # When this lane runs
//!
//! r2 pins it as a FALLBACK, never the substrate. An amendment that rode the
//! gated proposal flow has recorded ops, and those see churn — text typed and
//! then retyped — that no endpoint comparison can. Myers runs only when both
//! ends of a window exist and nothing in between does: a human edited the
//! artifact out of band. The precedence itself lives in
//! `super::measure`; nothing here decides
//! when it is chosen.
//!
//! # Three passes
//!
//! 1. **Shortest edit script** — classic Myers O(ND) over INTERNED word ids.
//!    Interned rather than hashed: equal ids mean equal words, so no
//!    collision can make two different words diff as one. Words, not lines:
//!    line breaks are layout, so a script over lines could anchor on a line
//!    that a re-wrap merely produced. Common leading and trailing words are
//!    trimmed first; they are survivors by definition, and the trim is what
//!    keeps a one-word edit inside a 10k-line artifact cheap.
//! 2. **Move pairing** — a source line whose words all left, and whose text
//!    reappears as a line whose words all arrived elsewhere, is one
//!    relocation, not two edits, and is charged the move discount instead of
//!    a fresh delete-plus-insert. A whole run of departed words that arrives
//!    whole as a run elsewhere pairs the same way, so re-wrapping a moved
//!    block keeps its discount. The pair leaves `ins`/`del` entirely and
//!    lands in [`OpsSummary::moved`]. Whole lines and whole runs are the move
//!    units, so a common word deleted inside one passage and typed inside
//!    another is not a move.
//! 3. **Characters inside each changed region** — the changed words are
//!    diffed again character by character (the same Myers walk over
//!    `char`s), so a one-character typo in a long line charges one character,
//!    not the line. Changed regions separated by a run of survivors lighter
//!    than either of them are measured as one region, survivors included, and
//!    a region whose characters barely overlap is a rewrite and is charged
//!    whole (`REWRITE_SIMILARITY_PERCENT`), so coincidental shared letters or
//!    words never discount new text.
//!
//! # Unit and normal form
//!
//! The counts are CHARACTERS of the whitespace-collapsed text, the same unit
//! as the recorded-ops lane: each word weighs its characters, plus one per
//! separator between words. Re-indenting, re-spacing, blank lines and
//! re-wrapping change no word, so they are not edits, alone or next to a
//! real one. Deliberately boring — this lane measures how much a decider
//! changed, not how the text was laid out.
//!
//! # The cap
//!
//! The trace Myers backtracks through costs O(D²) memory, and a Δ is
//! TELEMETRY — no number here is worth an allocation the caller did not
//! choose. Past `MAX_EDIT_SCRIPT` the script is abandoned rather than paid
//! for: the trimmed middle is charged as a whole replacement (an upper bound
//! on the real edit mass), move pairing runs unchanged over it, and
//! [`OpsSummary::approx`] marks the result so a consumer can never read a
//! capped diff as an exact one. Pass 3 keeps the same cap per region.
//!
//! # Scope
//!
//! No generic diff trait and no rename detection. r2 says this lane never
//! becomes the substrate, and the cheapest way to keep that true is to leave
//! it not quite good enough to tempt anyone.

use std::collections::HashMap;
use std::ops::Range;

use super::{OpsSummary, u32_saturating};

/// Cap on the shortest-edit-script length `D`.
///
/// The cap IS the memory bound: the backtrackable trace is `(D + 1)²` cells,
/// so 1024 buys ~4 MiB worst case and an exact script for any amendment short
/// of a wholesale rewrite. Past it the diff degrades to a bound and says so.
const MAX_EDIT_SCRIPT: usize = 1024;

/// One reconstructed diff.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineDiff {
    /// Character counts of the normalized text, with relocated lines
    /// already split out of `ins`/`del` and into `moved`.
    pub ops: OpsSummary,
    /// The pinned `clamp(edit_mass / (len_before + len_after), 0, 1)`.
    pub d_norm: f32,
    /// The lengths of the two normalized texts, in the unit of `ops` (added for the size at a moved weight).
    pub len_before: u32,
    pub len_after: u32,
}

impl LineDiff {
    /// Whether the script hit `MAX_EDIT_SCRIPT`, leaving `ops` an upper
    /// bound rather than an exact count.
    ///
    /// Reads the flag the Δ itself carries, so a serialized Δ and the diff it
    /// came from cannot disagree about whether they are exact.
    #[must_use]
    pub const fn approximate(self) -> bool {
        self.ops.approx
    }
}

/// Measures the edit between two endpoint texts, in characters of their
/// whitespace-collapsed words (see the module docs).
///
/// Never fails: every degenerate input has an honest answer. Two empty texts
/// changed nothing (`d_norm == 0`), a wholly rewritten text scores exactly
/// `1`, and a script too long to build is charged as a replacement and
/// flagged approximate.
///
/// Myers breaks ties between equally short scripts by direction, and once
/// words weigh their characters two such scripts can cost differently (keep
/// the long block and move the short one, or the reverse). Both directions
/// are measured and the cheaper kept, so the score never depends on which
/// text was called `before`.
#[must_use]
pub fn myers_line_diff(before: &str, after: &str) -> LineDiff {
    let forward = one_way_diff(before, after);
    let reverse = one_way_diff(after, before);
    if reverse.d_norm < forward.d_norm {
        LineDiff {
            ops: OpsSummary {
                ins: reverse.ops.del,
                del: reverse.ops.ins,
                ..reverse.ops
            },
            d_norm: reverse.d_norm,
            len_before: reverse.len_after,
            len_after: reverse.len_before,
        }
    } else {
        forward
    }
}

/// [`myers_line_diff`] in one direction, with Myers' own tie-breaking.
fn one_way_diff(before: &str, after: &str) -> LineDiff {
    let words = Words::intern(before, after);
    let (head, tail) = common_affix(&words.before.ids, &words.after.ids);
    let middle = (
        head..words.before.ids.len() - tail,
        head..words.after.ids.len() - tail,
    );
    let script = shortest_edit_script(
        &words.before.ids[middle.0.clone()],
        &words.after.ids[middle.1.clone()],
    );
    let approx = script.is_none();
    let matches: Vec<(usize, usize)> = script
        .unwrap_or_default()
        .into_iter()
        .map(|(x, y)| (x + head, y + head))
        .collect();

    let mut fates = Fates {
        before: vec![Fate::Kept; words.before.ids.len()],
        after: vec![Fate::Kept; words.after.ids.len()],
    };
    fates.before[middle.0.clone()].fill(Fate::Changed);
    fates.after[middle.1.clone()].fill(Fate::Changed);
    for &(x, y) in &matches {
        fates.before[x] = Fate::Kept;
        fates.after[y] = Fate::Kept;
    }
    let moved = pair_moved_lines(&words, &mut fates);

    let after_all = 0..words.after.ids.len();
    let mut ops = OpsSummary {
        ins: 0,
        del: 0,
        kept: words.weight_in(&words.after, &fates.after, after_all, Fate::Kept),
        moved,
        approx,
    };
    for region in changed_regions(&words, &fates, &matches, middle) {
        let inner_kept =
            words.weight_in(&words.after, &fates.after, region.after.clone(), Fate::Kept);
        let chars = char_pass(
            &words.chars_in(&words.before, &fates.before, region.before),
            &words.chars_in(&words.after, &fates.after, region.after),
        );
        ops.ins = ops.ins.saturating_add(chars.ins);
        ops.del = ops.del.saturating_add(chars.del);
        ops.kept = ops
            .kept
            .saturating_sub(inner_kept)
            .saturating_add(chars.kept);
        ops.approx |= chars.approx;
    }
    let (len_before, len_after) = (words.weight_of(&words.before.ids), words.weight_of(&words.after.ids));
    LineDiff { d_norm: ops.d_norm(len_before, len_after), ops, len_before, len_after }
}

// ---------------------------------------------------------------------------
// Normalization + interning + affix trim
// ---------------------------------------------------------------------------

/// Both texts' words as dense ids sharing one table, so the diff and the
/// move pairing compare integers while equality stays EXACT.
struct Words {
    before: Side,
    after: Side,
    /// `weights[id]`: the word's characters plus one for its separator. The
    /// weighing doors count separators between words only, so no weighing
    /// carries a trailing terminator.
    weights: Vec<u32>,
    /// `texts[id]`: the word itself, for the character pass.
    texts: Vec<String>,
}

/// One text as word ids, with the word ranges of its non-blank lines — the
/// unit move pairing relocates.
struct Side {
    ids: Vec<u32>,
    lines: Vec<Range<usize>>,
}

impl Words {
    fn intern(before: &str, after: &str) -> Self {
        let mut table: HashMap<String, u32> = HashMap::new();
        let mut texts: Vec<String> = Vec::new();
        let mut intern = |text: &str| -> Side {
            let mut side = Side {
                ids: Vec::new(),
                lines: Vec::new(),
            };
            for line in text.lines() {
                let start = side.ids.len();
                for word in line.split_whitespace() {
                    let next = u32_saturating(texts.len());
                    side.ids
                        .push(*table.entry(word.to_owned()).or_insert_with_key(|word| {
                            texts.push(word.clone());
                            next
                        }));
                }
                if side.ids.len() > start {
                    side.lines.push(start..side.ids.len());
                }
            }
            side
        };
        let before = intern(before);
        let after = intern(after);
        let weights = texts
            .iter()
            .map(|word| u32_saturating(word.chars().count()).saturating_add(1))
            .collect();
        Self {
            before,
            after,
            weights,
            texts,
        }
    }

    /// The weight of `ids` as a contiguous run: characters plus the
    /// separators between its words, with no trailing terminator.
    fn weight_of(&self, ids: &[u32]) -> u32 {
        let total = ids.iter().fold(0, |total: u32, id| {
            total.saturating_add(self.weights[*id as usize])
        });
        if ids.is_empty() {
            total
        } else {
            total.saturating_sub(1)
        }
    }

    /// The weight of the words in `range` of `side` whose fate is `fate`,
    /// counting separators between words only.
    fn weight_in(&self, side: &Side, fates: &[Fate], range: Range<usize>, fate: Fate) -> u32 {
        let trailing = side
            .ids
            .len()
            .checked_sub(1)
            .is_some_and(|end| range.contains(&end) && fates[end] == fate);
        let total = range
            .filter(|at| fates[*at] == fate)
            .fold(0, |total: u32, at| {
                total.saturating_add(self.weights[side.ids[at] as usize])
            });
        if trailing {
            total.saturating_sub(1)
        } else {
            total
        }
    }

    /// The characters of the words in `range` of `side` that did not move,
    /// with one space between words and none after the text's last word.
    fn chars_in(&self, side: &Side, fates: &[Fate], range: Range<usize>) -> Vec<u32> {
        let last = side.ids.len().checked_sub(1);
        range
            .filter(|at| fates[*at] != Fate::Moved)
            .flat_map(|at| {
                let word = &self.texts[side.ids[at] as usize];
                let trailing = last.is_some_and(|end| at == end);
                word.chars().chain(if trailing { None } else { Some(' ') })
            })
            .map(u32::from)
            .collect()
    }
}

/// What the script did with one word.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// Survived: trimmed as a shared affix or matched by the script.
    Kept,
    /// Left (before side) or arrived (after side).
    Changed,
    /// Left or arrived as part of a move-paired line.
    Moved,
}

/// Every word's fate, by position, on each side.
struct Fates {
    before: Vec<Fate>,
    after: Vec<Fate>,
}

/// How many items the two sequences share at the head and at the tail.
///
/// The head and tail must not overlap on the shorter side, or a repeated run
/// (`a a a` → `a a a a a`) would count the same item as both.
fn common_affix(before: &[u32], after: &[u32]) -> (usize, usize) {
    let prefix = before
        .iter()
        .zip(after)
        .take_while(|(left, right)| left == right)
        .count();
    let budget = before.len().min(after.len()) - prefix;
    let suffix = before
        .iter()
        .rev()
        .zip(after.iter().rev())
        .take(budget)
        .take_while(|(left, right)| left == right)
        .count();
    (prefix, suffix)
}

// ---------------------------------------------------------------------------
// Pass 1 — shortest edit script
// ---------------------------------------------------------------------------

/// Myers' greedy O(ND) walk: the matched `(before, after)` positions in text
/// order, or `None` when `D` passes [`MAX_EDIT_SCRIPT`].
///
/// `trace` holds the frontier as it stood entering each step `d`, packed at
/// offset `d²` because step `d` reaches exactly the `2d + 1` diagonals
/// `-d..=d`. That packing is what makes the cap a real memory bound rather
/// than a promise.
fn shortest_edit_script(before: &[u32], after: &[u32]) -> Option<Vec<(usize, usize)>> {
    let n = i32::try_from(before.len()).ok()?;
    let m = i32::try_from(after.len()).ok()?;
    // Bounded by MAX_EDIT_SCRIPT, so the cast cannot truncate.
    let max_d = MAX_EDIT_SCRIPT.min(before.len() + after.len()) as i32;

    // One guard cell past each end: the greedy rule reads the neighbours of
    // diagonal `k`, and at `|k| == max_d` one of those is off the board. It
    // reads as `0`, which is what the classic seed `v[1] = 0` means anyway.
    let offset = max_d + 1;
    let mut frontier = vec![0i32; (2 * max_d + 3) as usize];
    let mut trace: Vec<i32> = Vec::new();

    for d in 0..=max_d {
        let row = ((offset - d) as usize)..=((offset + d) as usize);
        trace.extend_from_slice(&frontier[row]);
        let mut k = -d;
        while k <= d {
            let mut x = if k == -d
                || (k != d
                    && frontier[(offset + k - 1) as usize] < frontier[(offset + k + 1) as usize])
            {
                frontier[(offset + k + 1) as usize]
            } else {
                frontier[(offset + k - 1) as usize] + 1
            };
            let mut y = x - k;
            while x < n && y < m && before[x as usize] == after[y as usize] {
                x += 1;
                y += 1;
            }
            frontier[(offset + k) as usize] = x;
            if x >= n && y >= m {
                return Some(backtrack(&trace, d, (n, m)));
            }
            k += 2;
        }
    }
    None
}

/// Walks the trace back from the corner the forward pass reached, collecting
/// every diagonal step — a matched pair — in text order.
fn backtrack(trace: &[i32], depth: i32, end: (i32, i32)) -> Vec<(usize, usize)> {
    let mut matches = Vec::new();
    let (mut x, mut y) = end;
    for d in (0..=depth).rev() {
        // Step 0 has one predecessor, the origin, and no edit to charge — the
        // frontier row it would read does not hold the diagonal it would ask
        // for.
        let (prev_x, prev_y) = if d == 0 {
            (0, 0)
        } else {
            predecessor(trace, d, x - y)
        };
        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            matches.push((x as usize, y as usize));
        }
        x = prev_x;
        y = prev_y;
    }
    matches.reverse();
    matches
}

/// Where diagonal `k` at step `d` came from: the neighbour Myers' greedy rule
/// would have extended.
fn predecessor(trace: &[i32], d: i32, k: i32) -> (i32, i32) {
    let start = (d * d) as usize;
    let row = &trace[start..start + (2 * d + 1) as usize];
    let at = |diagonal: i32| row[(diagonal + d) as usize];
    let prev_k = if k == -d || (k != d && at(k - 1) < at(k + 1)) {
        k + 1
    } else {
        k - 1
    };
    let prev_x = at(prev_k);
    (prev_x, prev_x - prev_k)
}

// ---------------------------------------------------------------------------
// Pass 2 — move pairing
// ---------------------------------------------------------------------------

/// Pairs moved text, marks both sides `Moved`, and returns the paired
/// weight: first each line whose words all left against an identical line
/// whose words all arrived, then each remaining run of departed words that
/// arrived whole as a run elsewhere, so a moved block that was also
/// re-wrapped keeps its discount.
///
/// Multiplicity is respected: three departed copies of one line against two
/// arrived copies are two moves and one real deletion. A unit the script
/// kept even one word of is not a candidate, so the discount can only ever
/// apply to content that demonstrably went somewhere else whole.
fn pair_moved_lines(words: &Words, fates: &mut Fates) -> u32 {
    let lines = pair_units(words, fates, &words.before.lines, &words.after.lines);
    let before_runs = changed_runs(&fates.before);
    let after_runs = changed_runs(&fates.after);
    lines.saturating_add(pair_units(words, fates, &before_runs, &after_runs))
}

/// Pairs each `before` unit whose words all left against an identical
/// `after` unit whose words all arrived.
fn pair_units(
    words: &Words,
    fates: &mut Fates,
    before: &[Range<usize>],
    after: &[Range<usize>],
) -> u32 {
    let wholly = |fates: &[Fate], unit: &Range<usize>| {
        fates[unit.clone()]
            .iter()
            .all(|fate| *fate == Fate::Changed)
    };
    let mut departed: HashMap<&[u32], u32> = HashMap::new();
    for unit in before {
        if wholly(&fates.before, unit) {
            *departed.entry(&words.before.ids[unit.clone()]).or_insert(0) += 1;
        }
    }
    let mut paired: HashMap<&[u32], u32> = HashMap::new();
    let mut moved: u32 = 0;
    for unit in after {
        let text = &words.after.ids[unit.clone()];
        if !wholly(&fates.after, unit) {
            continue;
        }
        if let Some(left) = departed.get_mut(text).filter(|left| **left > 0) {
            *left -= 1;
            *paired.entry(text).or_insert(0) += 1;
            fates.after[unit.clone()].fill(Fate::Moved);
            moved = moved.saturating_add(words.weight_of(text));
        }
    }
    for unit in before {
        let text = &words.before.ids[unit.clone()];
        if !wholly(&fates.before, unit) {
            continue;
        }
        if let Some(left) = paired.get_mut(text).filter(|left| **left > 0) {
            *left -= 1;
            fates.before[unit.clone()].fill(Fate::Moved);
        }
    }
    moved
}

/// The maximal runs of `Changed` words, as position ranges.
fn changed_runs(fates: &[Fate]) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    let mut start = None;
    for (at, fate) in fates.iter().enumerate() {
        match (*fate == Fate::Changed, start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                runs.push(from..at);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        runs.push(from..fates.len());
    }
    runs
}

// ---------------------------------------------------------------------------
// Pass 3 — characters inside each changed region
// ---------------------------------------------------------------------------

/// One stretch the character pass measures: word ranges on each side that
/// hold changed words, and any survivors between them.
struct Region {
    before: Range<usize>,
    after: Range<usize>,
    /// The weight of its changed (not moved, not kept) words, both sides.
    changed: u32,
}

/// The script's changed regions in text order, each closed between two runs
/// of survivors.
///
/// A run of survivors lighter than the changed words on either side of it
/// does not separate them: a word two unrelated sentences share by chance
/// joins them into one region, so the rewrite floor in [`char_pass`] judges
/// the whole rewrite rather than its pieces. A long survivor run, or a small
/// edit beside one, keeps its own region.
fn changed_regions(
    words: &Words,
    fates: &Fates,
    matches: &[(usize, usize)],
    middle: (Range<usize>, Range<usize>),
) -> Vec<Region> {
    let mut regions: Vec<Region> = Vec::new();
    let (mut x, mut y) = (middle.0.start, middle.1.start);
    for &(next_x, next_y) in matches.iter().chain([&(middle.0.end, middle.1.end)]) {
        let (before, after) = (x..next_x, y..next_y);
        (x, y) = (next_x + 1, next_y + 1);
        let changed = words
            .weight_in(&words.before, &fates.before, before.clone(), Fate::Changed)
            .saturating_add(words.weight_in(
                &words.after,
                &fates.after,
                after.clone(),
                Fate::Changed,
            ));
        if changed == 0 {
            continue;
        }
        if let Some(last) = regions.last_mut() {
            let between = words.weight_in(
                &words.after,
                &fates.after,
                last.after.end..after.start,
                Fate::Kept,
            );
            if between < last.changed.min(changed) {
                last.before.end = before.end;
                last.after.end = after.end;
                last.changed = last.changed.saturating_add(changed);
                continue;
            }
        }
        regions.push(Region {
            before,
            after,
            changed,
        });
    }
    regions
}

/// Below this share of a region's characters surviving, counted on both
/// sides as `200 · kept / (before + after)`, its character diff is
/// coincidence, not an edit, and the region is charged as rewritten.
///
/// Two unrelated English sentences still share ~40-45% of their characters
/// in order (common letters, spaces); a typo or a reworded clause keeps 70%
/// and more. Without the floor a rewritten line would read as a half-edit,
/// and a full rewrite has to keep scoring `1`. A side that survives WHOLE is
/// never coincidence — text was only added to it, or only removed — so the
/// floor does not apply there.
const REWRITE_SIMILARITY_PERCENT: usize = 60;

/// The character counts of one region.
struct CharCounts {
    ins: u32,
    del: u32,
    kept: u32,
    approx: bool,
}

/// Diffs one region's characters, so a typo in a long line charges the typo
/// rather than the line.
fn char_pass(before: &[u32], after: &[u32]) -> CharCounts {
    let (head, tail) = common_affix(before, after);
    let script = shortest_edit_script(
        &before[head..before.len() - tail],
        &after[head..after.len() - tail],
    );
    let approx = script.is_none();
    let kept = head + tail + script.as_ref().map_or(0, Vec::len);
    let rewritten = kept < before.len().min(after.len())
        && 200 * kept < REWRITE_SIMILARITY_PERCENT * (before.len() + after.len());
    let kept = if rewritten { 0 } else { u32_saturating(kept) };
    CharCounts {
        ins: u32_saturating(after.len()).saturating_sub(kept),
        del: u32_saturating(before.len()).saturating_sub(kept),
        kept,
        approx,
    }
}

/// The cases of the text lane from the old `crates/oneiron/src/edit_distance/delta/tests.rs` (its reconstructed lane is
/// this file), brought with the copy. Two old cases are not brought: `appended_text_charges_only_what_was_added` and
/// `a_rewrapped_move_keeps_its_discount` expect a terminator in the counts that this file's weights (separators between
/// words only) no longer give; see NOTES.md.
#[cfg(test)]
mod tests {
    use super::myers_line_diff;

    const MOVE_DISCOUNT: f32 = super::super::MOVE_DISCOUNT;
    const LONG_LINE: &str = "The quarterly report covers revenue, churn and hiring across all \
        four regions, and it closes with the risks the board asked us to watch before the next \
        planning cycle begins in spring.";

    fn rot13(text: &str) -> String {
        text.chars()
            .map(|c| match c {
                'a'..='z' => (((c as u8 - b'a') + 13) % 26 + b'a') as char,
                'A'..='Z' => (((c as u8 - b'A') + 13) % 26 + b'A') as char,
                _ => c,
            })
            .collect()
    }

    #[test]
    fn a_typo_in_a_long_line_reads_far_below_the_line_replaced() {
        let before = format!("Summary\n{LONG_LINE}\nRegards");
        let typo = myers_line_diff(&before, &before.replacen("revenue", "revenoe", 1)).d_norm;
        let line = myers_line_diff(&before, &before.replacen(LONG_LINE, "Ship the new onboarding flow to every customer by the end of the month.", 1)).d_norm;
        assert!(typo > 0.0 && typo < 0.01, "a typo scored {typo}");
        assert!(typo * 50.0 < line, "typo {typo} is not far below the replaced line {line}");
    }

    #[test]
    fn a_rewritten_line_still_scores_a_full_rewrite() {
        let diff = myers_line_diff(
            "The deploy runs at noon on Fridays and the team reviews the logs afterwards.",
            "Please send the invoice to accounting before the end of the month, thanks.",
        );
        assert_eq!(diff.d_norm, 1.0);
    }

    #[test]
    fn a_layout_only_edit_measures_zero() {
        let before = "The deploy window opens at noon on Fridays, and the on-call\nengineer confirms the rollback plan before anything ships.\n\nQuestions go to the release channel.";
        let rewrapped = "The deploy window opens at noon on Fridays,\nand the on-call engineer confirms the rollback\nplan  before\tanything ships.\n\n\n   Questions go to the   release channel.  \n";
        assert_eq!(myers_line_diff(before, rewrapped).d_norm, 0.0);
        assert!(myers_line_diff(before, &rewrapped.replacen("noon", "midnight", 1)).d_norm > 0.0);
    }

    #[test]
    fn a_moved_paragraph_costs_a_tenth_of_a_replaced_one() {
        let moving = "Pricing stays flat for the first year.\nRenewals follow the standard schedule.";
        let stand_in = rot13(moving);
        let first = "Hi Sam,\nthanks for the call today.";
        let second = "The contract is attached.\nSign it when you are ready.";
        let before = format!("{moving}\n\n{first}\n\n{second}");
        let cut = format!("{first}\n\n{second}");
        let moved = myers_line_diff(&before, &format!("{cut}\n\n{moving}"));
        let swapped = myers_line_diff(&before, &format!("{cut}\n\n{stand_in}"));
        assert_ne!(moved.ops.moved, 0);
        assert_eq!(swapped.ops.moved, 0);
        assert!((moved.d_norm - MOVE_DISCOUNT * swapped.d_norm).abs() < 1e-3, "{} is not {MOVE_DISCOUNT}x {}", moved.d_norm, swapped.d_norm);
    }

    #[test]
    fn a_rewrap_next_to_a_content_edit_charges_only_the_content() {
        for (before, rewrapped, same_breaks) in [
            ("alpha\nbravo\ncharlie", "alpha bravo charlie\nbravo", "alpha\nbravo\ncharlie\nbravo"),
            ("a b\na\nb\nz", "a\nb\na b\nz!", "a b\na\nb\nz!"),
        ] {
            let diff = myers_line_diff(before, rewrapped);
            let oracle = myers_line_diff(before, same_breaks);
            assert_eq!(diff.ops, oracle.ops, "{rewrapped:?}");
            assert_eq!(diff.ops.moved, 0, "{rewrapped:?}");
            assert!(diff.d_norm > 0.0, "{rewrapped:?}");
        }
    }
}
