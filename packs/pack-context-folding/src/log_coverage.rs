// PORTED FROM crates/oneiron/src/compaction/conversation/log/read_plan.rs, compaction/conversation/window.rs @ fc850abbb26
//! A log's read plan (FIX 5032): which turns its summaries cover and which it reads raw, decided before any raw
//! history is read; and the window a fold may take from the raw turns.
//!
//! A summary stands for its turns when every one of them is listed, none is covered by an earlier summary, and the
//! standing check holds as the reader reads now (its evidence reads to the pins its landing took, its writer's home
//! still stands, its words pass the reader's read). A summary that does not read, is stale, or names a turn the
//! reader does not list covers nothing, and its turns stay raw. The plan never starts after the latest summary: raw
//! turns before the last covered one are part of the prefix; the rest is the suffix the threshold counts and the
//! window is read from. An action's log holds the turns before the person's turn it answers (FIX 5027).
//!
//! A window is the run of turns, from the first, that are complete, pinned (one author, and the projection reads the
//! same words as the transcript: FIX 5031) and in one session, at consecutive places of the log's order there (FIX
//! 5029).
//!
//! Pure: `K` is the caller's key of a turn, `S` of a summary; the reads are the caller's.

use std::collections::{BTreeMap, BTreeSet};

/// The summaries that stand for a plan's listed turns, and the summary that covers each turn they cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coverage<K, S> {
    /// The standing summaries with their words, in the order given.
    pub standing: Vec<(S, String)>,
    /// Each covered turn, by its summary's place in `standing`.
    pub covering: BTreeMap<K, usize>,
}

/// The summaries of `summaries` (each with the turns its evidence names, in summary order) that stand for `listed`
/// turns: each whose turns are all listed and none covered by an earlier one, while `stands` (the standing check,
/// answering the summary's words when it holds) holds.
pub fn cover_turns<K: Ord + Copy, S, E>(
    listed: &[K],
    summaries: impl IntoIterator<Item = (S, Vec<K>)>,
    mut stands: impl FnMut(&S) -> Result<Option<String>, E>,
) -> Result<Coverage<K, S>, E> {
    let mut coverage = Coverage {
        standing: Vec::new(),
        covering: BTreeMap::new(),
    };
    if listed.is_empty() {
        return Ok(coverage);
    }
    let listed: BTreeSet<K> = listed.iter().copied().collect();
    for (summary, turns) in summaries {
        if !turns.iter().all(|turn| listed.contains(turn))
            || turns
                .iter()
                .any(|turn| coverage.covering.contains_key(turn))
        {
            continue;
        }
        let Some(words) = stands(&summary)? else {
            continue;
        };
        for turn in &turns {
            coverage.covering.insert(*turn, coverage.standing.len());
        }
        coverage.standing.push((summary, words));
    }
    Ok(coverage)
}

/// Standing non-overlapping spans over `listed` (oldest/input order wins). Empty spans, spans with
/// duplicate or unlisted positions, spans overlapping an already standing span, and spans rejected
/// by `stands` are skipped so later non-overlapping spans can stand and uncovered positions stay raw.
pub fn cover_spans<K: Ord + Copy, S, V, E>(
    listed: &[K],
    candidates: impl IntoIterator<Item = (S, Vec<K>)>,
    mut stands: impl FnMut(&S) -> Result<Option<V>, E>,
) -> Result<(Vec<(S, V)>, BTreeMap<K, usize>), E> {
    let mut standing = Vec::new();
    let mut covering = BTreeMap::new();
    if listed.is_empty() {
        return Ok((standing, covering));
    }
    let listed: BTreeSet<K> = listed.iter().copied().collect();
    for (item, positions) in candidates {
        if positions.is_empty() {
            continue;
        }
        let unique: BTreeSet<K> = positions.iter().copied().collect();
        if unique.len() != positions.len()
            || !unique.iter().all(|pos| listed.contains(pos))
            || unique.iter().any(|pos| covering.contains_key(pos))
        {
            continue;
        }
        let Some(value) = stands(&item)? else {
            continue;
        };
        let index = standing.len();
        for pos in unique {
            covering.insert(pos, index);
        }
        standing.push((item, value));
    }
    Ok((standing, covering))
}

/// Hot-policy boundaries for a log of `len` positions with `hot_steps` trailing raw positions
/// (shared with `owed_fold::order_over`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotPolicyBounds {
    pub hot_steps: u64,
    /// First position in the hot tail (`0` when `len <= hot_steps`).
    pub hot_from: u64,
    /// Last cold position before the hot tail (`None` when `len <= hot_steps`).
    pub max_cold_end: Option<u64>,
}

