// PORTED FROM crates/oneiron/src/memory/diary_read.rs @ fc850abbb26
//! A diary read with a reason (NOTE-I4): every read of another's diary states its reason in one
//! non-empty line; the record the author reads keeps it trimmed. Who may read, the author's review
//! and the record are the Gate's, Check-in's and the spine's (lines 145 to 228 of the old file).
// CHOICE[NOTE-6] a diary read is a read the Gate records (`VerbDecl::logged_in`): the body writes nothing.

/// The reason is empty or spans more than one line (`notes.reason_missing`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReasonMissing;

/// The reason a diary read states, trimmed: refused when empty or when it holds a line break.
pub fn diary_read_reason(reason: &str) -> Result<&str, ReasonMissing> {
    let reason = reason.trim();
    if reason.is_empty() || reason.contains(['\n', '\r']) {
        return Err(ReasonMissing);
    }
    Ok(reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diary_read_states_its_reason_in_one_line() {
        assert_eq!(diary_read_reason("  checking on the agent's mood \n"), Ok("checking on the agent's mood"));
        assert_eq!(diary_read_reason(" \t "), Err(ReasonMissing));
        assert_eq!(diary_read_reason("one\ntwo"), Err(ReasonMissing));
        assert_eq!(diary_read_reason("one\rtwo"), Err(ReasonMissing));
    }
}
