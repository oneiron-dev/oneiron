//! The encryption policy registered in a vault (the encryption switch's join lines C1 and C10): the key
//! `vault.crypto_policy` with Secret's supplied order and check in the Gate's tables, and the rooting's fact in the
//! fold. The policy is not read at a seal or an open yet (join lines C2 to C7): these doors hold the key alone.

use super::bench::*;
use crate::Gate;
use crate::core_body::part_a::setting::{SlotValue, ValueInForce};
use core_decls::setting::Value;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy, Span};
use core_setting::SettingPlace;

/// The next revision after `before` that changes nothing: every class reads its written list at the new epoch too.
pub(crate) fn next_revision(before: &Policy) -> Policy {
    let mut after = Policy { revision: before.revision + 1, closes: None, ..before.clone() };
    for class in &mut after.classes {
        match class.read.iter_mut().find(|span| span.list == class.written && span.to == before.revision) {
            Some(span) => span.to = after.revision,
            None => class.read.push(Span { list: class.written.clone(), from: after.revision, to: after.revision }),
        }
    }
    after
}

pub(super) fn in_force(gate: &mut Gate, me: Caller, name: &str, t: u64) -> Value {
    let read: ValueInForce = done_as(call(gate, me, name, "setting.read", &KEY_CRYPTO_POLICY, vault_place(), at(t)));
    read.value
}

pub(super) fn state(gate: &mut Gate, me: Caller, name: &str, policy: &Policy, t: u64) -> crate::CallAnswer {
    let set = SlotValue { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault, value: policy.to_value() };
    call(gate, me, name, "setting.set", &set, vault_place(), at(t))
}
