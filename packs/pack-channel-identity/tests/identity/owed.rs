//! What every pack owes beside its gate: an erase reaches everything with the body switched off (sentence 8 of the
//! gate is proved here in that way). Installed and used with no step by hand, the close and reopen, and the second
//! reader are in `gate`.

use crate::harness::*;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_pack_api::decls::setting::Value;
use pack_channel_identity::forms::*;
use pack_channel_identity::{PACK, address_key, keys, kinds, verbs};
use proofs_host::done;

fn holding(vault: &mut proofs_host::Vault, words: &[u8]) -> Vec<String> {
    let mut tables = vault.tables_holding(words);
    vault.reopen();
    tables.sort();
    tables.dedup();
    tables
}

/// Sentence 8: an erase of a thread removes its passport; an erase of an address after its hold removes its
/// signals. Both with the pack's body switched off, and proved by a scan of every stored row.
#[test]
fn an_erase_of_a_thread_removes_its_passport_and_an_erase_of_an_address_after_its_hold_removes_its_signals_with_the_packs_body_switched_off() {
    let mut vault = open(Provides::AtOnce);
    let owner = id_of(&vault.let_in_agent("Scout", Some(home())));
    let account = bind(&mut vault, None, "heron@example.com");
    done(vault.set_signed(None, keys::RELEASE_HOLD, Value::Int(1)), &setting_verbs::SET);
    let own: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(owner, "kingfisher@example.net"));
    vault.ticks(3);
    let thread = thread(&mut vault, None, "the weir");
    let _: Pinned = call(&mut vault, None, verbs::PIN, &PinArgs { thread: thread.clone(), identity: account });
    provider_saw(&mut vault, own.identity, SignalSort::Delivery, 1);
    vault.tick_after(1_000);
    let _: Changed = call(&mut vault, None, verbs::RELEASE, &AddressRef { identity: own.identity });
    vault.tick_after(5_000);
    // Where the rows and the address's text sit before the erase: the checks below can see them.
    assert_eq!((stored::<PassportRow>(&mut vault, &kinds::PASSPORT).len(), stored::<SignalRow>(&mut vault, &kinds::SIGNAL).len()), (1, 1));
    let before = holding(&mut vault, b"kingfisher@example.net");
    assert!(before.iter().any(|table| table.starts_with("identity.address ")), "the address's text sits in its row: {before:?}");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase_confirmed(&thread, home());
    vault.ticks_and_refusals(4);
    assert!(stored::<PassportRow>(&mut vault, &kinds::PASSPORT).is_empty(), "the thread's erase took its passport");
    vault.erase_confirmed(&address_key(own.identity), home());
    vault.ticks_and_refusals(4);
    assert!(stored::<SignalRow>(&mut vault, &kinds::SIGNAL).is_empty(), "the address's erase took its signals");
    assert_eq!(stored::<TextRow>(&mut vault, &kinds::ADDRESS_TEXT).len(), 1, "the erased address's row by its text went with it; the bound account's stands");
    let raw = vault.stored_rows();
    vault.reopen();
    assert!(raw.iter().all(|(key, _)| key.table != kinds::PASSPORT && key.table != kinds::SIGNAL), "no key of a passport or of a signal is stored, readable or not");
    assert!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).iter().all(|row| row.address != "kingfisher@example.net"), "the erased address has no row");
    let after = holding(&mut vault, b"kingfisher@example.net");
    assert!(!after.iter().any(|table| table.starts_with("identity.")), "no row of the pack holds the address: {after:?}");
    assert_eq!(after, Vec::<String>::new(), "no stored row holds the erased address");
}
