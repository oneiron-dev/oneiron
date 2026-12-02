// PORTED FROM crates/oneiron/src/calendar/passport/feed_diff.rs @ fc850abbb26
//! The per-`(system × UID)` diff verdict for one row of calendar text (old `passport/feed_diff.rs` lines 122 to
//! 152 and 275 to 307; CAL-I2, CAL-I3). Pure: the spine resolves the UID to its EVENT (the id rule, a fingerprint
//! of place and UID) and reads the live passport of this system and UID; this module decides. Beside it, the
//! UID/SEQUENCE law of an outbound invitation (old `C/invite/admission.rs` lines 29 to 39 and 286 to 323).

use crate::calendar_error::CalendarError;
use crate::ics::CalendarInviteMethod;
use core_pack_api::rows::memory::EntityId;

/// What a live passport of one system and UID says, as the decision reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassportHead {
    /// The last `SEQUENCE` this source reported.
    pub last_sequence: u32,
    /// The content hash of the last representation this source reported.
    pub content_hash: [u8; 32],
    /// Whether the source still reports the UID (`presence` live), or a whole view left it out.
    pub present: bool,
}

/// The per-`(system × UID)` diff verdict for one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PassportDecision {
    /// No live passport anywhere carries this UID: make a new EVENT.
    CreateEvent,
    /// The UID already names an EVENT through another source's passport; attach this source's passport to it.
    AttachToExisting { event_ref: EntityId },
    /// Same SEQUENCE and same content hash (or an older SEQUENCE replay): nothing moves.
    SkipUnchanged { event_ref: EntityId },
    /// Higher SEQUENCE, same-SEQUENCE content drift, or re-appearance of a source whose passport was marked
    /// absent: supersede the passport.
    UpdateExisting { event_ref: EntityId },
    /// A complete view omitted a UID this source previously reported: supersede only that source's passport with
    /// presence absent (decided by the absence sweep, which the spine holds).
    MarkSourceAbsent { event_ref: EntityId },
}

/// The verdict for one row whose UID resolved to `event_ref` (none: no EVENT carries it), against `current`,
/// this system's live passport on that EVENT. A revision never goes back; at an equal revision the hash decides;
/// a source seen again after it was absent updates back to live.
#[must_use]
pub fn classify_passport(
    event_ref: Option<EntityId>,
    current: Option<PassportHead>,
    sequence: u32,
    content_hash: [u8; 32],
) -> PassportDecision {
    let Some(event_ref) = event_ref else {
        return PassportDecision::CreateEvent;
    };
    let Some(current) = current else {
        return PassportDecision::AttachToExisting { event_ref };
    };
    if !current.present
        || sequence > current.last_sequence
        || (sequence == current.last_sequence && content_hash != current.content_hash)
    {
        return PassportDecision::UpdateExisting { event_ref };
    }
    PassportDecision::SkipUnchanged { event_ref }
}

/// The verdict for one row against the ADMITTED head of its system and UID, with the revision that still waits
/// compared apart (old `passport/feed_diff.rs`, `supersede_passport`: only an admitted passport carries authority,
/// and a revision that waits can neither block a revision nor steer it). The same revision as the one that waits
/// is a replay and moves nothing; every other row is judged by the admitted head alone, so with 1 admitted and 3
/// waiting, 2 is a newer revision and takes the place of the one that waits.
#[must_use]
pub fn classify_against_admitted(event_ref: Option<EntityId>, admitted: Option<PassportHead>, waiting: Option<PassportHead>, sequence: u32, content_hash: [u8; 32]) -> PassportDecision {
    match (event_ref, waiting) {
        (Some(event_ref), Some(waiting)) if waiting.present && waiting.last_sequence == sequence && waiting.content_hash == content_hash => PassportDecision::SkipUnchanged { event_ref },
        _ => classify_passport(event_ref, admitted, sequence, content_hash),
    }
}

/// How one outbound invitation moves its UID (old `CalendarInviteStateChange`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InviteRevision {
    /// First confirm: no outbound passport carries this UID yet.
    MintUid,
    /// Update or cancel: the SAME UID moves to a strictly higher SEQUENCE.
    BumpSequence { from: u32 },
    /// The exact same revision of the exact same content: nothing moves.
    Replay,
}

