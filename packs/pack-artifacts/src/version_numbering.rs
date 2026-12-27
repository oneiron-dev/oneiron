// PORTED FROM crates/oneiron/src/blob_artifact/versions/append.rs @ fc850abbb26
//! The number a new version of a file gets, and where it stands. Old lines 440-497 of `versions/append.rs`
//! (`place_version_in_txn`, the module of `crates/oneiron/src/blob_artifact/versions.rs`), 828-841 of `versions.rs`
//! (the high-water mark read back) and 63-85 of `crates/oneiron/src/blob_artifact/family.rs`
//! (`VersionReconciliation::of`); the version a thread or a pointer names, of
//! `crates/oneiron/src/anchored_annotation/threads.rs` lines 636-652 and `crates/oneiron/src/artifact_hosting/publish.rs`
//! lines 275-290.
//!
//! A version's number is never used twice: the next number is above every number ever given (the high-water mark),
//! whatever was archived or erased since (FIX 6225). An upload of the head's own bytes is no new version. A fork names
//! a parent that exists. A version made against an older version than the head keeps the head it replaced beside it,
//! readable and exportable as any other: nothing of either is merged or lost (FIX 2700).

/// The head of a file's versions: the greatest version that stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head {
    pub number: u64,
    /// The hash of the head's bytes.
    pub content_hash: [u8; 32],
}

/// Where an upload stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// The bytes are the head's own: no new version; the head answers.
    SameAsHead { number: u64 },
    /// A new version with this number, made from `parent` (the head, or the fork's parent; none for the first).
    Next { number: u64, parent: Option<u64> },
}

/// Why a version was not placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionRefused {
    /// The high-water mark reads 0, or below the head: the stored numbers do not agree.
    HighWaterBroken,
    /// "fork parent version does not exist".
    ForkParentMissing,
    /// The next number does not fit (`u64`).
    NumberOverflow,
    /// "blob artifact version is already recorded": the next number is taken.
    NumberAlreadyRecorded,
}

/// The place of a new version with `content_hash`, given the head, the high-water mark (the greatest number ever
/// given), the parent the upload forks from, if any, and whether a number is recorded (`recorded(n)`).
pub fn place_version(
    head: Option<&Head>,
    high_water: Option<u64>,
    fork_parent: Option<u64>,
    content_hash: &[u8; 32],
    recorded: impl Fn(u64) -> bool,
) -> Result<Placement, VersionRefused> {
    if high_water == Some(0) {
        return Err(VersionRefused::HighWaterBroken);
    }
    // The head is the greatest version that stays; an archive leaves the high-water mark above it, never below.
    if head.is_some_and(|head| high_water.is_none_or(|high| high < head.number)) {
        return Err(VersionRefused::HighWaterBroken);
    }
    let parent = match (fork_parent, head) {
        (Some(parent), Some(head)) if parent > 0 && parent <= head.number => {
            if !recorded(parent) {
                return Err(VersionRefused::ForkParentMissing);
            }
            Some(parent)
        }
        (Some(_), _) => return Err(VersionRefused::ForkParentMissing),
        (None, Some(head)) if head.content_hash == *content_hash => {
            return Ok(Placement::SameAsHead { number: head.number });
        }
        (None, Some(head)) => Some(head.number),
        (None, None) => None,
    };
    let number = high_water.unwrap_or(0).checked_add(1).ok_or(VersionRefused::NumberOverflow)?;
    if recorded(number) {
        return Err(VersionRefused::NumberAlreadyRecorded);
    }
    Ok(Placement::Next { number, parent })
}

/// Why a version a thread or a pointer names was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedVersionRefused {
    /// "anchor version must be at least 1".
    Zero,
    /// "anchor version does not exist".
    NotRecorded,
}

/// A version a thread is anchored on or a pointer pins is at least 1 and recorded (`recorded`: the kind's filler
/// answered it among the artifact's versions).
pub fn check_named_version(version: u64, recorded: bool) -> Result<(), NamedVersionRefused> {
    if version == 0 {
        return Err(NamedVersionRefused::Zero);
    }
    if !recorded {
        return Err(NamedVersionRefused::NotRecorded);
    }
    Ok(())
}

/// A version forked from `base` while the head was another: the head it replaced, kept beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reconciliation {
    /// The version it was made against: its fork parent.
    pub base_version: u64,
    /// The head it replaced, kept as its own version.
    pub kept_head: u64,
}

