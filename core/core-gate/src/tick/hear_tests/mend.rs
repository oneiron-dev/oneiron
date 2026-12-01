//! The doors the second reading of need G2 asked for: each through the same rooted vault and the same two packs as
//! the doors above, by `open`, `call` and `tick` only.

use super::*;

/// A change is heard after a full page of the Gate's own receipts. 300 reads by the Owner leave 300 commits that
/// hold a receipt and nothing else; then a note is written. A page that tells nothing and is full is passed, so
/// the next page reaches the note: the pack is not left deaf.
#[test]
fn g2_a_change_after_a_full_page_of_receipts_is_still_heard() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    for n in 0..300u64 {
        done(call(&mut gate, &format!("read {n}"), "grant.show", &(), vault_place(), at(2_000 + n)));
    }
    note(&mut gate, &WRITE, "after the reads", 3_000);
    for tick in 0..4 {
        quiet_tick(&mut gate, 3_100 + tick * 100);
    }
    assert_eq!(log(&gate), [[told("Written", "after the reads", "readable")]], "the change behind a full page of receipts is told once");
}
