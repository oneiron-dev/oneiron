//! The door of a person's own signed set at their own place (need PROOFS-SIGNED-SET, training-share's sentence 5):
//! the member's unsigned set is asked to be signed first, and the set their own device signs lands.

use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
use core_gate::types::CallAnswer;
use core_gate::words::SIGN_THIS_FIRST;
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use proofs_host::{Build, SettingPlace, Vault, refused, setting_key_power};

#[test]
fn a_members_own_set_at_her_own_place_is_signed_first_and_then_lands() {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    let mia = vault.let_in("Mia", None);
    let key = proofs_test_client::keys::DEFAULT_COUNT;
    vault.give(Holder::person(mia.person), None, &[setting_verbs::SET, setting_key_power(&key).expect("a key's power")], Reach::Vault);
    vault.never_ask_for_reversible_work();
    let hers = SettingPlace::Person(mia.person.0);
    let unsigned = vault.call_as(&mia.key, setting_verbs::SET, &SlotValue { key: key.clone(), place: hers.clone(), value: Value::Int(5) }, core_vault::log::log_place());
    assert_eq!(refused(unsigned).word, SIGN_THIS_FIRST, "her unsigned set of her own value");
    let signed = vault.set_signed_at(Some(mia.key), key, hers, Value::Int(5));
    assert!(matches!(signed, CallAnswer::Done { .. }), "the set her own device signed: {signed:?}");
}