/// The reconciliation of a version forked from `base` over `replaced_head`; none when it did not fork.
pub fn reconciliation(base: Option<u64>, replaced_head: Option<u64>) -> Option<Reconciliation> {
    Some(Reconciliation { base_version: base?, kept_head: replaced_head? })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// A file's numbers as uploads, archives and forks leave them: the rows a body would read.
    struct File {
        recorded: BTreeSet<u64>,
        high_water: Option<u64>,
        hashes: Vec<(u64, [u8; 32])>,
    }

    impl File {
        fn new() -> Self {
            Self { recorded: BTreeSet::new(), high_water: None, hashes: Vec::new() }
        }
        fn head(&self) -> Option<Head> {
            let number = *self.recorded.last()?;
            let content_hash = self.hashes.iter().find(|(n, _)| *n == number)?.1;
            Some(Head { number, content_hash })
        }
        fn upload(&mut self, hash: u8, fork: Option<u64>) -> Result<Placement, VersionRefused> {
            let head = self.head();
            let placed = place_version(head.as_ref(), self.high_water, fork, &[hash; 32], |n| self.recorded.contains(&n))?;
            if let Placement::Next { number, .. } = placed {
                self.recorded.insert(number);
                self.high_water = Some(number);
                self.hashes.push((number, [hash; 32]));
            }
            Ok(placed)
        }
        fn archive(&mut self, number: u64) {
            self.recorded.remove(&number);
        }
    }

    #[test]
    fn numbers_only_grow_over_any_run_of_uploads_and_archives() {
        // A property over every run of eight steps: each new number is above every number given before.
        for run in 0u32..256 {
            let mut file = File::new();
            let mut given = Vec::new();
            for step in 0..8u8 {
                if run & (1 << step) != 0
                    && let Some(head) = file.head()
                {
                    file.archive(head.number);
                }
                if let Ok(Placement::Next { number, .. }) = file.upload(step + 1, None) {
                    assert!(given.iter().all(|&old| old < number), "run {run}: {number} after {given:?}");
                    given.push(number);
                }
            }
        }
    }

    #[test]
    fn a_high_water_mark_at_zero_or_below_the_head_is_refused() {
        let head = Head { number: 4, content_hash: [0; 32] };
        assert_eq!(place_version(None, Some(0), None, &[1; 32], |_| false), Err(VersionRefused::HighWaterBroken));
        assert_eq!(place_version(Some(&head), Some(3), None, &[1; 32], |_| false), Err(VersionRefused::HighWaterBroken));
        assert_eq!(place_version(Some(&head), None, None, &[1; 32], |_| false), Err(VersionRefused::HighWaterBroken));
    }

    #[test]
    fn a_taken_or_overflowing_next_number_is_refused() {
        assert_eq!(place_version(None, Some(2), None, &[1; 32], |n| n == 3), Err(VersionRefused::NumberAlreadyRecorded));
        assert_eq!(place_version(None, Some(u64::MAX), None, &[1; 32], |_| false), Err(VersionRefused::NumberOverflow));
    }

    #[test]
    fn a_named_version_is_at_least_one_and_recorded() {
        assert_eq!(check_named_version(0, true), Err(NamedVersionRefused::Zero));
        assert_eq!(check_named_version(3, false), Err(NamedVersionRefused::NotRecorded));
        assert_eq!(check_named_version(3, true), Ok(()));
    }

    #[test]
    fn a_fork_over_another_head_keeps_that_head_beside_it() {
        // FIX 2700: nothing of either version is merged or lost.
        assert_eq!(reconciliation(Some(2), Some(5)), Some(Reconciliation { base_version: 2, kept_head: 5 }));
        assert_eq!(reconciliation(None, Some(5)), None);
        assert_eq!(reconciliation(Some(2), None), None);
    }

    #[test]
    fn a_fork_parent_must_exist_and_same_bytes_short_circuit_only_without_a_fork() {
        let head = Head { number: 3, content_hash: [7; 32] };
        fn recorded(n: u64) -> bool { matches!(n, 1 | 2 | 3) }
        // No fork and the head's own bytes: no new version, even at the top of the number range.
        assert_eq!(
            place_version(Some(&head), Some(5), None, &[7; 32], recorded),
            Ok(Placement::SameAsHead { number: 3 })
        );
        assert_eq!(
            place_version(Some(&head), Some(u64::MAX), None, &[7; 32], recorded),
            Ok(Placement::SameAsHead { number: 3 })
        );
        // A fork is a new version even from the head's own bytes, parented on the fork parent;
        // without a fork a new version is parented on the head.
        assert_eq!(
            place_version(Some(&head), Some(5), Some(2), &[7; 32], recorded),
            Ok(Placement::Next { number: 6, parent: Some(2) })
        );
        assert_eq!(
            place_version(Some(&head), Some(5), None, &[8; 32], recorded),
            Ok(Placement::Next { number: 6, parent: Some(3) })
        );
        // The fork parent must be a recorded version, neither zero nor above the head.
        for missing in [0, 4, u64::MAX] {
            assert_eq!(
                place_version(Some(&head), Some(5), Some(missing), &[8; 32], recorded),
                Err(VersionRefused::ForkParentMissing),
                "fork parent {missing}"
            );
        }
        assert_eq!(
            place_version(Some(&head), Some(5), Some(2), &[8; 32], |n| n != 2),
            Err(VersionRefused::ForkParentMissing)
        );
        assert_eq!(
            place_version(None, Some(5), Some(1), &[8; 32], recorded),
            Err(VersionRefused::ForkParentMissing)
        );
        // A taken next number still refuses the upload once its fork parent checks out.
        assert_eq!(
            place_version(Some(&head), Some(5), Some(2), &[8; 32], |n| recorded(n) || n == 6),
            Err(VersionRefused::NumberAlreadyRecorded)
        );
    }
}