/// Derives the hot-policy boundaries for a log of `len` positions under `hot_steps`.
#[must_use]
pub fn hot_policy_bounds(len: usize, hot_steps: u64) -> HotPolicyBounds {
    let len = len as u64;
    if len <= hot_steps {
        HotPolicyBounds {
            hot_steps,
            hot_from: 0,
            max_cold_end: None,
        }
    } else {
        let last = len.saturating_sub(1).saturating_sub(hot_steps);
        HotPolicyBounds {
            hot_steps,
            hot_from: last.saturating_add(1),
            max_cold_end: Some(last),
        }
    }
}

/// An action's log: the listed turns before `before`, the person's turn the action answers (FIX 5027); none when the
/// reader does not list that turn. Answers whether the turn was listed.
pub fn cut_before<K: PartialEq>(listed: &mut Vec<K>, before: &K) -> bool {
    match listed.iter().position(|turn| turn == before) {
        Some(at) => {
            listed.truncate(at);
            true
        }
        None => {
            listed.clear();
            false
        }
    }
}

/// One turn of a plan, up to its last covered turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlannedTurn<K> {
    /// A turn a standing summary covers, with the summary's place: read through the summary's evidence.
    Covered { turn: K, summary: usize },
    /// A turn in a gap between covered turns, read raw.
    Raw(K),
}

/// The plan of `listed` turns under `coverage`: the turns up to and including the last covered one (covered, or raw
/// in a gap), and the raw turns after it. A raw turn the reader did not read (`is_read`) is in neither.
pub fn split_plan<K: Ord + Copy, S>(
    listed: &[K],
    coverage: &Coverage<K, S>,
    is_read: impl Fn(&K) -> bool,
) -> (Vec<PlannedTurn<K>>, Vec<K>) {
    let last_covered = listed
        .iter()
        .rposition(|turn| coverage.covering.contains_key(turn));
    let mut prefix = Vec::new();
    let mut suffix = Vec::new();
    for (at, turn) in listed.iter().enumerate() {
        if let Some(&summary) = coverage.covering.get(turn) {
            prefix.push(PlannedTurn::Covered {
                turn: *turn,
                summary,
            });
        } else if is_read(turn) {
            if last_covered.is_some_and(|last| at < last) {
                prefix.push(PlannedTurn::Raw(*turn));
            } else {
                suffix.push(*turn);
            }
        }
    }
    (prefix, suffix)
}

/// A turn pinned: its one author and the projection's words, when the projection reads exactly the transcript's lines
/// joined by line breaks. `None` when the turn has no line, speaks for more than one author, or the projection
/// refuses it, withholds a message of it or reads other or no words.
pub fn pin_turn<A: PartialEq + Copy>(
    lines: &[(A, &str)],
    projection: Option<&str>,
) -> Option<(A, String)> {
    let (author, _) = *lines.first()?;
    if lines.iter().any(|(other, _)| *other != author) {
        return None;
    }
    let words = projection?;
    let transcript: Vec<&str> = lines.iter().map(|(_, text)| *text).collect();
    (!words.is_empty() && words == transcript.join("\n")).then(|| (author, words.to_owned()))
}

/// What the window walk learns of one candidate turn, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnFacts<S> {
    /// The turn is still open.
    pub open: bool,
    /// The session the turn was witnessed into; `None` when none.
    pub session: Option<S>,
    /// Its place in the log's order within the first turn's session; `None` when it has none.
    pub number: Option<u64>,
    /// Its role and words, when pinned (`pin_turn`).
    pub pinned: Option<(String, String)>,
}

/// One turn of a window: its place and its text as the writer reads it, `role: words`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowTurn {
    pub number: u64,
    pub content: String,
}

/// The window the candidates hold: from the first, while each turn is complete, pinned and in the first one's
/// session, at the next place of the order. The facts are read lazily, one turn at a time, and the walk stops at the
/// first that fails. `None` when not even the first turn qualifies.
pub fn window_run<S: PartialEq, E>(
    candidates: impl IntoIterator<Item = Result<TurnFacts<S>, E>>,
) -> Result<Option<(S, Vec<WindowTurn>)>, E> {
    let mut session: Option<S> = None;
    let mut next: Option<u64> = None;
    let mut turns = Vec::new();
    for facts in candidates {
        let facts = facts?;
        if facts.open {
            break;
        }
        let Some(member) = facts.session else {
            break;
        };
        match &session {
            None => session = Some(member),
            Some(held) if *held != member => break,
            Some(_) => {}
        }
        let Some(number) = facts.number else {
            break;
        };
        if next.is_some_and(|expected| expected != number) {
            break;
        }
        let Some((role, words)) = facts.pinned else {
            break;
        };
        turns.push(WindowTurn {
            number,
            content: format!("{role}: {words}"),
        });
        next = number.checked_add(1);
    }
    Ok(session
        .filter(|_| !turns.is_empty())
        .map(|session| (session, turns)))
}
