//! The repeated-note case the plan for the blocked packs names: the old windowed `gate.stale` (TRIAL[gate-j7c-1] in
//! `core/core-gate-read/src/view.rs`). A shared word count per partition was withheld from a writer who saw the
//! partition only in part, so that writer's index upkeep expected it absent and every later put in the partition
//! was refused `gate.stale`. Since Memory's fourth pass the count is summed at read time and its table stays empty;
//! this test holds that with exact keys through the base host.

use super::heard_change::put;
use core_pack_api::base::register::Name;
use proofs_host::{Build, Vault};

/// The table of the shared counts, `core_memory::index::TABLE_COUNT`: declared, and written by nothing.
const TABLE_COUNT: Name = Name::new("memory.index.words.count");

/// The table of the word documents, `core_memory::index::TABLE_DOCUMENT`: one per indexed row.
const TABLE_DOCUMENT: Name = Name::new("memory.index.words.document");

fn documents(vault: &mut Vault) -> usize {
    let count = vault.stored_rows().iter().filter(|(key, _)| key.table == TABLE_DOCUMENT).count();
    vault.reopen();
    count
}

/// The door: repeated notes of two writers, the Owner and a member, put in turn at one place, land every one (a
/// `gate.stale` fails the put), the index holds a word document for each, and no row of the shared count is
/// stored, before or after a reopen: no writer's upkeep can expect a count another writer wrote.
#[test]
fn repeated_notes_of_two_writers_at_one_place_all_land_and_no_shared_count_is_stored() {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    let member = vault.let_in("a member", Some(super::home()));
    let documents_before = documents(&mut vault);
    let mut notes = Vec::new();
    for round in 0..3 {
        notes.push(put(&mut vault, None, &format!("the owner's note number {round}")));
        notes.push(put(&mut vault, Some(member.key), &format!("the member's note number {round}")));
    }
    vault.ticks(8);
    let rows = vault.stored_rows();
    for note in &notes {
        assert!(rows.iter().any(|(key, _)| key == note), "the note {note:?} is stored");
    }
    let documents_now = rows.iter().filter(|(key, _)| key.table == TABLE_DOCUMENT).count();
    assert_eq!(documents_now - documents_before, notes.len(), "one word document more for each note: the counts are summed from them");
    assert!(rows.iter().all(|(key, _)| key.table != TABLE_COUNT), "no row of the shared count");
    vault.reopen();
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != TABLE_COUNT), "nor after a reopen");
}
