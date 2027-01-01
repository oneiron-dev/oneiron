use super::*;
use core_gate::core_body::part_a::setting::{self as setting_verbs, ValueInForce};
use core_pack_api::decls::setting::SlotStanding;
use core_pack_api::rows::store::View;
use core_secret::policy::KEY_CRYPTO_POLICY;
use core_secret::{Keystore, PolicyRead, PolicyStanding, Sealing, seal_row_for_machine};
use pack_code_mode::forms::RunState;

#[test]
fn owner_sovereign() {
    let (mut vault, script) = scripted();
    set_review(&mut vault, true);
    let row = vault.keep_record("# list\n", home());
    let ran: RunAnswer = vault.owner(verbs::EXECUTE, &from_record(&row), home());
    assert_eq!(ran.state, RunState::Finished, "the Owner's own program runs with no review");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 1, "its guest was started");
    let resumed = vault.owner_answer(verbs::RESUME, &run_named(ran.run), home());
    assert_ne!(proofs_host::refused(resumed).word, pack_code_mode::words::REVIEW_NEEDED, "a resume of it waits on no reviewer either");
}

#[test]
fn owner_sovereign_opens_a_sealed_row() {
    const WORDS: &str = "the quince by the shed was grafted in march by his own hand";
    let mut vault = Vault::open(Build::default());
    let key = vault.keep_record(WORDS, home());
    let in_force: ValueInForce = vault.owner(setting_verbs::READ, &KEY_CRYPTO_POLICY, core_vault::log::log_place());
    assert_eq!(in_force.standing, SlotStanding::Settled, "his vault's policy stands settled");
    let policy = PolicyRead { value: in_force.value, standing: PolicyStanding::Settled, restored_copy: false, heads: Vec::new() };

    vault.close();
    let row = vault.machine.closed_store().snapshot().get(&key).expect("his row is stored");
    assert!(proofs_host::holds(&row.body, WORDS.as_bytes()), "his row holds his words in the clear");
    let mut his = Keystore::open(&vault.machine.keys()).expect("his keystore opens");
    let to_him = his.receiving_key().expect("his machine's receiving key");
    let sealing = seal_row_for_machine(&policy, &to_him, &key, &row).expect("the seal of his row is not refused");
    assert!(matches!(sealing, Sealing::Sealed(_)), "the seal of his row waits on nothing");
    let (sealed, _) = sealing.sealed().expect("sealed").into_parts();
    assert!(!proofs_host::holds(sealed.as_bytes(), WORDS.as_bytes()), "the sealed bytes do not give his words");

    assert_eq!(his.open_sealed_row(&policy, &key, &sealed).map_err(|refusal| refusal.word), Ok(row), "the Owner opens the row sealed in his vault");
    drop(his);
    vault.reopen();
}
