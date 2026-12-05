//! What every pack owes (the guide, part 6) beyond the gate's sentences: installed and used with no step by hand is
//! every test's set-up; close, reopen and tick is in sentence 6's test; the second reader is sentence 4's. Here:
//! the erase.

use crate::*;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_code_workspace::PACK;

fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table.is_under(&PACK) || row.kind.is_under(&PACK));
    let named = rows.map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    vault.reopen();
    named
}

/// The area is written from its repository's row: the repository's erase takes it, with this pack switched off.
#[test]
fn an_erase_of_the_repository_takes_its_areas_with_the_body_switched_off() {
    let mut vault = vault();
    let (repository, commit) = repository(&mut vault);
    let (task, _) = a_try(&mut vault, None, "work in an area");
    let area = open(&mut vault, None, repository, commit, task);
    vault.ticks(2);
    // Where the area sits before the erase: one row of the pack's, holding the area's id.
    assert_eq!(rows_of_the_pack(&mut vault), vec![format!("{} ({})", pack_code_workspace::kinds::AREA, pack_code_workspace::kinds::AREA)]);
    assert!(vault.tables_holding(&area.to_stored()).iter().any(|table| table.contains("workspace.area")), "the area's row holds its id");
    vault.reopen();
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, repository), home());
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no row of the pack's is left of the erased repository");
}
