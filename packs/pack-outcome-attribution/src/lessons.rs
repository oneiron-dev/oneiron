// PORTED FROM crates/oneiron/src/actor_claims/craft_read.rs @ fc850abbb26
//! An agent's own lessons as its runs read them: which are in force at a moment, the order every surface reads
//! them in, and the one line each is shown as. Which lessons a reader may see is the view's; whether a lesson was
//! accepted is Memory's: both come in as plain values.

/// What heads a section of an agent's own lessons; one line for each follows.
pub const LESSONS_HEADING: &str = "Your craft notes (lessons and failure modes you keep):";

/// The two kinds of note about an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LessonKind {
    Lesson,
    FailureMode,
}

impl LessonKind {
    /// The kind's word in a line.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Lesson => "lesson",
            Self::FailureMode => "failure mode",
        }
    }
}

/// Whether a note with this window is in force at `at`: started at or before it, and not yet ended (an end equal
/// to `at` has ended).
#[must_use]
pub fn in_force(valid_from: Option<u64>, valid_to: Option<u64>, at: u64) -> bool {
    valid_from.is_none_or(|start| start <= at) && valid_to.is_none_or(|end| end > at)
}

/// The key lessons are read in: newest effective moment first (its start, else when it was written), then the
/// larger id first. Sort ascending by this key.
#[must_use]
pub fn reading_order<Id: Ord>(valid_from: Option<u64>, written_at: u64, id: Id) -> std::cmp::Reverse<(u64, Id)> {
    std::cmp::Reverse((valid_from.unwrap_or(written_at), id))
}

/// One note's line: its kind and its whole text.
#[must_use]
pub fn lesson_line(kind: LessonKind, text: &str) -> String {
    format!("- {}: {text}", kind.word())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lesson_is_in_force_inside_its_window_and_newest_reads_first() {
        assert!(in_force(None, None, 5));
        assert!(in_force(Some(5), Some(6), 5));
        assert!(!in_force(Some(6), None, 5));
        assert!(!in_force(None, Some(5), 5));
        let mut notes = vec![(Some(3), 9, 1u8), (None, 7, 2), (Some(7), 0, 3)];
        notes.sort_by_key(|(from, written, id)| reading_order(*from, *written, *id));
        assert_eq!(notes.iter().map(|n| n.2).collect::<Vec<_>>(), vec![3, 2, 1]);
        assert_eq!(lesson_line(LessonKind::FailureMode, "skips the test"), "- failure mode: skips the test");
    }
}
