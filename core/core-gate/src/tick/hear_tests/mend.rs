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

/// The keys of the told marks the core keeps.
fn mark_keys(gate: &Gate) -> Vec<Vec<u8>> {
    gate.store.snapshot().scan(&crate::kinds::TABLE_HEARD, b"").into_iter().map(|(key, _)| key).collect()
}

fn first_words(lines: &[Vec<String>]) -> Vec<Vec<&str>> {
    lines.iter().map(|stretch| stretch.iter().map(|line| line.split(' ').next().unwrap_or_default()).collect()).collect()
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

/// A pack removed and installed again starts at its second install: it is told nothing of what was written while
/// it was away, and it inherits neither the cursor nor the told marks of its first install.
#[test]
fn g2_a_pack_removed_and_installed_again_starts_at_the_second_install() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    memo(&mut gate, "before", 2_000);
    quiet_tick(&mut gate, 2_100);
    assert_eq!(first_words(&log(&gate)), [["Written"]]);
    done(call(&mut gate, "off", "pack.switch_off", &EAR, vault_place(), at(2_200)));
    done(call(&mut gate, "remove", "pack.remove", &EAR, vault_place(), at(2_210)));
    quiet_tick(&mut gate, 2_250);
    assert!(mark_keys(&gate).is_empty(), "the marks of the removed pack went with it");
    memo(&mut gate, "while it was away", 2_300);
    quiet_tick(&mut gate, 2_350);
    done(call_framed(&mut gate, "install ear again", &Name::new("pack.install"), ActInput { args: ear().encode(), ..ActInput::default() }, vault_place(), at(2_400)));
    quiet_tick(&mut gate, 2_450);
    quiet_tick(&mut gate, 2_460);
    memo(&mut gate, "after the second install", 2_500);
    for tick in 0..3 {
        quiet_tick(&mut gate, 2_600 + tick * 100);
    }
    let told: usize = log(&gate).iter().map(Vec::len).sum();
    assert_eq!(told, 2, "one line of the first install and one of the second; nothing of the time between: {:?}", log(&gate));
}

/// What the entry deletes itself is not told back to it either: told of a note for the first time, the entry
/// deletes that note in the same act. Its going is the entry's own doing, and no later stretch tells it.
#[test]
fn g2_a_row_the_entry_deletes_in_the_act_that_first_heard_of_it_is_not_told_back() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    note(&mut gate, &WRITE, "burn", 2_000);
    for tick in 0..4 {
        quiet_tick(&mut gate, 2_100 + tick * 100);
    }
    assert_eq!(log(&gate), [[told("Written", "burn", "readable")]], "the entry's own delete was told back to it");
    assert!(mark_keys(&gate).is_empty(), "no mark is left of a row that went in the act that heard of it");
}

/// A stretch holds no more than the job says, also when ONE commit changed more rows than that: six notes written
/// by one act are told in a stretch of four and a stretch of two, each once.
#[test]
fn g2_one_commit_that_changes_more_rows_than_a_stretch_holds_is_told_in_bounded_stretches() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    note(&mut gate, &WRITE, "six n", 2_000);
    for tick in 0..6 {
        quiet_tick(&mut gate, 2_100 + tick * 100);
    }
    let heard = log(&gate);
    assert_eq!(heard.iter().map(Vec::len).collect::<Vec<_>>(), [4, 2], "no stretch is longer than the four the job declares: {heard:?}");
    let mut told_of: Vec<String> = heard.into_iter().flatten().collect();
    told_of.sort();
    told_of.dedup();
    assert_eq!(told_of, (0..6).map(|n| told("Written", &format!("n{n}"), "readable")).collect::<Vec<_>>(), "each of the six once");
}
