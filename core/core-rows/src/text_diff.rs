//! What differs between two texts, as runs of characters to replace: pure functions over the two texts, for every
//! place that is given a whole new text and writes only what it changed (a pack's edit of a document, the text of
//! a block of its layout, a change taken back). Nothing here reads or writes a row.

/// The smallest ONE change that turns `base` into `text`: the characters `start..end` of `base` (Unicode scalars)
/// are replaced by the answer's text. Two passes, each over the shorter text at most; the core makes the change.
pub fn smallest_change(base: &str, text: &str) -> (usize, usize, String) {
    let (base, text): (Vec<char>, Vec<char>) = (base.chars().collect(), text.chars().collect());
    let (prefix, suffix) = common_ends(&base, &text);
    let insert = text[prefix..text.len() - suffix].iter().collect();
    (prefix, base.len() - suffix, insert)
}

/// How many characters `a` and `b` share at their start, and at their end after it.
fn common_ends(a: &[char], b: &[char]) -> (usize, usize) {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let ends = a[prefix..].iter().rev().zip(b[prefix..].iter().rev());
    (prefix, ends.take_while(|(x, y)| x == y).count())
}

/// The most characters a whole text's diff takes out and puts in together; past it the diff is not finished
/// (DOCED-I4: a caller keeps the whole text or makes the one smallest change, never a partly found diff). Its trace
/// holds about the square of this many numbers.
pub const DIFF_CHANGED_CHARACTERS: usize = 2048;

/// One run a whole text changed: the characters `base.0..base.1` of the base are replaced by the characters
/// `text.0..text.1` of the new text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedRun {
    pub base: (usize, usize),
    pub text: (usize, usize),
}

/// The runs that differ between `base` and `text` (Unicode scalars), each its own change, with every unchanged run
/// between them left as it is (the shortest edit script, Myers 1986, after the common ends are cut). `None` when
/// more than [`DIFF_CHANGED_CHARACTERS`] would change: the diff is not finished.
pub fn changed_runs(base: &str, text: &str) -> Option<Vec<ChangedRun>> {
    let (a, b): (Vec<char>, Vec<char>) = (base.chars().collect(), text.chars().collect());
    let (prefix, suffix) = common_ends(&a, &b);
    let (a, b) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let (n, m) = (a.len() as isize, b.len() as isize);
    let bound = (a.len() + b.len()).min(DIFF_CHANGED_CHARACTERS) as isize;
    let off = bound + 1;
    let mut v = vec![0isize; 2 * bound as usize + 3];
    // `trace[d]`: the furthest x of each diagonal -d-1..=d+1 before round d.
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'rounds: for d in 0..=bound {
        trace.push(v[(off - d - 1) as usize..=(off + d + 1) as usize].to_vec());
        for k in (-d..=d).step_by(2) {
            let (left, right) = (v[(off + k - 1) as usize], v[(off + k + 1) as usize]);
            let down = k == -d || (k != d && left < right);
            let mut x = if down { right } else { left + 1 };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                (x, y) = (x + 1, y + 1);
            }
            v[(off + k) as usize] = x;
            if x >= n && y >= m {
                found = Some(d);
                break 'rounds;
            }
        }
    }
    found?;
    // Back from the end: each round is one character taken out (a step right) or put in (a step down).
    let (mut x, mut y, mut steps) = (n, m, Vec::new());
    for d in (1..trace.len() as isize).rev() {
        let at = |k: isize| trace[d as usize][(k + d + 1) as usize];
        let k = x - y;
        let down = k == -d || (k != d && at(k - 1) < at(k + 1));
        let prev_k = if down { k + 1 } else { k - 1 };
        let prev_x = at(prev_k);
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            (x, y) = (x - 1, y - 1);
        }
        steps.push((prev_x as usize, prev_y as usize, x == prev_x));
        (x, y) = (prev_x, prev_y);
    }
    // Each step taken out or put in joins the run it touches: a run is closed by an unchanged character.
    let mut runs: Vec<ChangedRun> = Vec::new();
    for (x, y, put_in) in steps.into_iter().rev() {
        let (x, y) = (x + prefix, y + prefix);
        let (base_end, text_end) = if put_in { (x, y + 1) } else { (x + 1, y) };
        match runs.last_mut() {
            Some(run) if run.base.1 == x && run.text.1 == y => {
                (run.base.1, run.text.1) = (base_end, text_end);
            }
            _ => runs.push(ChangedRun {
                base: (x, base_end),
                text: (y, text_end),
            }),
        }
    }
    Some(runs)
}

/// The runs that differ between `base` and `text`, none of them parting a word: two that stand in one word are one run,
/// with the letters between them. Where the whole diff is not found, the one smallest change. For a text that two
/// writers change at one moment: the runs of both are put together, and each word stays one of theirs.
pub fn changed_words(base: &str, text: &str) -> Vec<ChangedRun> {
    let Some(runs) = changed_runs(base, text) else {
        let (from, to, insert) = smallest_change(base, text);
        let text = (from, from + insert.chars().count());
        let base = (from, to);
        return vec![ChangedRun { base, text }];
    };
    let letters: Vec<char> = base.chars().collect();
    let mut words: Vec<ChangedRun> = Vec::new();
    for run in runs {
        match words.last_mut() {
            Some(word)
                if !letters[word.base.1..run.base.0]
                    .iter()
                    .any(|c| c.is_whitespace()) =>
            {
                (word.base.1, word.text.1) = (run.base.1, run.text.1);
            }
            _ => words.push(run),
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Few letters in short words, so that much of two texts is the same.
    const TEXT: &str = "([a-c]{0,3}[ \n]){0,5}[a-c]{0,3}";

    proptest! {
        /// The runs put into the old text make the new one, and between two of them a word of it ends.
        #[test]
        fn the_changed_words_make_the_new_text_and_part_no_word(base in TEXT, text in TEXT) {
            let old: Vec<char> = base.chars().collect();
            let new: Vec<char> = text.chars().collect();
            let mut made = String::new();
            let mut before = None;
            for run in changed_words(&base, &text) {
                let kept = &old[before.unwrap_or(0)..run.base.0];
                prop_assert!(before.is_none() || kept.iter().any(|c| c.is_whitespace()));
                made.extend(kept);
                made.extend(&new[run.text.0..run.text.1]);
                before = Some(run.base.1);
            }
            made.extend(&old[before.unwrap_or(0)..]);
            prop_assert_eq!(made, text);
        }
    }
}
