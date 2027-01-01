//! For `a-vault-is-larger-than-its-memory`, erasure must evict the turn from merged pages
//! and the journal even while a reader still holds an older snapshot.

use crate::laboratory::*;
use core_decls::setting::Value;
use core_gate::core_body::part_a::memory;
use core_gate::tables::keys::COMPACTION_THRESHOLD_BYTES;
use core_memory::PresenceState;
use core_memory::shapes::KIND_RECORD;
use core_rows::store::View;
use core_rows::store::words::MOMENT_GONE;

const WORDS: [&str; 3] = ["quorvath", "mindlewick", "sarrowfen"];

fn kept_until_compacted(lab: &mut Lab, had: &[String], round: usize) -> Vec<String> {
    for n in 0..40 {
        lab.keep(
            OWNER,
            KIND_RECORD,
            &format!("a note {round} {n}"),
            world("home"),
        );
        lab.tick_ok();
        let now = lab.files_of_rows();
        if now.iter().any(|name| !had.contains(name)) {
            return now;
        }
    }
    panic!("no tick compacted: {had:?}");
}

#[test]
fn an_erase_leaves_no_file_with_the_turn_and_waits_for_no_reader() {
    let mut lab = Lab::rooted();
    lab.set(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
    let home = world("home");
    let turn = lab.keep(OWNER, KIND_RECORD, &WORDS.join(" "), home);

    let first = kept_until_compacted(&mut lab, &[], 0);
    let mut files = first.clone();
    for round in 1..40 {
        if !files.iter().any(|name| first.contains(name)) {
            break;
        }
        files = kept_until_compacted(&mut lab, &files, round);
    }
    let merged = !files.iter().any(|name| first.contains(name));
    assert!(
        merged,
        "the first file went into a merge: {first:?}, then {files:?}"
    );
    lab.assert_on_disk(&WORDS, true);

    let reader = lab.rows();
    assert!(reader.get(&turn).is_some() && reader.fault().is_none());

    let erase = lab.call_at(OWNER, memory::ERASE, &turn, home);
    lab.settled(erase);
    lab.rest();
    let (stage, _) = core_memory::erase_case(&lab.rows(), &turn).expect("the case of the erase");
    assert_eq!(
        stage,
        PresenceState::ErasedCompleteInVault,
        "the erase says done"
    );

    lab.assert_on_disk(&WORDS, false);
    assert!(reader.get(&turn).is_none());
    assert_eq!(
        reader.fault().map(|refusal| refusal.word),
        Some(MOMENT_GONE)
    );
}
