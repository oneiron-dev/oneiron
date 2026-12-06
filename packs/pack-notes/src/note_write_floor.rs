// PORTED FROM crates/oneiron/src/note/write_gate.rs @ fc850abbb26
//! The cheap write gate (NOTE-I1): writing a note asks no model and waits for none; only an
//! agent's own note has a shortest length, and only at its birth; an edit meets none. Also ported
//! from `crates/oneiron/src/note/setting_keys.rs` (the key's default; the key is
//! `notes.auto.min_chars` now, `note.birth.agent_min_chars` before).

use crate::note_kinds::{Extraction, KindDefaults, Retention};

/// `notes.auto.min_chars`'s default: Unicode scalar values of the trimmed text.
pub const AUTO_NOTE_MIN_CHARS_DEFAULT: u64 = 16;

/// The floor a kind sets on an agent's note at birth, where the Setting holds `min_chars`. The
/// floor guards extraction, so a kind that never feeds it (disabled, private only) sets none, and a
/// session-sealed kind (the scratchpad) bounds its own lines. A kind with no row (`None`) has the
/// Setting's floor.
pub fn auto_note_floor(kind: Option<&KindDefaults>, min_chars: u64) -> Option<u64> {
    match kind {
        Some(kind) if kind.retention == Retention::SessionSealed || matches!(kind.extraction, Extraction::Disabled | Extraction::PrivateOnly) => None,
        _ => Some(min_chars),
    }
}

/// An agent's note is under its floor at birth (`notes.too_short`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteTooShort;

/// The birth check: a person's or a pack's note passes; an agent's passes when its trimmed text
/// holds at least `min_chars` characters, or its kind sets no floor. Counts at most `min_chars`
/// characters, so a long text costs no more than a short one.
pub fn check_note_birth(written_by_agent: bool, kind: Option<&KindDefaults>, min_chars: u64, markdown: &str) -> Result<(), NoteTooShort> {
    if !written_by_agent {
        return Ok(());
    }
    let wanted = usize::try_from(min_chars).unwrap_or(usize::MAX);
    let chars = markdown.trim().chars().take(wanted).count();
    if chars >= wanted {
        return Ok(());
    }
    match auto_note_floor(kind, min_chars) {
        Some(floor) if (chars as u64) < floor => Err(NoteTooShort),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::note_kinds::shipped_kind_defaults;

    #[test]
    fn only_an_agents_short_note_is_refused_at_birth() {
        let observation = shipped_kind_defaults("observation");
        assert_eq!(check_note_birth(true, observation.as_ref(), 16, "  too short  "), Err(NoteTooShort));
        assert_eq!(check_note_birth(true, observation.as_ref(), 16, "éééééééé"), Err(NoteTooShort), "characters, not bytes");
        assert_eq!(check_note_birth(true, observation.as_ref(), 16, &"é".repeat(16)), Ok(()));
        assert_eq!(check_note_birth(false, observation.as_ref(), 16, "x"), Ok(()), "a person's note has no floor");
        assert_eq!(check_note_birth(true, None, 16, "x"), Err(NoteTooShort), "a kind with no row has the Setting's floor");
        assert_eq!(check_note_birth(true, observation.as_ref(), 0, ""), Ok(()), "0 turns the floor off");
        for kind in ["scratchpad", "diary"] {
            assert_eq!(check_note_birth(true, shipped_kind_defaults(kind).as_ref(), 16, "x"), Ok(()), "{kind} sets no floor");
        }
    }
}
