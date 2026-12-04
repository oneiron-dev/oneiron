//! The style numbers of an agent's own text, pure, beside [`crate::signs`]: over the turns of ONE agent, ONE model and
//! ONE window, how many turns, their median length in characters, the share with bold, the share with a list, and the
//! hedges per 10,000 words (a word list that is the Setting `health.style.hedges`). Integers only: shares per mille,
//! a median of an even count rounded half up. Every number is a count or a sort, so the turns' order changes none.
//! A drift is a number that moved past `health.style.drift_per_mille` between the rows of two models of one agent.

use crate::forms::{Moved, StyleNumber, StyleNumbers};
use core_pack_api::base::fingerprint::Id;
use std::collections::{BTreeMap, BTreeSet};

/// One turn of an agent, as the job reads it: who wrote it, under which model, when, and its words (read in the act,
/// never stored).
#[derive(Clone, Copy, Debug)]
pub struct StyledTurn<'a> {
    pub agent: Id,
    pub model: &'a str,
    pub at_s: i64,
    pub text: &'a str,
}

/// One row of numbers: an agent, a model and a window (its start, in seconds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub agent: Id,
    pub model: String,
    pub start_s: i64,
    /// The earliest turn of the row: the rows of one agent are compared in its order.
    pub first_s: i64,
    pub numbers: StyleNumbers,
}

/// A drift: the numbers that moved between the row before and the row after, of two models.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drift {
    pub agent: Id,
    pub before: (String, i64),
    pub after: (String, i64),
    pub moved: Vec<Moved>,
}

/// The numbers of one set of texts.
pub fn numbers<'a>(texts: impl IntoIterator<Item = &'a str>, hedges: &[String]) -> StyleNumbers {
    let hedges: Vec<Vec<String>> = hedges.iter().map(|h| h.split_whitespace().map(word).collect::<Vec<_>>()).filter(|h| !h.is_empty()).collect();
    let (mut lengths, mut bold, mut lists, mut words, mut hedged) = (Vec::new(), 0u64, 0u64, 0u64, 0u64);
    for text in texts {
        lengths.push(text.chars().count() as u64);
        bold += u64::from(has_bold(text));
        lists += u64::from(has_list(text));
        let said: Vec<String> = text.split_whitespace().map(word).collect();
        words += said.len() as u64;
        hedged += hedges.iter().map(|h| said.windows(h.len()).filter(|w| w == h).count() as u64).sum::<u64>();
    }
    let turns = lengths.len() as u64;
    let share = |n: u64| if turns == 0 { 0 } else { (n * 1000 / turns) as u32 };
    StyleNumbers {
        turns: turns as u32,
        median_chars: median(lengths),
        bold_per_mille: share(bold),
        lists_per_mille: share(lists),
        hedges_per_10k_words: if words == 0 { 0 } else { (hedged * 10_000 / words) as u32 },
    }
}

/// The median by sort; of an even count, the mean of the two middle values rounded half up (732.5 reads 733).
pub fn median(mut values: Vec<u64>) -> u64 {
    values.sort_unstable();
    match values.len() {
        0 => 0,
        n if n % 2 == 1 => values[n / 2],
        n => (values[n / 2 - 1] + values[n / 2]).div_ceil(2),
    }
}

/// Markdown bold: a `**` pair with some text between them (`__` is left out: it stands in names of code).
pub fn has_bold(text: &str) -> bool {
    let parts: Vec<&str> = text.split("**").collect();
    (1..parts.len().saturating_sub(1)).step_by(2).any(|i| !parts[i].trim().is_empty())
}

/// A bulleted or numbered list: a line that starts (after its indent) with `- `, `* `, `+ ` or digits and `. ` / `) `.
pub fn has_list(text: &str) -> bool {
    text.lines().map(str::trim_start).any(|line| {
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        ["- ", "* ", "+ "].iter().any(|b| line.starts_with(b)) || (digits > 0 && (line[digits..].starts_with(". ") || line[digits..].starts_with(") ")))
    })
}

/// A word as the hedge list is matched: lower case, without the marks around it.
fn word(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_lowercase()
}

