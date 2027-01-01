//! TRIAL[gate-j7c-1]. A shared word count was hidden from writers with partial visibility,
//! making subsequent writes stale. Counts now come directly from word documents.

use super::heard_change::put;
use core_pack_api::base::register::Name;
use proofs_host::{Build, Vault};

const TABLE_COUNT: Name = Name::new("memory.index.words.count");

const TABLE_DOCUMENT: Name = Name::new("memory.index.words.document");

#[test]
fn repeated_notes_of_two_writers_at_one_place_all_land_and_no_shared_count_is_stored() {
    let mut vault =
        Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    let member = vault.let_in("a member", Some(super::home()));
    let documents_before = vault
        .rows_and_reopen()
        .iter()
        .filter(|(key, _)| key.table == TABLE_DOCUMENT)
        .count();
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
    assert_eq!(
        documents_now - documents_before,
        notes.len(),
        "one word document more for each note: the counts are summed from them"
    );
    assert!(rows.iter().all(|(key, _)| key.table != TABLE_COUNT), "no row of the shared count");
    vault.reopen();
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != TABLE_COUNT), "nor after a reopen");
}
