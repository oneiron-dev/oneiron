//! The line an act on the crypto policy meets is judged by its signer's pins AMONG ITS OWN ANCESTORS in the fold (the
//! second readings of the switch's join 4, LOW fold.rs:1217,1224): a dual act and its signer's pin act, folded in
//! every order of arrival, give the same verdicts.

use super::*;
use core_secret::SignatureUse;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_setting::{SettingActPayload, SettingPlace, SlotWrite};

/// The tables of a build that declares the policy's key, as `policy_line`'s.
fn policy_tables() -> Arc<Tables> {
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    core.keys = vec![core_secret::policy::key()];
    let mut tables = core_pack::put_together_with(
        &core,
        &[],
        &core_secret::policy::supplied_rules_by_verdict(),
    )
    .expect("the core with the policy's key");
    // The pin line's tests build what the default build keeps closed: the raise of the line is allowed here.
    tables.line_raise_allowed = true;
    Arc::new(tables)
}

/// The policy act's payload: `value` at the vault, replacing `seen`.
fn policy_payload(value: &Policy, seen: &[ActId]) -> Vec<u8> {
    SettingActPayload {
        writes: vec![SlotWrite::set(
            KEY_CRYPTO_POLICY,
            SettingPlace::Vault,
            &value.to_value(),
            seen.iter().map(|s| s.0).collect(),
        )],
    }
    .encode()
}

/// An act of the root signed in the policy act's format (2), after `parents`.
fn dual(a: &mut StartA, payload: Vec<u8>, mut parents: Vec<ActId>) -> SignedAct {
    let signer = a.owner_pub;
    let seq = a.s.seq.entry(signer).or_insert(0);
    *seq += 1;
    parents.sort();
    let body = ActBody {
        vault: Some(a.vault),
        kind: core_setting::ACT_SET,
        payload,
        signer,
        seq: *seq,
        parents,
        at: Moment(10 + *seq),
        actor: None,
    };
    SignedAct::sign_for_use(body, &a.s.ks, &a.owner, SignatureUse::PolicyAct)
        .expect("the keystore signs")
}
