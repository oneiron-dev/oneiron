//! Row `a-vault-is-larger-than-its-memory`: an erase leaves no file with the erased turn.
//!
//! A turn is written through the Gate, compacted into a file of pages by a tick, merged with the
//! files of later ticks, and read by a reader that keeps that moment. Then it is erased. When the
//! erase says done on this machine, every file of the store's folder, opened with the folder's
//! key and unpacked, holds no word of the turn: no page of rows, no entry made from rows, no
//! feed, no record of the journal. The reader of before lets go at its next read
//! (`store.moment_gone`), and the erase did not wait for it.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::setting::Value;
use core_gate::core_body::part_a::memory;
use core_gate::tables::keys::COMPACTION_THRESHOLD_BYTES;
use core_memory::PresenceState;
use core_memory::shapes::KIND_RECORD;
use core_rows::store::View;
use core_rows::store::words::MOMENT_GONE;
use laboratory::*;

/// Words that no other row of the vault holds.
const WORDS: [&str; 3] = ["quorvath", "mindlewick", "sarrowfen"];

/// The files of rows that the journal's head names, by name.
fn files_of_rows(lab: &mut Lab) -> Vec<String> {
    let listed = lab.unpacked().listed.into_iter();
    let of_rows = listed.filter(|file| !file.made_from_rows && !file.of_words);
    of_rows.map(|file| file.name).collect()
}

/// Records are kept and the vault ticks until its ticks wrote a file of rows more than `had`.
fn kept_until_compacted(lab: &mut Lab, had: &[String], round: usize) -> Vec<String> {
    for n in 0..40 {
        lab.keep(
            OWNER,
            KIND_RECORD,
            &format!("a note {round} {n}"),
            world("home"),
        );
        lab.tick();
        let now = files_of_rows(lab);
        if now.iter().any(|name| !had.contains(name)) {
            return now;
        }
    }
    panic!("no tick compacted: {had:?}");
}

#[test]
fn an_erase_leaves_no_file_with_the_turn_and_waits_for_no_reader() {
    let mut lab = Lab::rooted();
    // The ticks compact as soon as the journal holds more than their last file.
    lab.set(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
    let home = world("home");
    let turn = lab.keep(OWNER, KIND_RECORD, &WORDS.join(" "), home);

    // Compacted: the turn lies in a file of pages. Merged: that file went into a later one.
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
    let before = lab.unpacked();
    assert_eq!((before.unopened, &before.unlisted), (0, &Vec::new()));
    for word in WORDS {
        assert!(
            before.holds(word.as_bytes()),
            "{word} is in a file before the erase"
        );
    }

    // A reader that keeps the moment of before.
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

    let after = lab.unpacked();
    assert_eq!((after.unopened, &after.unlisted), (0, &Vec::new()));
    for word in WORDS {
        assert!(
            !after.holds(word.as_bytes()),
            "{word} is in no file after the erase"
        );
    }
    // The reader of before was not waited for, and its next read does not answer "no such row".
    assert!(reader.get(&turn).is_none());
    assert_eq!(
        reader.fault().map(|refusal| refusal.word),
        Some(MOMENT_GONE)
    );
}
