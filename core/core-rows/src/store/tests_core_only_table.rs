//! Which tables are the core's alone ([`core_only_table`]): the fence Memory's delete, erase and arriving marks and
//! the Gate's commit check ask, in one place.

use super::*;

#[test]
fn a_table_of_another_notion_is_the_cores_alone_and_a_table_of_memorys_or_of_a_pack_is_not() {
    for (table, notion) in [("grant.grant", "grant"), ("setting.value", "setting"), ("vault.head", "vault"), ("gate.receipt", "gate"), ("store.copy", "store"), ("people", "people")] {
        assert_eq!(core_only_table(&Name::new(table)), Some(&Name::new(notion)), "{table} is written by its notion alone");
    }
    for table in ["memory.record", "memory.entity", "memory.lineage", "memory.index.words", "notes.note", "grants.slate", "peoples.card"] {
        assert_eq!(core_only_table(&Name::new(table)), None, "{table} is Memory's or a pack's");
    }
}
