//! The door of Memory's delete and erase for a key that is not Memory's to take: a side row of Memory's own (the
//! lineage of a derived row) and a row of another core notion. Through the Gate, in a rooted vault.

use super::library::{PageArgs, TopicArgs, verbs};
use super::memory_from_a_body::vault;
use super::{home, vault_place};
use core_gate::CallAnswer;
use core_gate::core_body::part_a::memory::{DELETE, DELETE_OWN, ERASE};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::MEMORY;
use core_pack_api::ActInput;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use proofs_host::{Vault, refused};
use std::collections::BTreeMap;

/// The frame of one of Memory's verbs on a row: the verb reads its place from the input.
fn about(key: &RowKey, place: Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(key).expect("plain data"), ..ActInput::default() }
}

/// The keys of the rows the Store holds with a body (`stored_rows` reads the closed store; the vault is opened again).
fn stored_keys(vault: &mut Vault) -> Vec<RowKey> {
    let keys = vault.stored_rows().into_iter().filter(|(_, row)| !row.body.is_empty()).map(|(key, _)| key).collect();
    vault.reopen();
    keys
}

/// The promise "a floor only grows", at the Gate's door: a member asks `memory.delete_own` with the key of the
/// lineage row of a topic they derived from their own page. It is refused as a row that is not there, and the
/// lineage row stands.
#[test]
fn a_members_delete_own_of_the_lineage_row_of_their_derived_row_is_refused_and_the_row_keeps_its_sources() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(home()));
    let own: Id = vault.done_by(Some(bob.key), verbs::ADD_PAGE, &PageArgs { text: "the member's own page".into() }, home());
    let derived: Id = vault.done_by(Some(bob.key), verbs::PUT_TOPIC, &TopicArgs { name: "own".into(), text: "from the member's page".into(), page: own, made_up_view: false }, home());
    let lineage = stored_keys(&mut vault).into_iter().find(|key| key.table == Name::new("memory.lineage") && key.key.ends_with(&derived.to_stored())).expect("the derived topic's lineage row");

    let refusal = refused(vault.call(Some(bob.key.clone()), DELETE_OWN, about(&lineage, home()), home()));
    assert_eq!(refusal.word.as_str(), "memory.no_such_row", "memory.delete_own asked with a lineage row's key");
    assert!(stored_keys(&mut vault).contains(&lineage), "the lineage row stands: the derived topic keeps its sources");
}

/// The promise "each notion takes its own rows out": the Owner asks Memory's delete, delete of one's own and erase
/// with the key of a row of every other notion's table the vault holds (a Grant, a Setting, a key of a person, a row
/// of the catalogue). Each is refused as a row that is not there (the erase after the Owner's confirm, which the
/// Gate asks for before any body runs), and every row stands. Before the mend Memory took a row of any table a kind
/// in force declares.
#[test]
fn a_delete_or_an_erase_asked_for_a_row_of_another_notion_is_refused_and_the_row_stands() {
    let mut vault = vault();
    // One row of each table that is neither Memory's nor the pack's.
    let of_other_notions: BTreeMap<Name, RowKey> = stored_keys(&mut vault).into_iter().filter(|key| !key.table.is_under(&MEMORY) && !key.table.is_under(&super::library::PACK)).map(|key| (key.table.clone(), key)).collect();
    assert!(of_other_notions.len() > 5, "a rooted vault holds rows of several notions: {:?}", of_other_notions.keys().collect::<Vec<_>>());
    let no_such_row = Name::new("memory.no_such_row");
    for key in of_other_notions.values() {
        for (verb, place) in [(DELETE, vault_place()), (DELETE, home()), (DELETE_OWN, vault_place()), (DELETE_OWN, home()), (ERASE, vault_place())] {
            match vault.owner_frame(verb.clone(), about(key, place), place) {
                CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, no_such_row, "{verb} asked with a key in {}: {}", key.table, refusal.why),
                // An Owner's erase is held for his own confirm before its body runs: the body refuses it when it is taken on.
                CallAnswer::Held { held, .. } if verb == ERASE => {
                    vault.answer_the_ask_of(held);
                    let refused: Vec<Name> = vault.ticks_and_refusals(8).1.into_iter().map(|refusal| refusal.word).collect();
                    assert_eq!(refused, [no_such_row.clone()], "the confirmed erase asked with a key in {} ends refused", key.table);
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

/// The fence of both tests above asks which tables are another notion's (`core_rows::store::core_only_table`), by
/// the notions' names. The list stands a second time in the Pack notion until that constant is a re-export of the
/// one below Memory: the two are the same names in the same order. When it is a re-export, this test goes.
#[test]
fn the_notions_names_are_one_list() {
    assert_eq!(core_pack_api::rows::store::CORE_PREFIXES, core_pack::CORE_PREFIXES);
}
