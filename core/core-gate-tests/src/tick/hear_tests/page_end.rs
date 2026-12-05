//! Where a page of the feed ends does not split the changes that wait together (the switch's join 4, piece 0: every
//! commit now holds a receipt and its signature, and a page of entries ended between a turn and its first message,
//! so the entry that hears was told of them in two stretches and armed the turn twice).

use super::*;

/// Two notes written before one tick, with 200 of the Owner's reads between them (each a commit of the Gate's own
/// receipt and its signature: more than a page of entries), are told in ONE stretch at that tick, as two notes
/// written side by side are: the stretch has room, so it reads on past the full page.
#[test]
fn g2_changes_that_wait_together_are_told_in_one_stretch_whatever_page_of_the_feed_ends_between_them() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    note(&mut gate, &WRITE, "before the reads", 2_000);
    for n in 0..200u64 {
        done(call(&mut gate, &format!("read {n}"), "grant.show", &(), vault_place(), at(2_001 + n)));
    }
    note(&mut gate, &WRITE, "after the reads", 3_000);
    for tick in 0..3 {
        quiet_tick(&mut gate, 3_100 + tick * 100);
    }
    let both = vec![told("Written", "before the reads", "readable"), told("Written", "after the reads", "readable")];
    assert_eq!(log(&gate), [both], "one stretch of the two changes, each once");
}
