// PORTED FROM crates/oneiron/src/memory/diary_read.rs @ fc850abbb26
//! The reason a read of another's note may state (NOTE-I4). Nobody owes one, the vault's Owner least of all, and none is
//! kept: no open of a note is recorded. A record an older version left still tells its reason, in one line.
// CHOICE[NOTE-6] a read that is recorded is one the Gate records (`VerbDecl::logged_in`): the body writes nothing.

/// The reason as a record tells it: each line trimmed and the lines joined into one; empty where none is stated.
pub fn diary_read_reason(reason: &str) -> String {
    let lines = reason.split(['\n', '\r']).map(str::trim);
    lines
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_kept_trimmed_in_one_line_and_none_is_owed() {
        let kept = "checking on the agent's mood";
        assert_eq!(diary_read_reason("  checking on the agent's mood \n"), kept);
        for none in ["", " \t ", "\n", " \r\n "] {
            assert_eq!(diary_read_reason(none), "", "{none:?} states no reason");
        }
        for two in ["one\ntwo", "one\rtwo", " one \r\n\r\n two "] {
            assert_eq!(diary_read_reason(two), "one two", "{two:?} is one line");
        }
    }
}
