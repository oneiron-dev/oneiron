// PORTED FROM crates/oneiron/src/skill_optimize/brief.rs @ fc850abbb26
//! The bounds of the writer's brief and the rule that a brief rests on development cases only.
//!
//! The brief carries the target's files whole, in path order, while the count, per-file and total bounds hold, and
//! by path only past them. Evidence that cites nothing, or cites any held-out receipt, is not shown: a draft must not
//! be fitted to its own exam. Which receipt is held out is the core's hash of the pair (target, receipt), handed in.

/// Most files a brief carries whole, and most files one draft may replace.
pub const BRIEF_FILES_MAX: usize = 16;
/// Largest file a brief carries whole, and largest replacement text a draft may give one file, in bytes.
pub const BRIEF_FILE_MAX_BYTES: usize = 16 * 1024;
/// Most bytes of file text one brief carries whole, and one draft gives its files together.
pub const BRIEF_FILES_MAX_BYTES: usize = 64 * 1024;
/// The longest rationale of a writer, in bytes.
pub const RATIONALE_MAX_BYTES: usize = 1024;

/// One file as the brief carries it: whole, or by path only once past the bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BriefFile {
    pub path: String,
    pub content: Option<String>,
}

/// `texts` as the brief carries them, in the order given (the caller gives path order): whole while the bounds hold,
/// by path only for a file past them; a later small file may still be carried whole.
pub fn bounded_brief_files(texts: Vec<(String, String)>) -> Vec<BriefFile> {
    let (mut carried, mut bytes) = (0_usize, 0_usize);
    texts
        .into_iter()
        .map(|(path, text)| {
            let fits = carried < BRIEF_FILES_MAX
                && text.len() <= BRIEF_FILE_MAX_BYTES
                && bytes + text.len() <= BRIEF_FILES_MAX_BYTES;
            if fits {
                carried += 1;
                bytes += text.len();
            }
            BriefFile {
                path,
                content: fits.then_some(text),
            }
        })
        .collect()
}

/// Every receipt the evidence cites falls on the development side of the split; fail-closed on an empty citation
/// list (under-showing evidence costs a draft some context; over-showing it fits the draft to its own exam).
pub fn rests_only_on_development<'a>(
    evidence: impl IntoIterator<Item = &'a str>,
    is_held_out: impl Fn(&str) -> bool,
) -> bool {
    let mut cited = false;
    for receipt in evidence {
        if is_held_out(receipt) {
            return false;
        }
        cited = true;
    }
    cited
}

/// A writer's text (a rationale, a description): not blank, at most `max_bytes` long (old `dials.rs::validate_text`).
pub fn writer_text_valid(value: &str, max_bytes: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max_bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_carried_whole_while_the_bounds_hold_and_by_path_past_them() {
        let big = "x".repeat(BRIEF_FILE_MAX_BYTES + 1);
        let files = bounded_brief_files(vec![
            ("a.md".into(), "short".into()),
            ("b.md".into(), big),
            ("c.md".into(), "also short".into()),
        ]);
        assert_eq!(files[0].content.as_deref(), Some("short"));
        assert_eq!(
            files[1].content, None,
            "past the per-file bound: by path only"
        );
        assert_eq!(files[2].content.as_deref(), Some("also short"));
        let many: Vec<_> = (0..=BRIEF_FILES_MAX)
            .map(|n| (format!("{n:02}.md"), "t".to_owned()))
            .collect();
        assert_eq!(
            bounded_brief_files(many)
                .iter()
                .filter(|file| file.content.is_some())
                .count(),
            BRIEF_FILES_MAX
        );
    }

    #[test]
    fn a_brief_rests_on_development_cases_only_and_fails_closed_on_none() {
        let held_out = |receipt: &str| receipt.ends_with("-held");
        assert!(rests_only_on_development(["r1", "r2"], held_out));
        assert!(!rests_only_on_development(["r1", "r2-held"], held_out));
        assert!(!rests_only_on_development([], held_out));
        assert!(
            writer_text_valid("why", RATIONALE_MAX_BYTES)
                && !writer_text_valid(" ", RATIONALE_MAX_BYTES)
        );
    }
}
