// PORTED FROM crates/oneiron/src/failure_ladder/impact.rs @ fc850abbb26
// Also: crates/oneiron/src/failure_ladder/custom_review.rs (the grouping by class).
//! The residue: open repairs ranked by the work they block. One parked run blocking a chain of tasks sits above
//! fifty copies of a cosmetic complaint. The order is computed at read time from what the records prove; a part no
//! record proves scores nothing and carries a marker that says why. How many proposals or complaints a source drew,
//! and their taxonomy, never count. And the review of one's own agents' failures, grouped by class.

use crate::diagnostic::Refused;
use core_pack_api::base::fingerprint::Id;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// Ceiling in code on the dependency edges one walk reads (new: the old walk read every edge, with no bound; the
/// edges are rows others wrote). Set far above any real chain of tasks.
pub const MAX_WALK_EDGES: usize = 1_000_000;

/// What a residue row is about: the one source its open repairs were filed for. Ids of different kinds are never
/// one source. The derived order (case, report, issue, unproved; then the id) is the last tie-break.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResidueSource {
    Case(Id),
    Report(Id),
    Issue(Id),
    /// An open proposal no record proves a source for, by its own id; its marker says why.
    Unproved(Id),
}

impl ResidueSource {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Case(_) => "case",
            Self::Report(_) => "report",
            Self::Issue(_) => "issue",
            Self::Unproved(_) => "unproved",
        }
    }
}

/// A task as its own row reads now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    /// No ending recorded: still to finish.
    Unfinished,
    /// Ended; only a completion is a success.
    Ended { success: bool },
    /// No task row reads at the id: unknown, and never a success.
    Unknown,
}

/// What a row's records prove of its impact. Unknown impact proves nothing and scores zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImpactScore {
    /// The source is no success and at least one unfinished task waits on it through a recorded edge.
    pub chain: bool,
    /// The distinct unfinished tasks that wait on it, directly or through other unfinished tasks.
    pub dependents: u64,
    /// Its try holds a parked run, or its task reports stuck.
    pub parked_or_stuck: bool,
}

impl ImpactScore {
    /// The keys in the order the ranking compares them.
    pub const fn key(self) -> (bool, u64, bool) {
        (self.chain, self.dependents, self.parked_or_stuck)
    }
}

/// Why a part of a row is unproved: its marker and its explanation (the old `Gap`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unproved {
    ClaimBodyMissing,
    SourceUnproved,
    SourceRowMissing,
    NoAttempt,
    AttemptMissing,
    ParkUnreadable,
    NoTask,
    TaskMissing,
    DependentUnknown,
    EdgesUnreadable,
}

impl Unproved {
    pub const fn marker(self) -> &'static str {
        self.parts().0
    }

    pub const fn explanation(self) -> &'static str {
        self.parts().1
    }

    const fn parts(self) -> (&'static str, &'static str) {
        match self {
            Self::ClaimBodyMissing => (
                "claim_body_missing",
                "The open proposal's body is gone, so no record says which source it was filed for.",
            ),
            Self::SourceUnproved => (
                "source_unproved",
                "No record names this proposal as the repair of the source its body cites.",
            ),
            Self::SourceRowMissing => (
                "source_row_missing",
                "The case, report or issue the proposal was filed for has no readable row.",
            ),
            Self::NoAttempt => (
                "no_attempt",
                "No recorded link binds the source to a try; a search is never read as a task.",
            ),
            Self::AttemptMissing => (
                "attempt_missing",
                "The try the source names has no stored row.",
            ),
            Self::ParkUnreadable => (
                "park_unreadable",
                "The try's parked row could not be read, so no park is proved.",
            ),
            Self::NoTask => (
                "no_task",
                "No record binds the source to a task, so no dependency is proved.",
            ),
            Self::TaskMissing => (
                "task_missing",
                "The source's task has no task row: it counts as no success.",
            ),
            Self::DependentUnknown => (
                "dependent_unknown",
                "A recorded edge names a waiting task with no task row; it is not counted.",
            ),
            Self::EdgesUnreadable => (
                "edges_unreadable",
                "This task's recorded edges could not be read, so what waits on it is not counted.",
            ),
        }
    }
}

/// One recorded "blocked by" edge the walk read: `dependent` waits on `blocker`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DependencyEdge {
    pub dependent: Id,
    pub blocker: Id,
    pub recorded_at: u64,
    /// Only an unfinished waiting task counts, and the walk goes on only through it.
    pub dependent_state: TaskState,
    pub blocker_state: TaskState,
}

/// The reads a walk needs, answered by the caller from the rows its view gives. `None` is "could not be read".
pub trait TaskGraph {
    /// The tasks that wait on `task`, each with its edge's time.
    fn waiting_on(&self, task: Id) -> Option<Vec<(Id, u64)>>;
    /// The tasks `task` waits on, each with its edge's time.
    fn waits_on(&self, task: Id) -> Option<Vec<(Id, u64)>>;
    fn state(&self, task: Id) -> TaskState;
}

