//! The doors the second reading of need G2 asked for: each through the same rooted vault and the same two packs as
//! the doors above, by `open`, `call` and `tick` only.

use super::*;

/// The keys of the told marks the core keeps.
fn mark_keys(gate: &Gate) -> Vec<Vec<u8>> {
    gate.store.snapshot().scan(&crate::kinds::TABLE_HEARD, b"").into_iter().map(|(key, _)| key).collect()
}

/// A told mark holds no byte of the heard row's own key: the note's key is its text, and the mark that says the
/// pack was told of it is keyed by a fingerprint.
#[test]
fn g2_a_told_mark_does_not_hold_the_heard_rows_key() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let text = "a note whose key is its text";
    note(&mut gate, &WRITE, text, 2_000);
    quiet_tick(&mut gate, 2_100);
    let marks = mark_keys(&gate);
    assert_eq!(marks.len(), 1, "the pack was told of the note");
    assert!(!marks[0].windows(text.len()).any(|part| part == text.as_bytes()), "the mark's key holds the row's key in the clear");
}
