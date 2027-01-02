//! Where the code of several writers meets. Each writer's code is held by cursors in the one live document, so the
//! lines of all of them are lines of the same text, and no two bases are ever compared.

use std::collections::{BTreeMap, BTreeSet};

use core_rows::memory::EntityId;

use crate::code_weave::read_stack::graph::Anchor;
use crate::code_weave::weave::{CodeWeave, WeaveError, Woven};

/// Lines `from..to` of a text, from 0, the end out. `from == to` is the place between two lines, where something was
/// put in or taken out.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Stretch {
    pub from: u32,
    pub to: u32,
}

impl Stretch {
    pub fn new(from: u32, to: u32) -> Stretch {
        Stretch {
            from,
            to: to.max(from),
        }
    }

    /// The stretch with one line more at its end, so that two changes that only touch overlap: Git cannot merge the
    /// lines of one beside the lines of the other either.
    pub fn touching(self) -> Stretch {
        Stretch {
            from: self.from,
            to: self.to.saturating_add(1),
        }
    }

    /// The lines that were changed, out of a stretch made by [`Stretch::touching`]: what a reader is shown.
    pub fn changed(self) -> Stretch {
        Stretch {
            from: self.from,
            to: self.to.saturating_sub(1).max(self.from),
        }
    }

    /// As people count: lines from 1, both ends in. A place between two lines reads as the line after it.
    pub fn shown(self) -> (u32, u32) {
        (self.from + 1, self.to.max(self.from + 1))
    }
}

/// The lines one writer holds, each run with the moment its code was first held: sorted, apart, none empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ranges(Vec<(Stretch, u64)>);

impl Ranges {
    /// Runs of any order that may lie over each other. A line is as old as the oldest run over it.
    pub fn of(runs: impl IntoIterator<Item = (Stretch, u64)>) -> Ranges {
        let mut edges: Vec<(u32, bool, u64)> = Vec::new();
        for (run, since) in runs.into_iter().filter(|(run, _)| run.from < run.to) {
            edges.push((run.from, true, since));
            edges.push((run.to, false, since));
        }
        edges.sort_unstable();
        let (mut open, mut found): (BTreeMap<u64, usize>, Vec<(Stretch, u64)>) =
            (BTreeMap::new(), Vec::new());
        for (at, pair) in edges.iter().enumerate() {
            let (line, starts, since) = *pair;
            let held = open.entry(since).or_default();
            if starts {
                *held += 1
            } else {
                *held -= 1
            }
            if *held == 0 {
                open.remove(&since);
            }
            let (Some((oldest, _)), Some((next, ..))) = (open.first_key_value(), edges.get(at + 1))
            else {
                continue;
            };
            if *next == line {
                continue;
            }
            match found.last_mut() {
                Some((run, since)) if run.to == line && since == oldest => run.to = *next,
                _ => found.push((
                    Stretch {
                        from: line,
                        to: *next,
                    },
                    *oldest,
                )),
            }
        }
        Ranges(found)
    }

    pub fn runs(&self) -> &[(Stretch, u64)] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// One stretch of code a writer works on, held by its first and last character since `since`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    pub anchor: Anchor,
    pub since: u64,
}

/// The lines of `file` the held code stands on now, one line more at the end of each run. The age goes with the code:
/// an edit above moves the lines and makes nothing younger. Code nothing is left of holds no line, and code of another
/// file has none here.
pub fn lines_of(weave: &CodeWeave, file: EntityId, held: &[Held]) -> Woven<Ranges> {
    let text = weave
        .read(file, None)
        .ok_or(WeaveError::Unreadable("a file's document"))?
        .text;
    let ends: Vec<usize> = text
        .chars()
        .enumerate()
        .filter(|(_, letter)| *letter == '\n')
        .map(|(at, _)| at)
        .collect();
    let line = |character: usize| ends.partition_point(|end| *end < character) as u32;
    let stands = held
        .iter()
        .filter(|one| one.anchor.file == file)
        .filter_map(|one| Some((one.anchor.span(weave, None)?, one.since)));
    Ok(Ranges::of(stands.map(|((from, to), since)| {
        (Stretch::new(line(from), line(to - 1) + 1).touching(), since)
    })))
}

