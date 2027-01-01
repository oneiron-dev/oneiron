//! Signing policy, per-vault provider selection, and receipt verification through Gate.

use super::*;
use crate::commit::ReceiptJudged;
use crate::walk::bench::machine_setting;
use core_decls::setting::Value;
use core_machine::{KEY_MLDSA87_PROVIDER, MLDSA87_PROVIDER_FASTPQ, MLDSA87_PROVIDER_ML_DSA};
use core_secret::signing::{
    MlDsa87ProviderId as Provider, take_last_mldsa87_sign_provider,
    take_last_mldsa87_verify_provider,
};
use core_secret::{DualSuite, SignatureVerdict};

#[test]
fn a_key_with_no_pins_signs_format_1_and_the_roots_hand_over_is_the_roots_use() {
    use crate::call::sign::{signature_use_of, use_signed_here};
    use core_secret::SignatureUse;
    let gate = open(Start::OwnersKey);
    let root = gate.folded.vault.root().expect("rooted").key;
    let payload =
        postcard::to_allocvec(&core_vault::part::RootHandedOn { to: root }).expect("encodes");
    let hand_over = core_vault::part::KIND_ROOT_HANDED_ON;
    assert_eq!(signature_use_of(&hand_over, &payload), SignatureUse::Root);
    let pins = gate.folded.vault.pins_of(&root);
    assert!(pins.is_some(), "a vault rooted now pins its root");
    assert_eq!(
        use_signed_here(pins.as_ref(), &hand_over, &payload),
        SignatureUse::Root
    );
    assert_eq!(
        use_signed_here(None, &hand_over, &payload),
        SignatureUse::FrequentAct,
        "no pins: format 1"
    );
}

fn check(gate: &Gate, expected: Provider) {
    let status = gate.mldsa87_provider_status();
    assert_eq!(status.serving, expected);
    assert_eq!(gate.keystore.mldsa87_provider(), Some(expected));
    match expected {
        Provider::FastPq => assert!(["zen", "avx2", "apple", "portable"].contains(&status.target)),
        Provider::RustCrypto => assert_eq!(status.target, "ml-dsa-0.1.2"),
    }
}

fn select(gate: &mut Gate, setting: &str, ms: u64) {
    machine_setting(gate, KEY_MLDSA87_PROVIDER, Value::Text(setting.into()), ms);
}

fn signed(gate: &mut Gate, compression: bool, ms: u64, expected: Provider) -> Receipt {
    let _ = take_last_mldsa87_sign_provider();
    let receipt = machine_setting(
        gate,
        crate::tables::keys::COMPRESSION,
        Value::Bool(compression),
        ms,
    );
    assert_eq!(take_last_mldsa87_sign_provider(), Some(expected));
    receipt
}

fn verify(gate: &Gate, receipt: &Receipt, expected: Provider) {
    let _ = take_last_mldsa87_verify_provider();
    assert_eq!(
        gate.receipt_verdict(receipt),
        ReceiptJudged::By(SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87))
    );
    assert_eq!(take_last_mldsa87_verify_provider(), Some(expected));
}

#[test]
fn mldsa87_provider_setting_switches_live_and_at_startup() {
    use Provider::{FastPq, RustCrypto};
    let dir = tempfile::tempdir().unwrap();
    let args = || disk(dir.path(), Start::OwnersKey, 1000);
    let mut gate = args().open().unwrap();
    gate.state_this_machines_keys(at(1500)).unwrap();
    check(&gate, FastPq);
    select(&mut gate, MLDSA87_PROVIDER_ML_DSA, 2000);
    check(&gate, RustCrypto);
    let receipt = signed(&mut gate, false, 2100, RustCrypto);
    verify(&gate, &receipt, RustCrypto);
    drop(gate);
    let mut gate = Gate::open_existing(args().into()).unwrap();
    check(&gate, RustCrypto);
    verify(&gate, &receipt, RustCrypto);
    select(&mut gate, MLDSA87_PROVIDER_FASTPQ, 3000);
    check(&gate, FastPq);
    let receipt = signed(&mut gate, true, 3100, FastPq);
    verify(&gate, &receipt, FastPq);
}

#[test]
fn two_gates_keep_independent_mldsa87_providers_across_setting_commits() {
    use Provider::{FastPq, RustCrypto};
    let pinned = || {
        let mut gate = open(Start::OwnersKey);
        gate.state_this_machines_keys(at(1500)).unwrap();
        gate
    };
    let mut a = pinned();
    select(&mut a, MLDSA87_PROVIDER_ML_DSA, 2000);
    check(&a, RustCrypto);
    let mut b = pinned();
    check(&b, FastPq);
    let receipt_b = signed(&mut b, false, 2100, FastPq);
    check(&b, FastPq);
    check(&a, RustCrypto);
    let receipt_a = signed(&mut a, false, 2200, RustCrypto);
    verify(&a, &receipt_a, RustCrypto);
    verify(&b, &receipt_b, FastPq);
}