/// What a walk found: every distinct unfinished task that waits on the source (in walk order), every edge read
/// (each once), and every part unproved (each marker and id once).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dependents {
    pub dependents: Vec<Id>,
    pub edges: Vec<DependencyEdge>,
    pub unknown: Vec<(Unproved, Id)>,
}

impl Dependents {
    fn mark(&mut self, gap: Unproved, about: Id) {
        if !self.unknown.contains(&(gap, about)) {
            self.unknown.push((gap, about));
        }
    }
}

/// Walks every unfinished task that waits on `source` through recorded edges, transitively, each once, and records
/// every edge read and every other task each one waits on. A finished task ends its branch, recorded but not
/// counted; an unknown one is marked. Refused past [`MAX_WALK_EDGES`].
pub fn walk_dependents(
    graph: &impl TaskGraph,
    source: Id,
    source_state: TaskState,
) -> Result<Dependents, Refused> {
    let mut found = Dependents::default();
    let mut visited = BTreeSet::from([source]);
    let mut recorded = BTreeSet::new();
    let mut frontier = vec![(source, source_state)];
    let mut read = 0usize;
    let mut count = |n: usize| {
        read += n;
        if read > MAX_WALK_EDGES {
            Err(Refused(
                "dependency walk exceeds the ceiling of 1,000,000 edges",
            ))
        } else {
            Ok(())
        }
    };
    while let Some((blocker, blocker_state)) = frontier.pop() {
        let Some(waiting) = graph.waiting_on(blocker) else {
            found.mark(Unproved::EdgesUnreadable, blocker);
            continue;
        };
        count(waiting.len())?;
        for (dependent, recorded_at) in waiting {
            let dependent_state = graph.state(dependent);
            if recorded.insert((dependent, blocker)) {
                found.edges.push(DependencyEdge {
                    dependent,
                    blocker,
                    recorded_at,
                    dependent_state,
                    blocker_state,
                });
            }
            match dependent_state {
                TaskState::Unfinished if visited.insert(dependent) => {
                    found.dependents.push(dependent);
                    frontier.push((dependent, dependent_state));
                    let Some(waits_on) = graph.waits_on(dependent) else {
                        found.mark(Unproved::EdgesUnreadable, dependent);
                        continue;
                    };
                    count(waits_on.len())?;
                    for (other, recorded_at) in waits_on {
                        if recorded.insert((dependent, other)) {
                            let blocker_state = graph.state(other);
                            let dependent_state = TaskState::Unfinished;
                            found.edges.push(DependencyEdge {
                                dependent,
                                blocker: other,
                                recorded_at,
                                dependent_state,
                                blocker_state,
                            });
                        }
                    }
                }
                TaskState::Unknown => found.mark(Unproved::DependentUnknown, dependent),
                TaskState::Unfinished | TaskState::Ended { .. } => {}
            }
        }
    }
    Ok(found)
}

/// What the records prove: a chain when anything waits, the count of what waits, and a park or a stuck report.
pub fn proved_score(dependents: &Dependents, parked_or_stuck: bool) -> ImpactScore {
    ImpactScore {
        chain: !dependents.dependents.is_empty(),
        dependents: dependents.dependents.len() as u64,
        parked_or_stuck,
    }
}

/// One row to rank: its source, the source's own time (a case's failed try's last change, a report's time, an
/// issue's filing time; `None` when no record gives one) and its score.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RankedSource {
    pub source: ResidueSource,
    pub source_time: Option<u64>,
    pub score: ImpactScore,
}

/// The ranking (the old `DependencyFirst`): the score descending; then the oldest source time, a source with none
/// after every one that has one; then the source ascending.
pub fn rank_residue(rows: &mut [RankedSource]) {
    rows.sort_by(|left, right| {
        right
            .score
            .key()
            .cmp(&left.score.key())
            .then_with(|| oldest_first(left.source_time, right.source_time))
            .then_with(|| left.source.cmp(&right.source))
    });
}

/// Known times ascending, then every missing one.
pub fn oldest_first(left: Option<u64>, right: Option<u64>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// One class of ended failures with its count and its members (the tries), for the review of one's own agents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureGroup<C> {
    pub class: C,
    pub count: u64,
    pub members: Vec<Id>,
}

