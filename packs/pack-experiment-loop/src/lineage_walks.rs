// PORTED FROM crates/oneiron/src/skill_optimize/exploration_trial/routing.rs @ fc850abbb26
//! The two bounded walks of an exploration trial: up a retry lineage to the try that holds a route, and up a
//! project's parents to the goal's project. The ceilings stay in code (the chief's ruling on bounds); the reads are
//! the caller's, handed in as functions, so the walk itself keeps no state and reads no row.

use std::collections::{BTreeSet, VecDeque};

/// Tries one retry lineage is walked, at most (old `MAX_LINEAGE`).
pub const RETRY_LINEAGE_MAX: usize = 1_024;
/// Projects one walk up the parents visits, at most (old `MAX_PROJECT_LINEAGE`).
pub const PROJECT_LINEAGE_MAX: usize = 256;
/// Hops one claim-tournament start check walks before it defers with a kept cursor (old
/// `autoreason_campaign/authoring.rs::TOTAL_HOPS_PER_CALL`, FIX 9581): depth never refuses, a deferred check resumes
/// at the next call. The walk is a REWRITE row of the brief and is the spine's; the ceiling stays here.
pub const TOURNAMENT_HOPS_PER_CALL: usize = 4_096;

/// The first try at or above `attempt` whose `route_of` answers, following `retry_of`; `None` at the lineage's start
/// or past [`RETRY_LINEAGE_MAX`] tries.
pub fn lineage_route<K: Copy, R, E>(
    attempt: K,
    mut route_of: impl FnMut(K) -> Result<Option<R>, E>,
    mut retry_of: impl FnMut(K) -> Result<Option<K>, E>,
) -> Result<Option<(K, R)>, E> {
    let mut cursor = attempt;
    for _ in 0..RETRY_LINEAGE_MAX {
        if let Some(route) = route_of(cursor)? {
            return Ok(Some((cursor, route)));
        }
        match retry_of(cursor)? {
            Some(previous) => cursor = previous,
            None => return Ok(None),
        }
    }
    Ok(None)
}

/// Whether `project` is `goal_project` or sits below it through its parents. A diamond reaches one ancestor once;
/// a walk past [`PROJECT_LINEAGE_MAX`] projects proves nothing (false).
pub fn within_project<K: Copy + Ord>(
    goal_project: K,
    project: K,
    mut parents_of: impl FnMut(K) -> Vec<K>,
) -> bool {
    let mut pending = VecDeque::from([project]);
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop_front() {
        if !seen.insert(id) {
            continue;
        }
        if seen.len() > PROJECT_LINEAGE_MAX {
            return false;
        }
        if id == goal_project {
            return true;
        }
        pending.extend(parents_of(id));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retry_lineage_finds_its_route_and_stops_at_its_ceiling() {
        let found: Result<_, ()> = lineage_route(
            5u32,
            |n| Ok((n == 2).then_some("route")),
            |n| Ok(n.checked_sub(1)),
        );
        assert_eq!(found, Ok(Some((2, "route"))));
        let mut visits = 0;
        let _endless: Result<Option<(u32, ())>, ()> = lineage_route(
            0u32,
            |_| {
                visits += 1;
                Ok(None)
            },
            |n| Ok(Some(n + 1)),
        );
        assert_eq!(visits, RETRY_LINEAGE_MAX);
    }

    #[test]
    fn lineage_walk_rejects_goal_beyond_project_lineage_max() {
        let parents = |n| vec![n + 1, n + 1];
        assert!(within_project(PROJECT_LINEAGE_MAX, 1, parents));
        assert!(!within_project(PROJECT_LINEAGE_MAX + 1, 1, parents));
    }

    #[test]
    fn a_project_below_the_goal_is_within_and_a_long_walk_proves_nothing() {
        assert!(within_project(0u32, 3, |n| if n > 0 {
            vec![n - 1, n - 1]
        } else {
            vec![]
        }));
        assert!(!within_project(0u32, 3, |_| vec![]));
        let deep = PROJECT_LINEAGE_MAX as u32 + 5;
        assert!(!within_project(0u32, deep, |n| if n > 0 {
            vec![n - 1]
        } else {
            vec![]
        }));
    }
}
