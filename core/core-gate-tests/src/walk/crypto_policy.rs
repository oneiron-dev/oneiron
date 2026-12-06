//! The encryption policy registered in a vault (the encryption switch's join lines C1 and C10): the key
//! `vault.crypto_policy` with Secret's supplied order and check in the Gate's tables, and the rooting's fact in the
//! fold. The policy is not read at a seal or an open yet (join lines C2 to C7): these doors hold the key alone.

use super::bench::*;
use crate::Gate;
use crate::core_body::part_a::setting::{Slot, SlotValue, ValueInForce};
use crate::open::Start;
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

/// A new vault roots with the default list (revision 1: today's two parts in every class, as Secret declares it);
/// the Owner's change to a stricter rule counts (revision 2 withdraws an algorithm that no list names); and no act
/// brings revision 1 back: stated again, or by a clear, it is refused by Secret's supplied check. (A Grant
/// holder's loosening: `open::tests::a_grant_holders_loosening_of_the_encryption_policy_is_refused_in_the_policys_word`.)
#[test]
fn a_new_vault_roots_with_the_default_policy_and_the_owners_stricter_rule_counts_and_no_act_brings_revision_1_back() {
    let mut gate = start_a(&Folders::new());
    let default = Policy::default_of_the_build();
    assert_eq!(in_force(&mut gate, Caller::Owner, "the policy of a new vault", 7_000), default.to_value(), "a new vault roots with the declared default");

    let stricter = Policy { withdrawn: vec![core_secret::AlgorithmId::HQC_5], ..next_revision(&default) };
    done(state(&mut gate, Caller::Owner, "the Owner's stricter rule", &stricter, 7_010));
    assert_eq!(in_force(&mut gate, Caller::Owner, "the policy after the change", 7_020), stricter.to_value(), "the Owner's revision 2 counts");

    let (again, _) = refused(state(&mut gate, Caller::Owner, "revision 1 again", &default, 7_030));
    assert_eq!(again.word, core_secret::words::POLICY_NOT_NEXT, "{again}");
    let (cleared, _) = refused(call(&mut gate, Caller::Owner, "a clear", "setting.clear", &Slot { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault }, vault_place(), at(7_040)));
    assert_eq!(cleared.word, core_secret::words::POLICY_UNREADABLE, "{cleared}");
    assert_eq!(in_force(&mut gate, Caller::Owner, "the policy after the refusals", 7_050), stricter.to_value(), "the stricter rule stands");
}

/// The rooting's fact (join line C10): a vault that changed its policy before it had a root (revision 2, then 3,
/// each checked as its row was written) roots with the policy it had. The rooting's one batch act is the first act
/// on the policy's place and states revision 3; put to the supplied check as a first act it would be held to one
/// step from revision 1 and the rooting would not count. The fold proves it the rooting's batch, so it counts at
/// the value the vault held, and the policy reads revision 3 after the rooting and after a close and an open.
#[test]
fn a_vault_that_changed_its_policy_before_its_root_roots_with_the_policy_it_had() {
    let folders = Folders::new();
    let mut gate = opened(open_in(&folders, Start::NoRootYet, at(1_000)));
    let second = Policy { withdrawn: vec![core_secret::AlgorithmId::HQC_5], ..next_revision(&Policy::default_of_the_build()) };
    let third = next_revision(&second);
    done(state(&mut gate, Caller::OneMachine, "revision 2, no root yet", &second, 7_100));
    done(state(&mut gate, Caller::OneMachine, "revision 3, no root yet", &third, 7_110));

    gate.root(Start::OwnersKey, at(7_200)).unwrap_or_else(|refusal| panic!("the rooting counts whole: {refusal}"));
    assert_eq!(in_force(&mut gate, Caller::Owner, "the policy after the rooting", 7_210), third.to_value(), "the vault roots with the policy it had");
    drop(gate);
    let mut gate = opened(open_in(&folders, Start::OwnersKey, at(8_000)));
    assert_eq!(in_force(&mut gate, Caller::Owner, "the policy after a close and an open", 8_010), third.to_value(), "and opens with it");
}
