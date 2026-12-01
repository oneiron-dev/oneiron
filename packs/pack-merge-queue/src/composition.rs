// PORTED FROM crates/oneiron/src/merge_queue/composition.rs @ fc850abbb26
//! Line composition of disjoint changes of one file, from one verified base (FIX 4360).
//! Each proposal is kept as its runs of changed base lines; a later proposal's runs are added to the bytes the
//! earlier ones staged, never its whole file over theirs. Composition only lets a check see the combined file; it
//! never says the combined program is valid.
//! Rules over values: no row, no view, no clock and no Setting inside.

use std::ops::Range;

/// The most edits the line diff of one proposal searches for. Past it the proposal is one run from its first
/// changed line to its last: coarser runs only refuse more, they never compose a wrong file.
const DIFF_EDIT_CEILING: usize = 1024;

/// One proposal's changed run: base lines `start..end` become `replacement`. An insertion has `start == end`; a
/// deletion replaces the lines with no bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ChangedRun {
    start: usize,
    end: usize,
    replacement: Vec<u8>,
}

impl ChangedRun {
    fn is_insertion(&self) -> bool {
        self.start == self.end
    }

    /// The conservative overlap rule: nonempty base ranges overlap when their interiors meet (ranges that share
    /// only an endpoint do not); two insertions overlap at one gap; an insertion overlaps a range it lies in or on
    /// either boundary of. Identical changes overlap too, so no authored change is dropped.
    fn overlaps(&self, other: &Self) -> bool {
        match (self.is_insertion(), other.is_insertion()) {
            (true, true) => self.start == other.start,
            (true, false) => other.start <= self.start && self.start <= other.end,
            (false, true) => self.start <= other.start && other.start <= self.end,
            (false, false) => self.start < other.end && other.start < self.end,
        }
    }
}

/// What one more proposal composes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposedFile {
    /// The composed bytes.
    pub bytes: Vec<u8>,
    /// Whether the one span that turns the staged bytes into the composed bytes meets an earlier proposal's
    /// changed text.
    pub covers_earlier: bool,
}

/// One path's proposals, composed from one base in batch order.
#[derive(Clone, Debug)]
pub struct LineComposition {
    base: Vec<u8>,
    /// The byte offset each base line starts at, then the base's length.
    line_starts: Vec<usize>,
    /// Every composed proposal's runs, in base order; no two overlap.
    runs: Vec<ChangedRun>,
}

impl LineComposition {
    /// The composition of one proposal's `postimage` over `base`. `None` when either is not UTF-8 text or the
    /// postimage changes nothing.
    pub fn new(base: &[u8], postimage: &[u8]) -> Option<LineComposition> {
        std::str::from_utf8(base).ok()?;
        let mut line_starts = vec![0];
        line_starts.extend(base.iter().enumerate().filter(|(_, byte)| **byte == b'\n').map(|(at, _)| at + 1));
        if line_starts.last() != Some(&base.len()) {
            line_starts.push(base.len());
        }
        let mut composition = LineComposition { base: base.to_vec(), line_starts, runs: Vec::new() };
        composition.compose(base, postimage)?;
        Some(composition)
    }

    /// The verified base every composed proposal names.
    pub fn base(&self) -> &[u8] {
        &self.base
    }

    /// The bytes composed so far.
    pub fn output(&self) -> Vec<u8> {
        self.render(&self.runs)
    }

    /// Adds one more proposal's changed lines to the `staged` bytes. `None` (and nothing changes) when the
    /// postimage is not UTF-8 or changes nothing, a run overlaps an earlier one, or `staged` is not what the
    /// composition holds; in that order.
    pub fn compose(&mut self, staged: &[u8], postimage: &[u8]) -> Option<ComposedFile> {
        std::str::from_utf8(postimage).ok()?;
        let added = self.changed_runs(postimage);
        if added.is_empty() || added.iter().any(|run| self.overlaps_kept(run)) {
            return None;
        }
        if self.output() != staged {
            return None;
        }
        let mut runs = self.runs.clone();
        runs.extend(added);
        runs.sort_by_key(|run| (run.start, run.end));
        let bytes = self.render(&runs);
        let covers_earlier = self.covers_earlier(staged, &bytes);
        self.runs = runs;
        Some(ComposedFile { bytes, covers_earlier })
    }

