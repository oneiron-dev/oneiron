// PORTED FROM crates/oneiron/src/memory/diary_read.rs @ fc850abbb26
//! The reason a read of another's note may state (NOTE-I4). Nobody owes one, the vault's Owner least of all: a reason
//! that is given is kept, in one line, on the record of the read where `notes.locked_access_log` leaves one.
// CHOICE[NOTE-6] a read that is recorded is one the Gate records (`VerbDecl::logged_in`): the body writes nothing.

/// The reason as a record keeps it: each line trimmed and the lines joined into one; empty where none is stated.
pub fn diary_read_reason(reason: &str) -> String {
    let lines = reason.split(['\n', '\r']).map(str::trim);
    lines
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
