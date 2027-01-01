//! Memory returns the pin of the stored row, even when the answer must omit its readers.

use crate::laboratory::*;
use core_gate::core_body::part_a::memory::{
    KindSelection, READ_BY_KIND, READ_BY_PLACE, READ_ROW, SeenRow, TableSelection,
};
use core_gate::open::vault_place;
use core_memory::KIND_CONTACT;
use core_rows::memory::{EntityBody, entity_draft};
use core_rows::readers::Readers;
use core_rows::store::{Batch, View};

#[test]
fn memory_read_by_kind_and_read_row_expose_exact_row_version_matching_row_hash() {
    let mut lab = Lab::rooted();
    let key = lab.keep_entity(OWNER, KIND_CONTACT, "Mina", vault_place());
    let kind = KindSelection {
        kind: KIND_CONTACT,
        limit: 0,
    };
    let table = TableSelection {
        table: key.table.clone(),
        limit: 0,
    };
    let version = |lab: &mut Lab, private: bool| {
        let stored = lab.rows().get(&key).unwrap();
        assert_eq!(stored.readers.is_some(), private);
        let one: Option<SeenRow> = lab.read(OWNER, READ_ROW, &key);
        let by_kind: Vec<SeenRow> = lab.read(OWNER, READ_BY_KIND, &kind);
        let by_place: Vec<SeenRow> = lab.read(OWNER, READ_BY_PLACE, &table);
        for seen in [
            one.as_ref().unwrap(),
            by_kind.iter().find(|s| s.key == key).unwrap(),
            by_place.iter().find(|s| s.key == key).unwrap(),
        ] {
            assert_eq!(seen.version, stored.version());
            assert!(seen.row.readers.is_none());
            if !private {
                assert_eq!(seen.version, seen.row.version());
            }
            let json = serde_json::to_value(seen).unwrap();
            assert_eq!(json["version"], stored.version().to_hex());
            assert_eq!(json["version"].as_str().unwrap().len(), 66);
        }
        stored.version()
    };
    let before = version(&mut lab, false);
    let updated = EntityBody::new(KIND_CONTACT, "Mina Lee");
    let held = entity_draft(entity_of(&key), vault_place(), &updated)
        .with_readers(Some(Readers::named([lab.owner.0])));
    lab.plant(Batch::new().put(held));
    assert_ne!(version(&mut lab, true), before);
}
