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

/// Switching `machine.crypto.mldsa87_provider` updates the serving ML-DSA-87 provider live
/// (from default `fastpq` to `ml-dsa` and back) and takes effect at startup across a reopen.
#[test]
fn mldsa87_provider_setting_switches_live_and_at_startup() {
    use crate::core_body::part_a::setting::{SET, SlotValue};
    use crate::types::{CallAnswer, CallId, CallReq};
    use core_decls::setting::Value;
    use core_machine::{KEY_MLDSA87_PROVIDER, MLDSA87_PROVIDER_FASTPQ, MLDSA87_PROVIDER_ML_DSA};
    use core_secret::signing::{
        MlDsa87ProviderId, activate_mldsa87_provider, active_mldsa87_provider,
    };
    use core_setting::SettingPlace;

    struct RestoreDefault;
    impl Drop for RestoreDefault {
        fn drop(&mut self) {
            let _ = activate_mldsa87_provider(MlDsa87ProviderId::DEFAULT);
        }
    }
    let _restore = RestoreDefault;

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

    let set_provider = |gate: &mut Gate, call_tag: &[u8], value: &str, t: Times| {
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
            key: KEY_MLDSA87_PROVIDER,
            place: SettingPlace::Machine(gate.machine),
            value: Value::Text(value.into()),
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
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
    };

    let mut gate = open_gate(false);
    assert_eq!(
        gate.mldsa87_provider_status().serving,
        MlDsa87ProviderId::FastPq
    );
    assert!(["zen", "avx2", "apple", "portable"].contains(&gate.mldsa87_provider_status().target));
    assert_eq!(active_mldsa87_provider(), MlDsa87ProviderId::FastPq);

    // Live switch to the first provider (`ml-dsa` 0.1.2).
    set_provider(
        &mut gate,
        b"switch to ml-dsa",
        MLDSA87_PROVIDER_ML_DSA,
        at(2_000),
    );
    assert_eq!(
        gate.mldsa87_provider_status().serving,
        MlDsa87ProviderId::RustCrypto
    );
    assert_eq!(gate.mldsa87_provider_status().target, "ml-dsa-0.1.2");
    assert_eq!(active_mldsa87_provider(), MlDsa87ProviderId::RustCrypto);

    // Reopen: startup picks up the persisted `ml-dsa` setting even if active provider was reset.
    drop(gate);
    activate_mldsa87_provider(MlDsa87ProviderId::FastPq);
    let mut gate = open_gate(true);
    assert_eq!(
        gate.mldsa87_provider_status().serving,
        MlDsa87ProviderId::RustCrypto
    );
    assert_eq!(gate.mldsa87_provider_status().target, "ml-dsa-0.1.2");
    assert_eq!(active_mldsa87_provider(), MlDsa87ProviderId::RustCrypto);

    // Live switch back to the second provider (`fastpq`).
    set_provider(
        &mut gate,
        b"switch back to fastpq",
        MLDSA87_PROVIDER_FASTPQ,
        at(3_000),
    );
    assert_eq!(
        gate.mldsa87_provider_status().serving,
        MlDsa87ProviderId::FastPq
    );
    assert!(["zen", "avx2", "apple", "portable"].contains(&gate.mldsa87_provider_status().target));
    assert_eq!(active_mldsa87_provider(), MlDsa87ProviderId::FastPq);
}