/// The stored rows a style act reads again, within the one ceiling of `at_most` histories in all (the second readings
/// of w4 and w5): each reached row comes with its stored histories (`None`: a row that cannot be counted whole) and
/// is taken in order while the call's own histories (`called`) and those taken stay within the ceiling. A row that
/// would pass it, or cannot be counted whole, is left as it stood; the act refuses only when its own histories pass
/// the ceiling, before this. Answers the histories to read again and the rows left.
pub fn read_again_within<R: Ord>(at_most: usize, called: &BTreeSet<Id>, rows: impl IntoIterator<Item = (R, Option<Vec<Id>>)>) -> (BTreeSet<Id>, BTreeSet<R>) {
    let (mut again, mut left) = (BTreeSet::new(), BTreeSet::new());
    for (row, histories) in rows {
        let Some(histories) = histories else {
            left.insert(row);
            continue;
        };
        let added: BTreeSet<Id> = histories.into_iter().filter(|d| !called.contains(d) && !again.contains(d)).collect();
        if called.len().saturating_add(again.len()).saturating_add(added.len()) > at_most {
            left.insert(row);
        } else {
            again.extend(added);
        }
    }
    (again, left)
}

/// One row per (agent, model, window): turns are put in windows of `window_s` seconds from the epoch. The rows come
/// in the order (agent, first turn, model), the same for the turns in any order.
pub fn windows(turns: &[StyledTurn<'_>], window_s: i64, hedges: &[String]) -> Vec<Window> {
    let window_s = window_s.max(1);
    let mut groups: BTreeMap<(Id, &str, i64), Vec<&StyledTurn<'_>>> = BTreeMap::new();
    for turn in turns {
        groups.entry((turn.agent, turn.model, turn.at_s.div_euclid(window_s) * window_s)).or_default().push(turn);
    }
    let mut rows: Vec<Window> = groups
        .into_iter()
        .map(|((agent, model, start_s), group)| Window {
            agent,
            model: model.to_string(),
            start_s,
            first_s: group.iter().map(|t| t.at_s).min().unwrap_or(start_s),
            numbers: numbers(group.iter().map(|t| t.text), hedges),
        })
        .collect();
    rows.sort_by(|a, b| (a.agent, a.first_s, &a.model, a.start_s).cmp(&(b.agent, b.first_s, &b.model, b.start_s)));
    rows
}

/// The numbers that moved past `drift_per_mille` from `before` to `after`: the median length and the hedges by their
/// change over the older value, per mille; the shares (already per mille) by their difference in points. The count
/// of turns is not a style number.
pub fn moved(before: &StyleNumbers, after: &StyleNumbers, drift_per_mille: i64) -> Vec<Moved> {
    let relative = |a: i64, b: i64| if a == 0 { if b == 0 { 0 } else { 1000 } } else { (b - a).abs() * 1000 / a };
    let pairs = [
        (StyleNumber::MedianChars, before.median_chars as i64, after.median_chars as i64, true),
        (StyleNumber::BoldShare, i64::from(before.bold_per_mille), i64::from(after.bold_per_mille), false),
        (StyleNumber::ListShare, i64::from(before.lists_per_mille), i64::from(after.lists_per_mille), false),
        (StyleNumber::HedgesPer10kWords, i64::from(before.hedges_per_10k_words), i64::from(after.hedges_per_10k_words), true),
    ];
    pairs
        .into_iter()
        .map(|(number, a, b, rel)| Moved { number, before: a, after: b, by_per_mille: if rel { relative(a, b) } else { (b - a).abs() } })
        .filter(|m| m.by_per_mille > drift_per_mille)
        .collect()
}

/// For each agent, each row after a row of ANOTHER model (in the rows' order): the numbers that moved. Rows of one
/// model never make a drift, however far their numbers move.
pub fn drifts(rows: &[Window], drift_per_mille: i64) -> Vec<Drift> {
    rows.windows(2)
        .filter(|pair| pair[0].agent == pair[1].agent && pair[0].model != pair[1].model)
        .filter_map(|pair| {
            let moved = moved(&pair[0].numbers, &pair[1].numbers, drift_per_mille);
            (!moved.is_empty()).then(|| Drift {
                agent: pair[1].agent,
                before: (pair[0].model.clone(), pair[0].start_s),
                after: (pair[1].model.clone(), pair[1].start_s),
                moved,
            })
        })
        .collect()
}
