// PORTED FROM crates/oneiron/src/calendar/passport/feed_diff.rs @ fc850abbb26
//! The per-`(system × UID)` diff verdict for one row of calendar text (old `passport/feed_diff.rs` lines 122 to
//! 152 and 275 to 307; CAL-I2, CAL-I3). Pure: the spine resolves the UID to its EVENT (the id rule, a fingerprint
//! of place and UID) and reads the live passport of this system and UID; this module decides.

use core_pack_api::base::Id;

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
    AttachToExisting { event_ref: Id },
    /// Same SEQUENCE and same content hash (or an older SEQUENCE replay): nothing moves.
    SkipUnchanged { event_ref: Id },
    /// Higher SEQUENCE, same-SEQUENCE content drift, or re-appearance of a source whose passport was marked
    /// absent: supersede the passport.
    UpdateExisting { event_ref: Id },
    /// A complete view omitted a UID this source previously reported: supersede only that source's passport with
    /// presence absent (decided by the absence sweep, which the spine holds).
    MarkSourceAbsent { event_ref: Id },
}

/// The verdict for one row whose UID resolved to `event_ref` (none: no EVENT carries it), against `current`,
/// this system's live passport on that EVENT. A revision never goes back; at an equal revision the hash decides;
/// a source seen again after it was absent updates back to live.
#[must_use]
pub fn classify_passport(
    event_ref: Option<Id>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;

    #[test]
    fn a_revision_never_goes_back_and_at_an_equal_one_the_hash_decides() {
        let event = Id::of(Purpose::new("calendar.test"), &[b"event"]);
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
}
