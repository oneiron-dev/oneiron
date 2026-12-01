// PORTED FROM crates/oneiron/src/anchored_annotation/threads.rs @ fc850abbb26
//! The text of a thread: a comment's check, the order of a thread's comments, the whole transcript and the capped
//! briefing a task the caller made is handed. Old lines 867-899 of `threads.rs` (`comments_from_active_claims`'s
//! order, `validate_comment_text`) and the whole of `crates/oneiron/src/anchored_annotation/threads/brief_text.rs`
//! (lines 1-80: `thread_transcript`, `agent_briefing`).
//!
//! A long comment is one comment (no cut into parts). The caller makes the task (CHOICE[ART-4]); this module only
//! writes the words it is handed.

use std::cmp::Ordering;

/// The most bytes of the briefing a task is handed: the old `CONTEXT_SPEC_MAX_TEXT_BYTES` (8,192).
pub const BRIEFING_MAX_BYTES: usize = 8192;

/// The most bytes one transcript holds: a ceiling that keeps the process alive (the old code reserved the exact
/// bytes from the machine's memory budget first), not a policy.
pub const TRANSCRIPT_BYTES_CEILING: usize = 1 << 28;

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

/// Why a transcript was not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranscriptRefused {
    /// The comments with their separators hold more than [`TRANSCRIPT_BYTES_CEILING`] bytes.
    BytesCeilingPassed { ceiling: usize },
}

/// The whole thread, its comments in order joined by one line break. The exact size is counted before a byte is
/// copied.
pub fn thread_transcript(comments: &[&str]) -> Result<String, TranscriptRefused> {
    thread_transcript_under(comments, TRANSCRIPT_BYTES_CEILING)
}

fn thread_transcript_under(comments: &[&str], ceiling: usize) -> Result<String, TranscriptRefused> {
    let mut total: u128 = comments.iter().map(|text| text.len() as u128).sum();
    total += comments.len().saturating_sub(1) as u128;
    let capacity = usize::try_from(total)
        .ok()
        .filter(|&bytes| bytes <= ceiling)
        .ok_or(TranscriptRefused::BytesCeilingPassed { ceiling })?;
    let mut out = String::with_capacity(capacity);
    for (index, text) in comments.iter().enumerate() {
        if index != 0 {
            out.push('\n');
        }
        out.push_str(text);
    }
    Ok(out)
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
/// `max_bytes` (default [`BRIEFING_MAX_BYTES`]), cut at a character's edge. The discarded tail is never copied.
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

    const HEAD: BriefingHead<'static> = BriefingHead { thread: "t1", artifact: "a1", version: 3, task: "task-1" };

    #[test]
    fn an_empty_comment_is_refused_and_a_long_one_is_one_comment() {
        assert_eq!(check_comment_text(""), Err(CommentRefused::Empty));
        assert_eq!(check_comment_text(&"x".repeat(100_000)), Ok(()));
    }

    #[test]
    fn comments_are_ordered_by_moment_then_by_id() {
        let mut comments = vec![(5, "b"), (2, "z"), (5, "a")];
        comments.sort_by(|a, b| comment_order(*a, *b));
        assert_eq!(comments, vec![(2, "z"), (5, "a"), (5, "b")]);
    }

    #[test]
    fn the_transcript_joins_comments_by_one_line_break() {
        assert_eq!(thread_transcript(&["first", "second"]).unwrap(), "first\nsecond");
        assert_eq!(thread_transcript(&[]).unwrap(), "");
    }

    #[test]
    fn a_transcript_past_the_ceiling_is_refused_naming_it() {
        // "ab" + "\n" + "cd" is five bytes.
        assert_eq!(thread_transcript_under(&["ab", "cd"], 4), Err(TranscriptRefused::BytesCeilingPassed { ceiling: 4 }));
        assert_eq!(thread_transcript_under(&["ab", "cd"], 5).unwrap(), "ab\ncd");
    }

    #[test]
    fn the_briefing_names_the_thread_and_cuts_the_transcript_at_a_characters_edge() {
        let whole = thread_briefing(&HEAD, "first\nsecond", BRIEFING_MAX_BYTES);
        assert_eq!(whole, "Annotation thread t1 on artifact a1@3 was assigned to you as task-1. The thread:\nfirst\nsecond");
        let header = thread_briefing(&HEAD, "", BRIEFING_MAX_BYTES).len();
        // Two bytes of room before a three-byte character: it is not cut in half.
        let cut = thread_briefing(&HEAD, "ab€cd", header + 3);
        assert!(cut.ends_with("ab"));
        let tight = thread_briefing(&HEAD, "whatever", 10);
        assert_eq!(tight, "Annotation");
    }
}
