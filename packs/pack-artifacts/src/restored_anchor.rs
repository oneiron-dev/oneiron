// PORTED FROM crates/oneiron/src/anchored_annotation/recovery.rs @ fc850abbb26
//! Where a thread stands after a version is restored. Old lines 780-833 (`reattach_restored_threads_in_txn`) and
//! 878-899 (`prior_locator_in_txn`).
//!
//! A restore carries threads back by their exact stored address, never by a guess: when the new version holds the
//! restored version's bytes (the same hash), every thread pinned to the restored version, or moved off it by later
//! carries, returns to the address it held there. A thread that never stood on the restored version stays where it is.

/// The address a thread held before a carry moved it onto a newer version: kept with the thread at the version it was
/// moved to, so a restore of the earlier version finds it exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriorAnchor<L> {
    /// The version the thread stood on before the carry.
    pub from_version: u64,
    /// Its address there, in the kind's own form.
    pub locator: L,
}

/// Whether a thread is attached, or detached and pinned to the last version its spot stood in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Attached,
    Detached { pinned_version: u64 },
}

/// A thread's anchor as a restore reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadAnchor<L> {
    /// The version the thread's address reads in.
    pub version: u64,
    pub locator: L,
    pub standing: Standing,
}

/// Where a restore puts a thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredAnchor<L> {
    /// The address it lands at, on the new version.
    pub locator: L,
    /// Whether the address it leaves is kept as its prior anchor at the new version (it stood elsewhere than the
    /// restored version).
    pub keeps_prior: bool,
}

/// The most prior anchors one walk follows: a ceiling that keeps the process alive, not a policy.
pub const PRIOR_STEPS_CEILING: usize = 1 << 20;

/// Why a restore's walk stopped without an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreRefused {
    /// The chain of prior anchors was longer than [`PRIOR_STEPS_CEILING`].
    PriorStepsCeilingPassed { ceiling: usize },
}

/// Whether a restore carries threads back at all: only when the new version holds the restored version's bytes.
pub fn restore_carries_threads(restored_hash: &[u8; 32], new_hash: &[u8; 32]) -> bool {
    restored_hash == new_hash
}

/// Where `thread` lands when version `restored` is restored as a new version holding the same bytes; `None` when it
/// never stood on `restored` and stays where it is. `prior_at(v)` reads the prior anchor kept at version `v`.
pub fn anchor_after_restore<L: Clone>(
    thread: &ThreadAnchor<L>,
    restored: u64,
    prior_at: impl Fn(u64) -> Option<PriorAnchor<L>>,
) -> Result<Option<RestoredAnchor<L>>, RestoreRefused> {
    let locator = match thread.standing {
        Standing::Detached { pinned_version } if pinned_version == restored && thread.version == restored => {
            Some(thread.locator.clone())
        }
        Standing::Attached if thread.version == restored => Some(thread.locator.clone()),
        _ => locator_at_version(thread.version, restored, prior_at)?,
    };
    Ok(locator.map(|locator| RestoredAnchor { locator, keeps_prior: thread.version != restored }))
}

/// The address a thread now at `anchor_version` held at version `restored`, read back through the prior anchors
/// kept at each carry; `None` when the chain does not reach `restored` exactly.
pub fn locator_at_version<L>(
    anchor_version: u64,
    restored: u64,
    prior_at: impl Fn(u64) -> Option<PriorAnchor<L>>,
) -> Result<Option<L>, RestoreRefused> {
    locator_at_version_under(anchor_version, restored, prior_at, PRIOR_STEPS_CEILING)
}