/// A writer on a file.
#[derive(Clone, Debug)]
pub struct Writer {
    pub id: String,
    /// The change the writer carries, where it is proved to be one and the same as others carry
    /// (`super::provenance`): two copies of one change are no two changes.
    pub change: Option<String>,
    /// `None`: where the code stands is not known (the file is no text).
    pub lines: Option<Ranges>,
    /// The lines of the symbols the writer holds in the merge queue.
    pub holds: Ranges,
}

/// Why one goes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// A symbol hold: the order is binding, and this only repeats it.
    Hold,
    /// Whose code was there first. Advice: nothing waits on it.
    FirstThere,
}

/// Lines more than one writer works on. Writers by their place in the list they were given in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overlap {
    pub lines: Stretch,
    pub first: usize,
    pub by: By,
    pub after: Vec<usize>,
}

/// Where the writers' lines meet, in order of the lines: a run as long as the same writers stand in the same order.
///
/// One sweep over the ends of all runs. On each segment the writers compare themselves with two at most, the first
/// one and the first one that does not carry the first one's change, so nobody is compared with everybody.
pub fn overlaps(writers: &[Writer]) -> Vec<Overlap> {
    // (line, a run starts here, its rank): a hold ranks before every age.
    let mut edges: Vec<(u32, bool, (bool, u64, usize))> = Vec::new();
    for (at, writer) in writers.iter().enumerate() {
        let Some(lines) = &writer.lines else { continue };
        for (held, runs) in [(true, &writer.holds), (false, lines)] {
            for (run, since) in runs.runs() {
                edges.push((run.from, true, (!held, *since, at)));
                edges.push((run.to, false, (!held, *since, at)));
            }
        }
    }
    edges.sort_unstable();
    let mut open: BTreeSet<(bool, u64, usize)> = BTreeSet::new();
    let mut found: Vec<Overlap> = Vec::new();
    for (at, (line, starts, rank)) in edges.iter().enumerate() {
        if *starts {
            open.insert(*rank)
        } else {
            open.remove(rank)
        };
        let Some((next, ..)) = edges.get(at + 1).filter(|(next, ..)| next != line) else {
            continue;
        };
        let Some(first) = open.first() else { continue };
        let change = |at: usize| writers[at].change.as_deref();
        let same = |one: usize, other: usize| {
            one == other || change(one).is_some() && change(one) == change(other)
        };
        // Whoever does not carry the first one's change comes after it. Who does carry it meets the second instead,
        // and comes before that one as the first does.
        let second = open.iter().find(|rank| !same(rank.2, first.2));
        if second.is_none() {
            continue;
        }
        let after: BTreeSet<usize> = open
            .iter()
            .map(|rank| rank.2)
            .filter(|writer| !same(*writer, first.2))
            .collect();
        let lines = Stretch {
            from: *line,
            to: *next,
        };
        let one = Overlap {
            lines,
            first: first.2,
            by: if first.0 { By::FirstThere } else { By::Hold },
            after: after.into_iter().collect(),
        };
        match found.last_mut() {
            Some(last)
                if last.lines.to == *line
                    && (last.first, last.by, &last.after) == (one.first, one.by, &one.after) =>
            {
                last.lines.to = *next
            }
            _ => found.push(one),
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn lines(runs: &[(u32, u32, u64)]) -> Ranges {
        Ranges::of(
            runs.iter()
                .map(|(from, to, since)| (Stretch::new(*from, *to), *since)),
        )
    }

    fn writer(id: &str, runs: &[(u32, u32, u64)]) -> Writer {
        Writer {
            id: id.into(),
            change: None,
            lines: Some(lines(runs)),
            holds: Ranges::default(),
        }
    }

    #[test]
    fn code_weave_changes_that_touch_overlap_and_a_line_between_them_keeps_them_apart() {
        let meet = |a: (u32, u32), b: (u32, u32)| {
            let of = |(from, to): (u32, u32)| {
                let run = Stretch::new(from, to).touching();
                writer("w", &[(run.from, run.to, 1)])
            };
            !overlaps(&[of(a), of(b)]).is_empty()
        };
        assert!(
            meet((0, 3), (3, 6)) && meet((3, 6), (0, 3)),
            "the lines touch"
        );
        assert!(!meet((0, 3), (4, 6)), "one line stands between");
        // Something put in between lines 2 and 3 meets a change of either, and something put in at the same place.
        assert!(meet((3, 3), (2, 3)) && meet((3, 3), (3, 4)) && meet((3, 3), (3, 3)));
        assert!(!meet((3, 3), (1, 2)) && !meet((3, 3), (4, 4)));
        for run in [
            Stretch::new(0, 0),
            Stretch::new(4, 9),
            Stretch::new(u32::MAX - 1, u32::MAX - 1),
        ] {
            assert_eq!(
                run.touching().changed(),
                run,
                "what is shown is what was changed"
            );
        }
        assert_eq!(
            (Stretch::new(4, 9).shown(), Stretch::new(4, 4).shown()),
            ((5, 9), (5, 5))
        );
    }

    #[test]
    fn code_weave_a_hold_goes_before_whoever_was_there_first_and_copies_of_one_change_do_not_meet()
    {
        let (old, mut young) = (writer("old", &[(0, 10, 1)]), writer("young", &[(5, 15, 9)]));
        let first = |writers: &[Writer]| {
            overlaps(writers)
                .into_iter()
                .map(|one| (one.lines, one.first, one.by, one.after))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            first(&[old.clone(), young.clone()]),
            [(Stretch::new(5, 10), 0, By::FirstThere, vec![1])]
        );
        young.holds = lines(&[(7, 9, 0)]);
        assert_eq!(
            first(&[old.clone(), young.clone()]),
            [
                (Stretch::new(5, 7), 0, By::FirstThere, vec![1]),
                (Stretch::new(7, 9), 1, By::Hold, vec![0]),
                (Stretch::new(9, 10), 0, By::FirstThere, vec![1]),
            ]
        );
        young.holds = Ranges::default();
        let copy = |writer: &Writer| Writer {
            change: Some("one change".into()),
            ..writer.clone()
        };
        assert_eq!(first(&[copy(&old), copy(&young)]), []);
        let third = writer("third", &[(8, 9, 20)]);
        assert_eq!(
            first(&[copy(&old), copy(&young), third]),
            [(Stretch::new(8, 9), 0, By::FirstThere, vec![2])]
        );
        let unknown = Writer {
            lines: None,
            ..writer("unknown", &[])
        };
        assert_eq!(
            first(&[old, unknown]),
            [],
            "code whose place is not known is not the whole file"
        );
    }

    fn some_runs() -> impl Strategy<Value = Vec<(u32, u32, u64)>> {
        prop::collection::vec(
            (0u32..24, 0u32..8, 0u64..5).prop_map(|(from, len, since)| (from, from + len, since)),
            0..5,
        )
    }

    proptest! {
        /// The sweep says of every line what looking at every writer on that line says.
        #[test]
        fn code_weave_the_sweep_says_what_every_line_says(all in prop::collection::vec((some_runs(), some_runs(), prop::option::of(0u8..2)), 0..5)) {
            let writers: Vec<Writer> = all.iter().enumerate().map(|(at, (runs, holds, change))| Writer {
                id: at.to_string(),
                change: change.map(|change| change.to_string()),
                lines: Some(lines(runs)),
                holds: lines(holds),
            }).collect();
            let found = overlaps(&writers);
            for pair in found.windows(2) {
                prop_assert!(pair[0].lines.to <= pair[1].lines.from);
            }
            let over = |runs: &[(u32, u32, u64)], line: u32| {
                let here = runs.iter().filter(|(from, to, _)| (*from..*to).contains(&line));
                here.map(|(.., since)| *since).min()
            };
            for line in 0..33 {
                let mut there: Vec<(bool, u64, usize)> = Vec::new();
                for (at, (runs, holds, _)) in all.iter().enumerate() {
                    there.extend(over(holds, line).map(|since| (false, since, at)));
                    there.extend(over(runs, line).map(|since| (true, since, at)));
                }
                there.sort_unstable();
                let wanted = there.first().and_then(|(by_age, _, first)| {
                    let change = &writers[*first].change;
                    let same = |at: usize| {
                        at == *first || writers[at].change.is_some() && writers[at].change == *change
                    };
                    let others = there.iter().map(|(.., at)| *at).filter(|at| !same(*at));
                    let after: BTreeSet<usize> = others.collect();
                    (!after.is_empty()).then(|| (*first, if *by_age { By::FirstThere } else { By::Hold }, after.into_iter().collect::<Vec<_>>()))
                });
                let said = found
                    .iter()
                    .find(|one| (one.lines.from..one.lines.to).contains(&line))
                    .map(|one| (one.first, one.by, one.after.clone()));
                prop_assert_eq!(said, wanted, "line {}", line);
            }
        }
    }
}