/// The UID/SEQUENCE law, stated once.
///
/// * No live outbound passport ⇒ this is the first confirm: it must be a
///   `REQUEST` at `SEQUENCE 0`. A cancel or a jumped-in sequence for a UID we
///   never invited is a caller bug, not a new meeting.
/// * A live passport ⇒ the same UID moves to a strictly higher SEQUENCE.
/// * The same SEQUENCE with the same content is a replay: nothing moves.
/// * A lower SEQUENCE, or the same SEQUENCE with drifted content, is a
///   regression — a same-or-lower SEQUENCE is silently ignored by real clients,
///   so shipping one would be an invisible failure.
pub fn classify_invite_revision(
    method: CalendarInviteMethod,
    sequence: u32,
    live: Option<PassportHead>,
    content_hash: [u8; 32],
) -> Result<InviteRevision, CalendarError> {
    let refused = |reason: String| CalendarError::InviteRefused { reason };
    let Some(live) = live else {
        if method != CalendarInviteMethod::Request {
            return Err(refused("cannot cancel an invite that was never sent".to_owned()));
        }
        if sequence != 0 {
            return Err(refused("a first confirm must mint its UID at SEQUENCE 0".to_owned()));
        }
        return Ok(InviteRevision::MintUid);
    };
    if sequence > live.last_sequence {
        return Ok(InviteRevision::BumpSequence { from: live.last_sequence });
    }
    if sequence == live.last_sequence && content_hash == live.content_hash {
        return Ok(InviteRevision::Replay);
    }
    Err(refused(format!(
        "SEQUENCE {sequence} does not advance the live outbound passport at {}",
        live.last_sequence
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_revision_never_goes_back_and_at_an_equal_one_the_hash_decides() {
        let event = EntityId::of(&[b"event"]);
        let head = PassportHead { last_sequence: 3, content_hash: [1; 32], present: true };
        assert_eq!(classify_passport(None, None, 0, [0; 32]), PassportDecision::CreateEvent);
        assert_eq!(classify_passport(Some(event), None, 0, [0; 32]), PassportDecision::AttachToExisting { event_ref: event });
        assert_eq!(classify_passport(Some(event), Some(head), 4, [1; 32]), PassportDecision::UpdateExisting { event_ref: event });
        assert_eq!(classify_passport(Some(event), Some(head), 3, [2; 32]), PassportDecision::UpdateExisting { event_ref: event });
        assert_eq!(classify_passport(Some(event), Some(head), 3, [1; 32]), PassportDecision::SkipUnchanged { event_ref: event });
        assert_eq!(
            classify_passport(Some(event), Some(head), 2, [9; 32]),
            PassportDecision::SkipUnchanged { event_ref: event },
            "an older revision replayed with other content moves nothing"
        );
        let absent = PassportHead { present: false, ..head };
        assert_eq!(classify_passport(Some(event), Some(absent), 3, [1; 32]), PassportDecision::UpdateExisting { event_ref: event });
    }

    #[test]
    fn an_invitation_mints_at_zero_then_only_moves_up() {
        let request = CalendarInviteMethod::Request;
        assert_eq!(classify_invite_revision(request, 0, None, [1; 32]), Ok(InviteRevision::MintUid));
        assert!(classify_invite_revision(request, 1, None, [1; 32]).is_err(), "a first confirm is SEQUENCE 0");
        assert!(classify_invite_revision(CalendarInviteMethod::Cancel, 0, None, [1; 32]).is_err(), "no cancel of a UID never sent");
        let live = PassportHead { last_sequence: 2, content_hash: [1; 32], present: true };
        assert_eq!(classify_invite_revision(request, 3, Some(live), [9; 32]), Ok(InviteRevision::BumpSequence { from: 2 }));
        assert_eq!(classify_invite_revision(request, 2, Some(live), [1; 32]), Ok(InviteRevision::Replay));
        assert!(classify_invite_revision(request, 2, Some(live), [9; 32]).is_err(), "same SEQUENCE, other content");
        assert!(classify_invite_revision(CalendarInviteMethod::Cancel, 1, Some(live), [1; 32]).is_err(), "a lower SEQUENCE");
    }
}
