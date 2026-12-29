//! Memory returns the pin of the stored row, even when the answer must omit its readers.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::core_body::part_a::memory::{
    KindSelection, READ_BY_KIND, READ_BY_PLACE, READ_ROW, SeenRow, TableSelection,
};
use core_gate::open::vault_place;
use core_memory::KIND_CONTACT;
use core_rows::memory::{EntityBody, entity_draft};
use core_rows::readers::Readers;
use core_rows::store::{Batch, View};
use laboratory::*;

#[test]
fn memory_read_by_kind_and_read_row_expose_exact_row_version_matching_row_hash() {
    let mut lab = Lab::rooted();
    let key = lab.keep_entity(OWNER, KIND_CONTACT, "Mina", vault_place());
    let stored = lab.rows().get(&key).unwrap();
    assert!(stored.readers.is_none());
    let kind = KindSelection {
        kind: KIND_CONTACT,
        limit: 0,
    };
    let table = TableSelection {
        table: key.table.clone(),
        limit: 0,
    };
    let one: Option<SeenRow> = lab.read(OWNER, READ_ROW, &key);
    let by_kind: Vec<SeenRow> = lab.read(OWNER, READ_BY_KIND, &kind);
    let by_place: Vec<SeenRow> = lab.read(OWNER, READ_BY_PLACE, &table);
    for seen in [
        one.as_ref().unwrap(),
        by_kind.iter().find(|s| s.key == key).unwrap(),
        by_place.iter().find(|s| s.key == key).unwrap(),
    ] {
        assert_eq!(seen.version, stored.version());
        assert_eq!(seen.version, seen.row.version());
        let json = serde_json::to_value(seen).unwrap();
        assert_eq!(json["version"], stored.version().to_hex());
        assert_eq!(json["version"].as_str().unwrap().len(), 66);
    }
}

#[test]
fn memory_read_by_kind_version_changes_after_row_update() {
    let mut lab = Lab::rooted();
    let key = lab.keep_entity(OWNER, KIND_CONTACT, "Mina", vault_place());
    let kind = KindSelection {
        kind: KIND_CONTACT,
        limit: 0,
    };
    let by_kind = |lab: &mut Lab| {
        let rows: Vec<SeenRow> = lab.read(OWNER, READ_BY_KIND, &kind);
        rows.into_iter().find(|s| s.key == key).unwrap()
    };
    let before = by_kind(&mut lab);
    let updated = EntityBody::new(KIND_CONTACT, "Mina Lee");
    let held = entity_draft(entity_of(&key), vault_place(), &updated)
        .with_readers(Some(Readers::named([lab.owner.0])));
    lab.plant(Batch::new().put(held));

    let stored = lab.rows().get(&key).unwrap();
    assert!(stored.readers.is_some());
    let after = by_kind(&mut lab);
    assert_ne!(after.version, before.version);
    let one: Option<SeenRow> = lab.read(OWNER, READ_ROW, &key);
    for seen in [after, one.unwrap()] {
        assert_eq!(seen.version, stored.version());
        assert!(seen.row.readers.is_none());
    }
}