fn locator_at_version_under<L>(
    anchor_version: u64,
    restored: u64,
    prior_at: impl Fn(u64) -> Option<PriorAnchor<L>>,
    ceiling: usize,
) -> Result<Option<L>, RestoreRefused> {
    let mut at = anchor_version;
    for _ in 0..ceiling {
        let Some(prior) = prior_at(at) else {
            return Ok(None);
        };
        if prior.from_version == restored {
            return Ok(Some(prior.locator));
        }
        // The chain only walks back, and never past the restored version.
        if prior.from_version < restored || prior.from_version >= at {
            return Ok(None);
        }
        at = prior.from_version;
    }
    Err(RestoreRefused::PriorStepsCeilingPassed { ceiling })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn chain(links: &[(u64, u64, &'static str)]) -> HashMap<u64, PriorAnchor<&'static str>> {
        links.iter().map(|&(at, from, locator)| (at, PriorAnchor { from_version: from, locator })).collect()
    }

    #[test]
    fn a_restore_carries_threads_only_when_the_bytes_are_the_restored_versions() {
        assert!(restore_carries_threads(&[7; 32], &[7; 32]));
        assert!(!restore_carries_threads(&[7; 32], &[8; 32]));
    }

    #[test]
    fn a_thread_on_the_restored_version_lands_at_its_own_address() {
        let thread = ThreadAnchor { version: 2, locator: "here", standing: Standing::Attached };
        let landed = anchor_after_restore(&thread, 2, |_| None).unwrap();
        assert_eq!(landed, Some(RestoredAnchor { locator: "here", keeps_prior: false }));
        let detached = ThreadAnchor { version: 2, locator: "here", standing: Standing::Detached { pinned_version: 2 } };
        assert_eq!(anchor_after_restore(&detached, 2, |_| None).unwrap().map(|a| a.locator), Some("here"));
    }

    #[test]
    fn a_thread_carried_off_the_restored_version_returns_through_its_prior_anchors() {
        let priors = chain(&[(5, 3, "at three"), (3, 2, "at two")]);
        let thread = ThreadAnchor { version: 5, locator: "at five", standing: Standing::Attached };
        let landed = anchor_after_restore(&thread, 2, |v| priors.get(&v).cloned()).unwrap();
        assert_eq!(landed, Some(RestoredAnchor { locator: "at two", keeps_prior: true }));
    }

    #[test]
    fn a_thread_that_never_stood_on_the_restored_version_stays() {
        let priors = chain(&[(5, 4, "at four")]);
        let thread = ThreadAnchor { version: 5, locator: "at five", standing: Standing::Attached };
        assert_eq!(anchor_after_restore(&thread, 2, |v| priors.get(&v).cloned()).unwrap(), None);
    }

    #[test]
    fn a_detached_thread_pinned_elsewhere_walks_its_prior_anchors() {
        let priors = chain(&[(4, 2, "at two")]);
        let thread = ThreadAnchor { version: 4, locator: "at four", standing: Standing::Detached { pinned_version: 4 } };
        assert_eq!(anchor_after_restore(&thread, 2, |v| priors.get(&v).cloned()).unwrap().map(|a| a.locator), Some("at two"));
    }

    #[test]
    fn a_prior_chain_that_does_not_walk_back_ends_with_nothing() {
        // A link that points forward, or at itself, is no path back.
        let forward = chain(&[(3, 3, "loop")]);
        assert_eq!(locator_at_version(3, 1, |v| forward.get(&v).cloned()), Ok(None));
        let past = chain(&[(5, 1, "too far")]);
        assert_eq!(locator_at_version(5, 2, |v| past.get(&v).cloned()), Ok(None));
    }

    #[test]
    fn a_prior_chain_longer_than_the_ceiling_is_refused_naming_it() {
        let long = chain(&[(4, 3, "c"), (3, 2, "b"), (2, 1, "a")]);
        assert_eq!(
            locator_at_version_under(4, 1, |v| long.get(&v).cloned(), 2),
            Err(RestoreRefused::PriorStepsCeilingPassed { ceiling: 2 })
        );
        assert_eq!(locator_at_version_under(4, 1, |v| long.get(&v).cloned(), 3), Ok(Some("a")));
    }
}
