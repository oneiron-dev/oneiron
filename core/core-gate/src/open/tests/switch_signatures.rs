//! The switch's piece 11 through the Gate: an act on `vault.crypto_policy` is signed in format 2 under the policy's
//! rule and judged in the fold by the root's pins of the first act, at the line the policy in force asks; every
//! receipt that travels is signed by the machine's key, Ed25519 + ML-DSA-87, in a row of its own kind.

use super::*;

/// The door beside `walk::the_roots_hand_over_is_signed_under_the_roots_rule` (the Gate's tests through its
/// entries): the use an act is signed for with a key kept here. The root's hand-over is the root's use; a key with
/// no pins in Vault's fold signs no dual record, which no machine could judge: it signs format 1.
#[test]
fn a_key_with_no_pins_signs_format_1_and_the_roots_hand_over_is_the_roots_use() {
    use crate::call::sign::{signature_use_of, use_signed_here};
    use core_secret::SignatureUse;
    let gate = open(Start::OwnersKey);
    let root = gate.folded.vault.root().expect("rooted").key;
    let payload = postcard::to_allocvec(&core_vault::part::RootHandedOn { to: root }).expect("encodes");
    let hand_over = core_vault::part::KIND_ROOT_HANDED_ON;
    assert_eq!(signature_use_of(&hand_over, &payload), SignatureUse::Root);
    let pins = gate.folded.vault.pins_of(&root);
    assert!(pins.is_some(), "a vault rooted now pins its root");
    assert_eq!(use_signed_here(pins.as_ref(), &hand_over, &payload), SignatureUse::Root);
    assert_eq!(use_signed_here(None, &hand_over, &payload), SignatureUse::FrequentAct, "no pins: format 1");
}