/// Groups ended failures by class, the classes ascending, the members in the order given. It holds no content.
pub fn group_failures_by_class<C: Ord>(
    failures: impl IntoIterator<Item = (C, Id)>,
) -> Vec<FailureGroup<C>> {
    let mut groups: BTreeMap<C, Vec<Id>> = BTreeMap::new();
    for (class, member) in failures {
        groups.entry(class).or_default().push(member);
    }
    groups
        .into_iter()
        .map(|(class, members)| FailureGroup {
            class,
            count: members.len() as u64,
            members,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;

    const P: Purpose = Purpose::new("heal.test.residue");

    fn id(n: u64) -> Id {
        Id::of(P, &[&n.to_le_bytes()])
    }

    #[derive(Default)]
    struct Graph {
        waiting: BTreeMap<Id, Vec<(Id, u64)>>,
        states: BTreeMap<Id, TaskState>,
        unreadable: BTreeSet<Id>,
    }

    impl TaskGraph for Graph {
        fn waiting_on(&self, task: Id) -> Option<Vec<(Id, u64)>> {
            (!self.unreadable.contains(&task))
                .then(|| self.waiting.get(&task).cloned().unwrap_or_default())
        }
        fn waits_on(&self, task: Id) -> Option<Vec<(Id, u64)>> {
            let out = self
                .waiting
                .iter()
                .filter(|(_, w)| w.iter().any(|(d, _)| *d == task))
                .map(|(b, _)| (*b, 0))
                .collect();
            Some(out)
        }
        fn state(&self, task: Id) -> TaskState {
            self.states
                .get(&task)
                .copied()
                .unwrap_or(TaskState::Unknown)
        }
    }

    fn graph() -> Graph {
        // 2 and 3 wait on 1; 4 waits on 2 and on 5; 6 (ended) waits on 1; 7 (no row) waits on 3; 2 waits on 4 (a loop).
        let mut g = Graph::default();
        g.waiting
            .insert(id(1), vec![(id(2), 1), (id(3), 2), (id(6), 3)]);
        g.waiting.insert(id(2), vec![(id(4), 4)]);
        g.waiting.insert(id(5), vec![(id(4), 5)]);
        g.waiting.insert(id(3), vec![(id(7), 6)]);
        g.waiting.insert(id(4), vec![(id(2), 7)]);
        for n in [1, 2, 3, 4, 5] {
            g.states.insert(id(n), TaskState::Unfinished);
        }
        g.states.insert(id(6), TaskState::Ended { success: true });
        g
    }

    #[test]
    fn the_walk_counts_each_unfinished_dependent_once_and_marks_the_unknown() {
        let found = walk_dependents(&graph(), id(1), TaskState::Ended { success: false }).unwrap();
        let mut dependents = found.dependents.clone();
        dependents.sort();
        let mut expected = vec![id(2), id(3), id(4)];
        expected.sort();
        assert_eq!(dependents, expected);
        assert_eq!(found.unknown, vec![(Unproved::DependentUnknown, id(7))]);
        assert!(
            found
                .edges
                .iter()
                .any(|e| e.dependent == id(4) && e.blocker == id(5)),
            "the other blocker is recorded"
        );
        let pairs: BTreeSet<_> = found
            .edges
            .iter()
            .map(|e| (e.dependent, e.blocker))
            .collect();
        assert_eq!(pairs.len(), found.edges.len(), "each edge once");
        assert_eq!(proved_score(&found, false).key(), (true, 3, false));
    }

    #[test]
    fn an_unreadable_task_scores_nothing_and_says_why() {
        let mut g = graph();
        g.unreadable.insert(id(1));
        let found = walk_dependents(&g, id(1), TaskState::Unfinished).unwrap();
        assert!(found.dependents.is_empty());
        assert_eq!(found.unknown, vec![(Unproved::EdgesUnreadable, id(1))]);
        assert_eq!(Unproved::EdgesUnreadable.marker(), "edges_unreadable");
    }

    #[test]
    fn a_parked_chain_ranks_above_many_complaints_then_oldest_then_by_source() {
        let chain = ImpactScore {
            chain: true,
            dependents: 1,
            parked_or_stuck: false,
        };
        let complaint = ImpactScore::default();
        let mut rows = vec![
            RankedSource {
                source: ResidueSource::Issue(id(1)),
                source_time: Some(1),
                score: complaint,
            },
            RankedSource {
                source: ResidueSource::Report(id(2)),
                source_time: None,
                score: complaint,
            },
            RankedSource {
                source: ResidueSource::Case(id(3)),
                source_time: Some(99),
                score: chain,
            },
            RankedSource {
                source: ResidueSource::Unproved(id(4)),
                source_time: Some(1),
                score: complaint,
            },
            RankedSource {
                source: ResidueSource::Case(id(5)),
                source_time: Some(5),
                score: ImpactScore {
                    parked_or_stuck: true,
                    ..complaint
                },
            },
        ];
        rank_residue(&mut rows);
        let order: Vec<_> = rows.iter().map(|r| r.source).collect();
        assert_eq!(
            order,
            vec![
                ResidueSource::Case(id(3)),
                ResidueSource::Case(id(5)),
                ResidueSource::Issue(id(1)),
                ResidueSource::Unproved(id(4)),
                ResidueSource::Report(id(2)),
            ]
        );
    }

    #[test]
    fn failures_group_by_class_with_their_counts() {
        let groups =
            group_failures_by_class([("timeout", id(1)), ("refused", id(2)), ("timeout", id(3))]);
        assert_eq!(groups.len(), 2);
        assert_eq!((groups[0].class, groups[0].count), ("refused", 1));
        assert_eq!(
            (groups[1].class, groups[1].count, groups[1].members.clone()),
            ("timeout", 2, vec![id(1), id(3)])
        );
    }
}
