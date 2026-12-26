//! The Owner is sovereign in his own vault (the lane's page, point 7): as the Owner, with his own key, he runs a
//! program of his own and opens a row sealed in his vault with no confirm, no wait and no guard's refusal.

use super::*;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_a::setting::{self as setting_verbs, ValueInForce};
use core_pack_api::decls::setting::SlotStanding;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::{RowKey, View};
use core_secret::policy::KEY_CRYPTO_POLICY;
use core_secret::{Keystore, PolicyRead, PolicyStanding, Sealing, seal_row_for_machine};
use pack_code_mode::forms::RunState;
use pack_code_mode::typed_prepare::ProgramLanguage;

/// A record of `text` the Owner puts at `home()` with his own key, stated by him and written from no row.
fn owners_record(vault: &mut Vault, text: &str) -> Id {
    Id::from_stored(&owners_row(vault, text).key).expect("a record's key is its id")
}

/// [`owners_record`], its row's key.
fn owners_row(vault: &mut Vault, text: &str) -> RowKey {
    let put = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: core_pack_api::rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: b"owner-sovereign-program".to_vec(),
        occurred: None,
    };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&put).expect("plain data"), ..Default::default() };
    let (bytes, _) = proofs_host::done(vault.call(None, PUT_RECORD, frame, home()), &PUT_RECORD);
    proofs_host::decode(&bytes)
}

#[test]
fn owner_sovereign() {
    // A program of his own: with the review key turned on, the Owner's own record runs to its end at
    // once. No run is parked, no guest waits on a reviewer.
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    review_on(&mut vault);
    let record = owners_record(&mut vault, "# list\n");
    let named = Execute {
        code: String::new(),
        input: b"marker-input-kestrel".to_vec(),
        imports: vec![notes::LIST],
        source: CodeSource::Record { record },
        framed: Vec::new(),
        language: ProgramLanguage::Python,
    };
    let answer = vault.owner_answer(verbs::EXECUTE, &named, home());
    assert!(!matches!(answer, CallAnswer::Held { .. }), "the Owner's own program is not held for a confirm: {answer:?}");
    let ran = answer_of(answer);
    assert_eq!(ran.state, RunState::Finished, "the Owner's own program runs with no review");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 1, "its guest was started");
    let resumed = vault.owner_answer(verbs::RESUME, &run_named(ran.run), home());
    assert_ne!(proofs_host::refused(resumed).word, pack_code_mode::words::REVIEW_NEEDED, "a resume of it waits on no reviewer either");
}

/// The core's seal (row seal-core): a row the Owner wrote in his vault, sealed to his own machine's
/// receiving key under the policy his vault reads, is opened with his own keystore at once: the row as he wrote it.
/// The seal waits on nothing and the open asks no confirm and refuses nothing. (No verb opens a sealed row at the Gate
/// yet: the door's seal is the row policy-seal's; here the keystore that keeps his key opens it.)
#[test]
fn owner_sovereign_opens_a_sealed_row() {
    const WORDS: &str = "the quince by the shed was grafted in march by his own hand";
    let mut vault = Vault::open(Build::default());
    let key = owners_row(&mut vault, WORDS);
    // The policy his vault reads, settled at its rooting: the read a seal and an open are handed.
    let in_force: ValueInForce = vault.owner(setting_verbs::READ, &KEY_CRYPTO_POLICY, core_vault::log::log_place());
    assert_eq!(in_force.standing, SlotStanding::Settled, "his vault's policy stands settled");
    let policy = PolicyRead { value: in_force.value, standing: PolicyStanding::Settled, restored_copy: false, heads: Vec::new() };

    // His row as it is stored, and his machine's receiving key from the keystore that keeps his own key (the vault
    // closed: its folders have one opener at a time).
    vault.close();
    let row = vault.machine.closed_store().snapshot().get(&key).expect("his row is stored");
    assert!(proofs_host::holds(&row.body, WORDS.as_bytes()), "his row holds his words in the clear");
    let mut his = Keystore::open(&vault.machine.keys()).expect("his keystore opens");
    let to_him = his.receiving_key().expect("his machine's receiving key");
    let sealing = seal_row_for_machine(&policy, &to_him, &key, &row).expect("the seal of his row is not refused");
    assert!(matches!(sealing, Sealing::Sealed(_)), "the seal of his row waits on nothing");
    let (sealed, _) = sealing.sealed().expect("sealed").into_parts();
    assert!(!proofs_host::holds(sealed.as_bytes(), WORDS.as_bytes()), "the sealed bytes do not give his words");

    // With his own keys: the row, whole, with no confirm, wait or refusal.
    assert_eq!(his.open_sealed_row(&policy, &key, &sealed).map_err(|refusal| refusal.word), Ok(row), "the Owner opens the row sealed in his vault");
    drop(his);
    vault.reopen();
}