    /// Whether `run` overlaps a kept run. Kept runs are sorted and pairwise apart, so their ends ascend too: a
    /// search finds the first that could meet `run`, and only runs touching its span are looked at.
    fn overlaps_kept(&self, run: &ChangedRun) -> bool {
        let first = self.runs.partition_point(|kept| kept.end < run.start);
        self.runs[first..].iter().take_while(|kept| kept.start <= run.end).any(|kept| kept.overlaps(run))
    }

    fn line_count(&self) -> usize {
        self.line_starts.len() - 1
    }

    /// Base lines `from..to` as one byte span.
    fn base_span(&self, from: usize, to: usize) -> &[u8] {
        &self.base[self.line_starts[from]..self.line_starts[to]]
    }

    /// The runs `base -> postimage` changes, by a shortest line diff (Myers) with line terminators kept. A run is
    /// one maximal changed stretch, not a display hunk with context lines.
    fn changed_runs(&self, postimage: &[u8]) -> Vec<ChangedRun> {
        let base: Vec<&[u8]> = (0..self.line_count()).map(|line| self.base_span(line, line + 1)).collect();
        let lines: Vec<&[u8]> = postimage.split_inclusive(|byte| *byte == b'\n').collect();
        let prefix = base.iter().zip(&lines).take_while(|(a, b)| a == b).count();
        let suffix = base[prefix..].iter().rev().zip(lines[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();
        let (old, new) = (&base[prefix..base.len() - suffix], &lines[prefix..lines.len() - suffix]);
        if old.is_empty() && new.is_empty() {
            return Vec::new();
        }
        let moves = shortest_edit(old, new).unwrap_or_else(|| vec![(0, 0, old.len(), new.len())]);
        let mut runs: Vec<ChangedRun> = Vec::new();
        let mut last_end = None;
        for (from_old, from_new, to_old, to_new) in moves {
            let added = new[from_new..to_new].concat();
            match runs.last_mut() {
                Some(run) if last_end == Some((from_old, from_new)) => {
                    run.end = prefix + to_old;
                    run.replacement.extend_from_slice(&added);
                }
                _ => runs.push(ChangedRun { start: prefix + from_old, end: prefix + to_old, replacement: added }),
            }
            last_end = Some((to_old, to_new));
        }
        runs
    }

    /// The base with `runs`, sorted and disjoint, applied in base order.
    fn render(&self, runs: &[ChangedRun]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.base.len());
        let mut at = 0;
        for run in runs {
            bytes.extend_from_slice(self.base_span(at, run.start));
            bytes.extend_from_slice(&run.replacement);
            at = run.end;
        }
        bytes.extend_from_slice(self.base_span(at, self.line_count()));
        bytes
    }

    /// Whether the one span between `staged` and `composed` (common leading and trailing Unicode scalars cut, the
    /// span counted in the staged text) meets text an earlier proposal wrote. An earlier deletion left no text.
    fn covers_earlier(&self, staged: &[u8], composed: &[u8]) -> bool {
        if self.runs.is_empty() {
            return false;
        }
        let (Ok(staged), Ok(composed)) = (std::str::from_utf8(staged), std::str::from_utf8(composed)) else {
            return true;
        };
        let (old_len, new_len) = (staged.chars().count(), composed.chars().count());
        let prefix = staged.chars().zip(composed.chars()).take_while(|(a, b)| a == b).count();
        let suffix = staged.chars().rev().zip(composed.chars().rev()).take_while(|(a, b)| a == b).count();
        let span = prefix..old_len - suffix.min(old_len - prefix).min(new_len - prefix);
        self.scalar_regions().iter().any(|region| !region.is_empty() && region.start < span.end && span.start < region.end)
    }

    /// Each composed run's replacement as a Unicode scalar range of the output.
    fn scalar_regions(&self) -> Vec<Range<usize>> {
        let scalars = |bytes: &[u8]| bytes.iter().filter(|byte| (**byte & 0xC0) != 0x80).count();
        let mut regions = Vec::with_capacity(self.runs.len());
        let (mut offset, mut at) = (0, 0);
        for run in &self.runs {
            offset += scalars(self.base_span(at, run.start));
            let length = scalars(&run.replacement);
            regions.push(offset..offset + length);
            offset += length;
            at = run.end;
        }
        regions
    }
}

/// The non-diagonal moves of a shortest edit script from `old` to `new` (Myers, greedy forward search), in order,
/// each as `(old, new)` before and after it; `None` past [`DIFF_EDIT_CEILING`] edits. Memory grows with the
/// square of the edits found, never with the lines.
fn shortest_edit(old: &[&[u8]], new: &[&[u8]]) -> Option<Vec<(usize, usize, usize, usize)>> {
    let (n, m) = (old.len() as isize, new.len() as isize);
    let bound = DIFF_EDIT_CEILING.min(old.len() + new.len()) as isize;
    let at = |k: isize| (k + bound + 1) as usize;
    let mut v = vec![0_isize; 2 * bound as usize + 3];
    // `trace[d]` holds `v` over diagonals `-d..=d` as it stood before step `d`.
    let mut trace: Vec<Vec<isize>> = Vec::new();
    for d in 0..=bound {
        trace.push(v[at(-d)..=at(d)].to_vec());
        for k in (-d..=d).step_by(2) {
            let mut x = if k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]) { v[at(k + 1)] } else { v[at(k - 1)] + 1 };
            let mut y = x - k;
            while x < n && y < m && old[x as usize] == new[y as usize] {
                (x, y) = (x + 1, y + 1);
            }
            v[at(k)] = x;
            if x >= n && y >= m {
                return Some(backtrack(&trace, n, m));
            }
        }
    }
    None
}

