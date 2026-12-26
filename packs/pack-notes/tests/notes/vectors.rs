//! Vector upkeep in the served vault, including changes to a note's document alone.

use crate::laboratory::{key, locked};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, document_op_key};
use core_pack_api::rows::store::ReaderRule;
use pack_notes::{declaration, kinds};
use proofs_host::program::{Home, read, wait_for};
use proofs_host::{embedder, holds};
use serde_json::json;
use std::collections::BTreeMap;

const WORK_VECTOR: Name = Name::new("memory.index.vector");
const TEXT: Name = Name::new("memory.index.vector.text");
const VECTOR: Name = Name::new("memory.index.vector.entry");

/// The raw entries, including nodes in any space. A scoped search alone cannot prove erasure.
fn entries(home: &Home, note: Id) -> BTreeMap<Name, Vec<u8>> {
    let rows = wait_for("the stored rows", || home.machine.rows_so_far());
    rows.into_iter()
        .filter(|(k, _)| k.table.is_under(&WORK_VECTOR) && k.key.ends_with(&note.to_stored()))
        .map(|(k, row)| (k.table, row.body))
        .collect()
}

/// Both the text kept for a fill and the filled vector must name this exact text.
fn filled(home: &Home, note: Id, document: &str) {
    home.embedded(1);
    let rows = entries(home, note);
    let text = format!("Canopy observation {document}");
    let fingerprint = Id::of(Purpose::new("memory.index.text"), &[text.as_bytes()]);
    assert!(holds(&rows[&TEXT], text.as_bytes()));
    assert!(rows[&TEXT].ends_with(&fingerprint.to_stored()));
    assert!(holds(&rows[&VECTOR], &fingerprint.to_stored()));
}

#[test]
fn notes_note_is_vector_indexed_reindexed_on_edit_and_purged_on_erase_while_private_note_stays_out()
{
    let pack = declaration();
    let declared = |name| pack.kinds.iter().find(|kind| kind.name == name).unwrap();
    let note = declared(kinds::NOTE);
    assert!(note.indexed.words && note.indexed.vector);
    let private = declared(kinds::PRIVATE_NOTE);
    assert!(matches!(private.readers, ReaderRule::Holders));
    assert!(!private.indexed.vector);

    let mut home = Home::with(&["notes", embedder::PACK]);
    home.never_ask();
    let made = home.note("observation", "Canopy", "cedar.grove", &[]);
    let shared = read::<Id>(&made["note"]);
    let diary = home.owner(
        "notes.create",
        json!(locked("diary", "Lock", "cedar.grove")),
    );
    let hidden = read::<Id>(&diary["note"]);

    // Without an embedder the work stays on disk. Only the public note is owed a fill.
    home.stop();
    let work = home.machine.closed_store().markers(&WORK_VECTOR);
    let owed = |id: Id| work.iter().any(|m| m.key.ends_with(&id.to_stored()));
    assert!(owed(shared));
    assert!(!owed(hidden));
    home.open();
    assert!(entries(&home, hidden).is_empty());

    // The word index keeps the dotted token whole. Only the embedder sees two words.
    let query = json!({
        "words": "cedar grove", "vector": null, "tables": [TABLE_ENTITY], "limit": 5
    });
    let found = |home: &Home| {
        let hits = home.owner("memory.search", query.clone());
        hits.as_array()
            .unwrap()
            .iter()
            .any(|h| h["key"] == json!(key(shared)))
    };
    assert!(!found(&home));
    home.embeds(64);
    filled(&home, shared, "cedar.grove");
    wait_for("a vector-only hit", || found(&home).then_some(()));

    let edit = home.owner(
        "memory.edit_document",
        json!({
            "entity": shared, "offset": 0, "remove": 0, "insert": "birch ",
            "source": "UserStated", "written_from": []
        }),
    );
    filled(&home, shared, "birch cedar.grove");
    let op = document_op_key(EntityId(shared), read(&edit["pin"]));
    home.owner("memory.delete", json!(op));
    filled(&home, shared, "cedar.grove");

    home.owner("notes.archive", json!({"note": shared}));
    assert!(entries(&home, shared).is_empty());
    home.owner("notes.restore", json!({"note": shared}));
    filled(&home, shared, "cedar.grove");
    home.owner("memory.erase", json!(key(shared)));
    assert!(entries(&home, shared).is_empty());

    let next = home.note("observation", "Canopy", "redwood", &[]);
    let other = read(&next["note"]);
    filled(&home, other, "redwood");
    home.owner("memory.delete", json!(key(other)));
    assert!(entries(&home, other).is_empty());
    assert!(entries(&home, hidden).is_empty());
}