fn set_machine_setting(
    gate: &mut Gate,
    call_tag: &[u8],
    key: core_base::register::Name,
    value: core_decls::setting::Value,
    t: Times,
) -> crate::types::Receipt {
    use crate::core_body::part_a::setting::{SET, SlotValue};
    use crate::types::{CallAnswer, CallId, CallReq};
    use core_setting::SettingPlace;

    let call = CallId::of(&[call_tag]);
    let signer = gate.signing_key.expect("owner key");
    let public = gate.keystore.public(&signer).expect("public");
    let msg = gate.challenge_for(call, t).message();
    let sig = gate
        .keystore
        .sign(&signer, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
        .expect("sign");
    let presented = core_people::Presented::Key {
        key: public,
        signature: sig,
    };
    let slot = SlotValue {
        key,
        place: SettingPlace::Machine(gate.machine),
        value,
    };
    let input = core_pack_api::ActInput {
        args: postcard::to_allocvec(&slot).expect("encode"),
        ..Default::default()
    }
    .encode();
    let ans = gate.call(
        CallReq {
            call,
            verb: SET,
            input,
            presented,
            for_whom: None,
            place: core_vault::log::log_place(),
        },
        t,
    );
    match ans {
        CallAnswer::Done { receipt, .. } => receipt,
        other => panic!("setting.set failed: {other:?}"),
    }
}

/// Switching `machine.crypto.mldsa87_provider` updates ONLY that Gate's serving ML-DSA-87
/// provider and keystore live (from default `fastpq` to `ml-dsa` and back), drives that Gate's
/// receipt signing and verification, and takes effect at startup across a reopen without mutating
/// process-global provider state.
#[test]
fn mldsa87_provider_setting_switches_live_and_at_startup() {
    use crate::commit::ReceiptJudged;
    use core_decls::setting::Value;
    use core_machine::{KEY_MLDSA87_PROVIDER, MLDSA87_PROVIDER_FASTPQ, MLDSA87_PROVIDER_ML_DSA};
    use core_secret::signing::{
        MlDsa87ProviderId, take_last_mldsa87_sign_provider, take_last_mldsa87_verify_provider,
    };
    use core_secret::{DualSuite, SignatureVerdict};

    let dir = tempfile::tempdir().expect("tempdir");
    let data = dir.path().join("data");
    let keys = dir.path().join("keys");
    let open_gate = |existing: bool| {
        let ks = Keystore::open(&keys).expect("keystore");
        let a = args(StoreAt::Folder(data.clone()), ks, Start::OwnersKey);
        if existing {
            opened(Gate::open_existing(OpenRequest::from(a)))
        } else {
            opened(Gate::open(a))
        }
    };

    let mut gate = open_gate(false);
    gate.state_this_machines_keys(at(1_500))
        .expect("pin machine signing key");
    assert_eq!(
        gate.mldsa87_provider_status().serving,
        MlDsa87ProviderId::FastPq
    );
    assert!(["zen", "avx2", "apple", "portable"].contains(&gate.mldsa87_provider_status().target));
    assert_eq!(
        gate.keystore.mldsa87_provider(),
        Some(MlDsa87ProviderId::FastPq)
    );

    // Live switch to the first provider (`ml-dsa` 0.1.2).
    let _ = set_machine_setting(
        &mut gate,
        b"switch to ml-dsa",
        KEY_MLDSA87_PROVIDER,
        Value::Text(MLDSA87_PROVIDER_ML_DSA.into()),
        at(2_000),
    );
    assert_eq!(
        gate.mldsa87_provider_status().serving,
        MlDsa87ProviderId::RustCrypto
    );
    assert_eq!(gate.mldsa87_provider_status().target, "ml-dsa-0.1.2");
    assert_eq!(
        gate.keystore.mldsa87_provider(),
        Some(MlDsa87ProviderId::RustCrypto)
    );

    // Signing and verifying a receipt now run under `RustCrypto`.
    let _ = take_last_mldsa87_sign_provider();
    let receipt_rc = set_machine_setting(
        &mut gate,
        b"compression off under ml-dsa",
        crate::tables::keys::COMPRESSION,
        Value::Bool(false),
        at(2_100),
    );
    assert_eq!(
        take_last_mldsa87_sign_provider(),
        Some(MlDsa87ProviderId::RustCrypto)
    );
    let _ = take_last_mldsa87_verify_provider();
    assert_eq!(
        gate.receipt_verdict(&receipt_rc),
        ReceiptJudged::By(SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87))
    );
    assert_eq!(
        take_last_mldsa87_verify_provider(),
        Some(MlDsa87ProviderId::RustCrypto)
    );

    // Reopen: startup picks up the persisted `ml-dsa` setting directly into Gate and Keystore.
    drop(gate);
    let mut gate = open_gate(true);
    assert_eq!(
        gate.mldsa87_provider_status().serving,
        MlDsa87ProviderId::RustCrypto
    );
    assert_eq!(gate.mldsa87_provider_status().target, "ml-dsa-0.1.2");
    assert_eq!(
        gate.keystore.mldsa87_provider(),
        Some(MlDsa87ProviderId::RustCrypto)
    );
    let _ = take_last_mldsa87_verify_provider();
    assert_eq!(
        gate.receipt_verdict(&receipt_rc),
        ReceiptJudged::By(SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87))
    );
    assert_eq!(
        take_last_mldsa87_verify_provider(),
        Some(MlDsa87ProviderId::RustCrypto)
    );

    // Live switch back to the second provider (`fastpq`).
    let _ = set_machine_setting(
        &mut gate,
        b"switch back to fastpq",
        KEY_MLDSA87_PROVIDER,
        Value::Text(MLDSA87_PROVIDER_FASTPQ.into()),
        at(3_000),
    );
    assert_eq!(
        gate.mldsa87_provider_status().serving,
        MlDsa87ProviderId::FastPq
    );
    assert!(["zen", "avx2", "apple", "portable"].contains(&gate.mldsa87_provider_status().target));
    assert_eq!(
        gate.keystore.mldsa87_provider(),
        Some(MlDsa87ProviderId::FastPq)
    );

    let _ = take_last_mldsa87_sign_provider();
    let receipt_fp = set_machine_setting(
        &mut gate,
        b"compression on under fastpq",
        crate::tables::keys::COMPRESSION,
        Value::Bool(true),
        at(3_100),
    );
    assert_eq!(
        take_last_mldsa87_sign_provider(),
        Some(MlDsa87ProviderId::FastPq)
    );
    let _ = take_last_mldsa87_verify_provider();
    assert_eq!(
        gate.receipt_verdict(&receipt_fp),
        ReceiptJudged::By(SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87))
    );
    assert_eq!(
        take_last_mldsa87_verify_provider(),
        Some(MlDsa87ProviderId::FastPq)
    );
}

