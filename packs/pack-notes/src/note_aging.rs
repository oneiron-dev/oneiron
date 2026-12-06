// PORTED FROM crates/oneiron/src/note/tombstone_review.rs @ fc850abbb26
//! Aging and the monthly proposal (NOTE-I3, FIX 2419): `notes.age` archives a note past its
//! kind's time and deletes nothing; `notes.tombstone.review` proposes, for a person's yes, the
//! notes archived by age for `notes.tombstone.propose_after` times their kind's time (default 2),
//! linked from nothing and read by nobody since. A declined proposal is not asked again in the
//! same archive. Also ported from `crates/oneiron/src/vault_cleanup/retention.rs`
//! (`note_is_past_retention`, `note_retention_in_txn`), the one rule of that file this pack holds.
//!
//! Moments are seconds handed in by the caller (`cx.at`); the month and the cadence are
//! Schedule's, the ask is Check-in's, so neither is here.

use crate::note_kinds::{KindDefaults, Retention};

/// Seconds in one day of a kind's time.
pub const DAY_SECS: u64 = 86_400;

/// The days a note is kept before `notes.age` archives it: only an `ArchiveAfterDays` retention
/// with a positive count; none for a durable or session-sealed note.
pub fn archive_after_days(defaults: &KindDefaults) -> Option<u32> {
    match (defaults.retention, defaults.archive_after_days) {
        (Retention::ArchiveAfterDays, Some(days @ 1..)) => Some(days),
        _ => None,
    }
}

/// Whether `notes.age` archives a note born at `born_at`, at `now`, with the defaults in force for
/// it (its kind's with its own overrides): it is older than its days, strictly.
pub fn note_past_its_time(defaults: &KindDefaults, born_at: u64, now: u64) -> bool {
    archive_after_days(defaults).is_some_and(|days| now.saturating_sub(born_at) > u64::from(days) * DAY_SECS)
}

/// What the review knows of one archived note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArchivedNote {
    /// The note was archived by `notes.age`, not by a person.
    pub archived_by_age: bool,
    pub archived_at: u64,
    /// The defaults in force for the note.
    pub defaults: KindDefaults,
    /// Anything links to it: an edge into it, a note citing it, a row derived from it.
    pub linked: bool,
    /// Someone read it since it was archived.
    pub read_since_archive: bool,
    /// A proposal was already made for this same archive, whatever the answer.
    pub asked_in_this_archive: bool,
}

/// Whether the review proposes the note's deletion at `now`, and with which retention days.
/// `propose_after` is `notes.tombstone.propose_after` (default 2): the note must have stayed
/// archived strictly longer than that many times its days.
pub fn tombstone_proposal_days(note: &ArchivedNote, now: u64, propose_after: u64) -> Option<u32> {
    if !note.archived_by_age || note.linked || note.read_since_archive || note.asked_in_this_archive {
        return None;
    }
    let days = archive_after_days(&note.defaults)?;
    let kept = propose_after.saturating_mul(u64::from(days)).saturating_mul(DAY_SECS);
    (now.saturating_sub(note.archived_at) > kept).then_some(days)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::note_kinds::shipped_kind_defaults;

    #[test]
    fn a_handoff_ages_after_sixty_days_and_a_durable_note_never() {
        let handoff = shipped_kind_defaults("handoff").unwrap();
        assert!(!note_past_its_time(&handoff, 0, 60 * DAY_SECS), "older than its days, strictly");
        assert!(note_past_its_time(&handoff, 0, 60 * DAY_SECS + 1));
        assert!(!note_past_its_time(&shipped_kind_defaults("research").unwrap(), 0, u64::MAX));
        assert!(!note_past_its_time(&shipped_kind_defaults("scratchpad").unwrap(), 0, u64::MAX));
    }

    #[test]
    fn fix_2419_only_a_long_archived_unlinked_unread_note_is_proposed() {
        let note = ArchivedNote {
            archived_by_age: true,
            archived_at: 1_000,
            defaults: shipped_kind_defaults("handoff").unwrap(),
            linked: false,
            read_since_archive: false,
            asked_in_this_archive: false,
        };
        let after = 1_000 + 120 * DAY_SECS;
        assert_eq!(tombstone_proposal_days(&note, after, 2), None, "twice its time, strictly");
        assert_eq!(tombstone_proposal_days(&note, after + 1, 2), Some(60));
        for changed in [
            ArchivedNote { archived_by_age: false, ..note },
            ArchivedNote { linked: true, ..note },
            ArchivedNote { read_since_archive: true, ..note },
            ArchivedNote { asked_in_this_archive: true, ..note },
            ArchivedNote { defaults: shipped_kind_defaults("diary").unwrap(), ..note },
        ] {
            assert_eq!(tombstone_proposal_days(&changed, u64::MAX, 2), None);
        }
        assert_eq!(tombstone_proposal_days(&note, u64::MAX, u64::MAX), None, "a huge multiplier saturates, never wraps");
    }
}
