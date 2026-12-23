// PORTED FROM crates/oneiron/src/anchored_annotation/threads.rs @ fc850abbb26
//! The text of a thread: a comment's check, the order of a thread's comments, the whole transcript and the capped
//! briefing a task the caller made is handed. Old lines 867-899 of `threads.rs` (`comments_from_active_claims`'s
//! order, `validate_comment_text`) and the whole of `crates/oneiron/src/anchored_annotation/threads/brief_text.rs`
//! (lines 1-80: `thread_transcript`, `agent_briefing`).
//!
//! A long comment is one comment (no cut into parts). The caller makes the task (CHOICE[ART-4]); this module only
//! writes the words it is handed.

use std::cmp::Ordering;

/// Why a comment's text was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentRefused {
    /// "comment text must be non-empty".
    Empty,
}

/// A comment's text is not empty; no bound on its length.
pub fn check_comment_text(text: &str) -> Result<(), CommentRefused> {
    if text.is_empty() {
        return Err(CommentRefused::Empty);
    }
    Ok(())
}

/// The order of a thread's comments: by the moment written, then by id, so the same rows give the same order.
pub fn comment_order<K: Ord>(a: (u64, K), b: (u64, K)) -> Ordering {
    a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1))
}

/// The whole thread, its comments in order joined by one line break, however long it is.
pub fn thread_transcript(comments: &[&str]) -> String {
    comments.join("\n")
}

/// What a briefing names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BriefingHead<'a> {
    /// The thread's id, as text.
    pub thread: &'a str,
    /// The artifact's id, as text.
    pub artifact: &'a str,
    /// The version the thread's address reads in.
    pub version: u64,
    /// The name of the task the caller made for the thread.
    pub task: &'a str,
}

/// The briefing of a task made for a thread: one line naming the thread, then as much of the transcript as fits in
/// `max_bytes` (`usize::MAX`: the whole of it), cut at a character's edge. The discarded tail is never copied.
pub fn thread_briefing(head: &BriefingHead<'_>, transcript: &str, max_bytes: usize) -> String {
    let mut out = format!(
        "Annotation thread {} on artifact {}@{} was assigned to you as {}. The thread:\n",
        head.thread, head.artifact, head.version, head.task,
    );
    if out.len() > max_bytes {
        out.truncate(out.floor_char_boundary(max_bytes));
        return out;
    }
    let available = max_bytes - out.len();
    out.push_str(&transcript[..transcript.floor_char_boundary(available)]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_transcript_joins_comments_by_one_line_break() {
        assert_eq!(thread_transcript(&["first", "second"]), "first\nsecond");
        assert_eq!(thread_transcript(&[]), "");
    }

    #[test]
    fn a_briefing_with_no_bound_set_holds_the_whole_thread() {
        let head = BriefingHead {
            thread: "t1",
            artifact: "a1",
            version: 3,
            task: "task-1",
        };
        let long = "x".repeat(100_000);
        assert!(thread_briefing(&head, &long, usize::MAX).ends_with(&long));
    }
}