/// Multi-Gate isolation: opening Gate A (`ml-dsa`) and Gate B (`fastpq`) simultaneously in the
/// same process and committing a Setting on Gate B leaves Gate A's status, keystore, signing, and
/// verification on `RustCrypto` while Gate B stays on `FastPq`.
#[test]
fn two_gates_keep_independent_mldsa87_providers_across_setting_commits() {
    use crate::commit::ReceiptJudged;
    use core_decls::setting::Value;
    use core_machine::{KEY_MLDSA87_PROVIDER, MLDSA87_PROVIDER_ML_DSA};
    use core_secret::signing::{
        MlDsa87ProviderId, take_last_mldsa87_sign_provider, take_last_mldsa87_verify_provider,
    };
    use core_secret::{DualSuite, SignatureVerdict};

    // Gate A configured for `"ml-dsa"`.
    let mut gate_a = open(Start::OwnersKey);
    gate_a
        .state_this_machines_keys(at(1_500))
        .expect("pin gate A signing key");
    let _ = set_machine_setting(
        &mut gate_a,
        b"gate-a switch to ml-dsa",
        KEY_MLDSA87_PROVIDER,
        Value::Text(MLDSA87_PROVIDER_ML_DSA.into()),
        at(2_000),
    );
    assert_eq!(
        gate_a.mldsa87_provider_status().serving,
        MlDsa87ProviderId::RustCrypto
    );
    assert_eq!(
        gate_a.keystore.mldsa87_provider(),
        Some(MlDsa87ProviderId::RustCrypto)
    );

    // Open Gate B (default `"fastpq"`) in the same process and commit a Setting on Gate B
    // (which triggers `sync_mldsa87_provider` on Gate B).
    let mut gate_b = open(Start::OwnersKey);
    gate_b
        .state_this_machines_keys(at(1_500))
        .expect("pin gate B signing key");
    assert_eq!(
        gate_b.mldsa87_provider_status().serving,
        MlDsa87ProviderId::FastPq
    );
    assert_eq!(
        gate_b.keystore.mldsa87_provider(),
        Some(MlDsa87ProviderId::FastPq)
    );
    let _ = take_last_mldsa87_sign_provider();
    let receipt_b = set_machine_setting(
        &mut gate_b,
        b"gate-b setting commit",
        crate::tables::keys::COMPRESSION,
        Value::Bool(false),
        at(2_100),
    );
    assert_eq!(
        take_last_mldsa87_sign_provider(),
        Some(MlDsa87ProviderId::FastPq)
    );
    assert_eq!(
        gate_b.mldsa87_provider_status().serving,
        MlDsa87ProviderId::FastPq
    );
    assert_eq!(
        gate_b.keystore.mldsa87_provider(),
        Some(MlDsa87ProviderId::FastPq)
    );

    // Gate A must be completely unaffected: status, keystore, signing, and verification remain
    // on `RustCrypto` (`ml-dsa`).
    assert_eq!(
        gate_a.mldsa87_provider_status().serving,
        MlDsa87ProviderId::RustCrypto
    );
    assert_eq!(gate_a.mldsa87_provider_status().target, "ml-dsa-0.1.2");
    assert_eq!(
        gate_a.keystore.mldsa87_provider(),
        Some(MlDsa87ProviderId::RustCrypto)
    );
    let _ = take_last_mldsa87_sign_provider();
    let receipt_a = set_machine_setting(
        &mut gate_a,
        b"gate-a setting commit after gate-b",
        crate::tables::keys::COMPRESSION,
        Value::Bool(false),
        at(2_200),
    );
    assert_eq!(
        take_last_mldsa87_sign_provider(),
        Some(MlDsa87ProviderId::RustCrypto),
        "Gate A must still sign with RustCrypto after Gate B committed a Setting"
    );
    let _ = take_last_mldsa87_verify_provider();
    assert_eq!(
        gate_a.receipt_verdict(&receipt_a),
        ReceiptJudged::By(SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87))
    );
    assert_eq!(
        take_last_mldsa87_verify_provider(),
        Some(MlDsa87ProviderId::RustCrypto),
        "Gate A must verify under RustCrypto"
    );

    let _ = take_last_mldsa87_verify_provider();
    assert_eq!(
        gate_b.receipt_verdict(&receipt_b),
        ReceiptJudged::By(SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87))
    );
    assert_eq!(
        take_last_mldsa87_verify_provider(),
        Some(MlDsa87ProviderId::FastPq),
        "Gate B must verify under FastPq"
    );
}
