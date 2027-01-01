//! Deleting a row from another core table must leave it intact, even after an Owner confirms an erase.

use super::memory_from_a_body::vault;
use super::{home, vault_place};
use core_gate::CallAnswer;
use core_gate::core_body::part_a::memory::{DELETE, DELETE_OWN, ERASE};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::MEMORY;
use core_pack_api::rows::store::RowKey;
use proofs_host::Vault;
use std::collections::BTreeMap;

fn stored_keys(vault: &mut Vault) -> Vec<RowKey> {
    vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(_, row)| !row.body.is_empty())
        .map(|(key, _)| key)
        .collect()
}

#[test]
fn a_delete_or_an_erase_asked_for_a_row_of_another_notion_is_refused_and_the_row_stands() {
    let mut vault = vault();
    let of_other_notions: BTreeMap<_, _> = stored_keys(&mut vault)
        .into_iter()
        .filter(|key| !key.table.is_under(&MEMORY) && !key.table.is_under(&super::library::PACK))
        .map(|key| (key.table.clone(), key))
        .collect();
    assert!(
        of_other_notions.len() > 5,
        "a rooted vault holds rows of several notions: {:?}",
        of_other_notions.keys().collect::<Vec<_>>()
    );
    let no_such_row = Name::new("memory.no_such_row");
    for key in of_other_notions.values() {
        for (verb, place) in [
            (DELETE, vault_place()),
            (DELETE, home()),
            (DELETE_OWN, vault_place()),
            (DELETE_OWN, home()),
            (ERASE, vault_place()),
        ] {
            match vault.call_at(None, verb.clone(), key, place) {
                CallAnswer::Refused { refusal, .. } => {
                    assert_eq!(refusal.word, no_such_row, "{verb} asked with a key in {}: {}", key.table, refusal.why)
                }
                // An Owner's erase is held for his own confirm before its body runs: the body refuses it when it is taken on.
                CallAnswer::Held { held, .. } if verb == ERASE => {
                    vault.answer_the_ask_of(held);
                    let (_, refusals) = vault.ticks_and_refusals(8);
                    let refused: Vec<_> = refusals.into_iter().map(|r| r.word).collect();
                    assert_eq!(
                        refused,
                        [no_such_row.clone()],
                        "the confirmed erase asked with a key in {} ends refused",
                        key.table
                    );
                }
                other => panic!("{verb} asked with a key in {} is refused: {other:?}", key.table),
            }
        }
    }
    let after = stored_keys(&mut vault);
    for key in of_other_notions.values() {
        assert!(after.contains(key), "the row in {} stands", key.table);
    }
}