/// The moves of the path [`shortest_edit`] found, read back from its trace.
fn backtrack(trace: &[Vec<isize>], n: isize, m: isize) -> Vec<(usize, usize, usize, usize)> {
    let (mut x, mut y) = (n, m);
    let mut moves = Vec::new();
    for (d, v) in trace.iter().enumerate().skip(1).rev() {
        let d = d as isize;
        let k = x - y;
        let of = |k: isize| v[(k + d) as usize];
        let previous_k = if k == -d || (k != d && of(k - 1) < of(k + 1)) { k + 1 } else { k - 1 };
        let previous_x = of(previous_k);
        let previous_y = previous_x - previous_k;
        while x > previous_x && y > previous_y {
            (x, y) = (x - 1, y - 1);
        }
        moves.push((previous_x as usize, previous_y as usize, x as usize, y as usize));
        (x, y) = (previous_x, previous_y);
    }
    moves.reverse();
    moves
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn text(lines: &[&str]) -> Vec<u8> {
        lines.iter().map(|line| format!("{line}\n")).collect::<String>().into_bytes()
    }

    #[test]
    fn disjoint_changes_of_one_file_compose_from_one_base_fix_4360() {
        let base = text(&["a", "b", "c", "d", "e"]);
        let first = text(&["A", "b", "c", "d", "e"]);
        let second = text(&["a", "b", "c", "d", "E"]);
        let mut composition = LineComposition::new(&base, &first).expect("a text change composes");
        assert_eq!(composition.output(), first);
        let composed = composition.compose(&first, &second).expect("a disjoint change composes");
        assert_eq!(composed.bytes, text(&["A", "b", "c", "d", "E"]));
        assert!(!composed.covers_earlier);
        assert_eq!(composition.output(), composed.bytes);
    }

    #[test]
    fn an_overlap_a_foreign_staged_file_or_no_change_refuses_and_changes_nothing() {
        let base = text(&["a", "b", "c"]);
        let first = text(&["a", "B", "c"]);
        let mut composition = LineComposition::new(&base, &first).expect("composes");
        // The same line changed again, an insertion on the boundary of a changed line, an identical change.
        assert_eq!(composition.compose(&first, &text(&["a", "X", "c"])), None);
        assert_eq!(composition.compose(&first, &text(&["a", "new", "b", "c"])), None);
        assert_eq!(composition.compose(&first, &first), None);
        // Staged bytes that are not what the composition holds.
        assert_eq!(composition.compose(&base, &text(&["a", "b", "C"])), None);
        // Nothing changed, and bytes that are not UTF-8.
        assert_eq!(composition.compose(&first, &base), None);
        assert_eq!(composition.compose(&first, &[0xff, b'\n']), None);
        assert!(LineComposition::new(&[0xff], &base).is_none());
        assert!(LineComposition::new(&base, &base).is_none());
        assert_eq!(composition.output(), first);
    }

    #[test]
    fn adjacent_ranges_compose_and_a_span_over_earlier_text_is_marked() {
        let base = text(&["a", "b", "c", "d"]);
        let first = text(&["a", "B", "c", "d"]);
        let mut composition = LineComposition::new(&base, &first).expect("composes");
        let composed = composition.compose(&first, &text(&["a", "b", "C", "d"])).expect("ranges that share an endpoint compose");
        assert_eq!(composed.bytes, text(&["a", "B", "C", "d"]));
        // "B\n" ends where "C" begins: the one span "c" -> "C" starts right after the earlier text, so it does not meet it.
        assert!(!composed.covers_earlier);
        // The earlier change wrote "a" over "b"; deleting the first "a" is one span over the earlier line's text.
        let base = text(&["a", "b", "c"]);
        let first = text(&["a", "a", "c"]);
        let mut composition = LineComposition::new(&base, &first).expect("composes");
        let composed = composition.compose(&first, &text(&["b", "c"])).expect("a deletion beside it composes");
        assert_eq!(composed.bytes, text(&["a", "c"]));
        assert!(composed.covers_earlier);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        /// The line diff is exact and shortest: one proposal over its base gives its postimage with the fewest changed lines.
        #[test]
        fn one_proposal_over_its_base_gives_its_postimage_by_a_shortest_diff(
            base in proptest::collection::vec(0_u8..4, 0..24),
            post in proptest::collection::vec(0_u8..4, 0..24),
        ) {
            let render = |lines: &[u8]| lines.iter().map(|line| format!("l{line}\n")).collect::<String>().into_bytes();
            // The fewest lines deleted and inserted, by the longest common subsequence.
            let mut common = vec![vec![0_usize; post.len() + 1]; base.len() + 1];
            for i in (0..base.len()).rev() {
                for j in (0..post.len()).rev() {
                    common[i][j] = if base[i] == post[j] { common[i + 1][j + 1] + 1 } else { common[i + 1][j].max(common[i][j + 1]) };
                }
            }
            let fewest = base.len() + post.len() - 2 * common[0][0];
            let (base, post) = (render(&base), render(&post));
            match LineComposition::new(&base, &post) {
                Some(composition) => {
                    prop_assert_eq!(composition.output(), post);
                    let edits: usize = composition.runs.iter().map(|run| run.end - run.start + run.replacement.split_inclusive(|byte| *byte == b'\n').count()).sum();
                    prop_assert_eq!(edits, fewest, "the line diff is a shortest one");
                }
                None => prop_assert_eq!(base, post),
            }
        }

        /// Changes on lines two apart compose in either order to the same file, holding both.
        #[test]
        fn disjoint_line_changes_compose_in_any_order(lines in 4_usize..30, first in 0_usize..30, gap in 2_usize..10) {
            let first = first % lines;
            let second = (first + gap) % lines;
            prop_assume!(first.abs_diff(second) >= 2);
            let base: Vec<String> = (0..lines).map(|line| format!("line {line}")).collect();
            let change = |at: usize| { let mut copy = base.clone(); copy[at] = format!("changed {at}"); copy };
            let bytes = |lines: &[String]| text(&lines.iter().map(String::as_str).collect::<Vec<_>>());
            let mut both = base.clone();
            both[first] = format!("changed {first}");
            both[second] = format!("changed {second}");
            for (one, two) in [(first, second), (second, first)] {
                let mut composition = LineComposition::new(&bytes(&base), &bytes(&change(one))).expect("composes");
                let composed = composition.compose(&bytes(&change(one)), &bytes(&change(two))).expect("disjoint");
                prop_assert_eq!(&composed.bytes, &bytes(&both));
            }
        }
    }
}
