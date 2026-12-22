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

#[cfg(test)]
mod tests {
    use super::*;

    type Never = std::convert::Infallible;

    #[test]
    fn a_summary_stands_only_for_listed_turns_none_covered_twice_and_while_its_check_holds() {
        let listed = [1, 2, 3, 4, 5, 6];
        let summaries = vec![
            ("s1", vec![1, 2]),
            ("s2", vec![2, 3]),
            ("s3", vec![3, 9]),
            ("stale", vec![3]),
            ("s4", vec![4]),
        ];
        let coverage = cover_turns(&listed, summaries, |s| {
            Ok::<_, Never>((*s != "stale").then(|| format!("words of {s}")))
        })
        .unwrap();
        assert_eq!(
            coverage
                .standing
                .iter()
                .map(|(s, _)| *s)
                .collect::<Vec<_>>(),
            vec!["s1", "s4"]
        );
        assert_eq!(coverage.covering, BTreeMap::from([(1, 0), (2, 0), (4, 1)]));
    }

    #[test]
    fn the_plan_never_starts_after_the_latest_summary() {
        let listed = [1, 2, 3, 4, 5, 6];
        let coverage = cover_turns(&listed, vec![("s1", vec![1]), ("s2", vec![4])], |_| {
            Ok::<_, Never>(Some(String::new()))
        })
        .unwrap();
        let (prefix, suffix) = split_plan(&listed, &coverage, |turn| *turn != 3);
        assert_eq!(
            prefix,
            vec![
                PlannedTurn::Covered {
                    turn: 1,
                    summary: 0
                },
                PlannedTurn::Raw(2),
                PlannedTurn::Covered {
                    turn: 4,
                    summary: 1
                }
            ]
        );
        assert_eq!(suffix, vec![5, 6], "turn 3 was not read: it is in neither");
    }

    #[test]
    fn fix_5027_an_actions_log_holds_the_turns_before_the_turn_it_answers() {
        let mut listed = vec![1, 2, 3, 4];
        assert!(cut_before(&mut listed, &3));
        assert_eq!(listed, vec![1, 2]);
        let mut other = vec![1, 2];
        assert!(!cut_before(&mut other, &9));
        assert!(other.is_empty());
    }

    #[test]
    fn fix_5031_a_turn_is_pinned_only_when_one_author_and_the_projection_reads_the_transcript() {
        assert_eq!(
            pin_turn(&[('u', "a"), ('u', "b")], Some("a\nb")),
            Some(('u', "a\nb".to_owned()))
        );
        assert_eq!(pin_turn(&[('u', "a"), ('x', "b")], Some("a\nb")), None);
        assert_eq!(pin_turn(&[('u', "a")], Some("other")), None);
        assert_eq!(pin_turn(&[('u', "")], Some("")), None);
        assert_eq!(pin_turn::<char>(&[], Some("a")), None);
        assert_eq!(pin_turn(&[('u', "a")], None), None);
    }

    fn facts(session: u8, number: u64, open: bool) -> Result<TurnFacts<u8>, Never> {
        Ok(TurnFacts {
            open,
            session: Some(session),
            number: Some(number),
            pinned: Some(("user".to_owned(), format!("t{number}"))),
        })
    }

    #[test]
    fn fix_5029_a_window_is_one_sessions_consecutive_closed_pinned_turns() {
        let run = window_run(vec![
            facts(1, 4, false),
            facts(1, 5, false),
            facts(1, 7, false),
            facts(1, 8, false),
        ])
        .unwrap();
        let (session, turns) = run.expect("a window");
        assert_eq!(session, 1);
        assert_eq!(
            turns,
            vec![
                WindowTurn {
                    number: 4,
                    content: "user: t4".to_owned()
                },
                WindowTurn {
                    number: 5,
                    content: "user: t5".to_owned()
                },
            ]
        );
        let other = window_run(vec![facts(1, 4, false), facts(2, 5, false)])
            .unwrap()
            .expect("a window");
        assert_eq!(
            other.1.len(),
            1,
            "a turn of another session ends the window"
        );
        assert_eq!(
            window_run(vec![facts(1, 4, true)]).unwrap(),
            None,
            "an open first turn gives no window"
        );
    }

    #[test]
    fn the_walk_reads_no_turn_past_the_first_that_fails() {
        let read = std::cell::Cell::new(0);
        let candidates = (0..10).map(|n| {
            read.set(read.get() + 1);
            facts(1, n, n == 2)
        });
        let (_, turns) = window_run(candidates).unwrap().expect("a window");
        assert_eq!(turns.len(), 2);
        assert_eq!(read.get(), 3);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn cover_spans_never_covers_any_position_twice_and_skips_failing_spans(
                len in 0usize..24,
                spans in proptest::collection::vec((0u64..28, 0u64..8, any::<bool>()), 0..16),
            ) {
                let listed: Vec<u64> = (0..len as u64).collect();
                let candidates: Vec<(usize, Vec<u64>)> = spans
                    .iter()
                    .enumerate()
                    .map(|(idx, (from, width, _))| (idx, (*from..=from.saturating_add(*width)).collect()))
                    .collect();
                let (standing, covering) = cover_spans(&listed, candidates, |idx| {
                    Ok::<_, Never>(spans[*idx].2.then_some(*idx))
                }).unwrap();
                let mut seen = BTreeSet::new();
                for (standing_idx, (cand_idx, _)) in standing.iter().enumerate() {
                    let (from, width, ok) = spans[*cand_idx];
                    prop_assert!(ok);
                    for pos in from..=from.saturating_add(width) {
                        prop_assert!(pos < len as u64);
                        prop_assert!(seen.insert(pos), "position {pos} covered twice");
                        prop_assert_eq!(covering.get(&pos), Some(&standing_idx));
                    }
                }
                prop_assert_eq!(seen.len(), covering.len());
            }

            #[test]
            fn hot_policy_bounds_matches_cold_and_hot_partition(len in 0usize..128, hot in 0u64..160) {
                let bounds = hot_policy_bounds(len, hot);
                prop_assert_eq!(bounds.hot_steps, hot);
                if (len as u64) <= hot {
                    prop_assert_eq!(bounds.max_cold_end, None);
                    prop_assert_eq!(bounds.hot_from, 0);
                } else {
                    let last = bounds.max_cold_end.expect("cold positions exist");
                    prop_assert_eq!(bounds.hot_from, last + 1);
                    prop_assert_eq!((len as u64) - bounds.hot_from, hot);
                }
            }
        }
    }
}
