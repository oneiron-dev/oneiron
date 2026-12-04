//! The switch's piece 11 in the fold (the second readings of the switch's join 2, the HIGH): an act on
//! `vault.crypto_policy` meets the signature line of the heads it REPLACES, the latest acts on the policy among its own
//! ancestors, never the value in force when a machine happens to fold it. Each case runs in every order of arrival,
//! and until each act of the moment has come first in Vault's order once.

use super::*;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_setting::{SettingActPayload, SettingPlace, SlotWrite};

/// An Owner's act signed by `owner` (format 1) that states `value` at the vault, naming `seen` as the heads it
/// replaces, after `parents`.
fn policy_act(a: &mut StartA, owner: &KeyHandle, value: &Policy, seen: &[ActId], parents: Vec<ActId>) -> SignedAct {
    let write = SlotWrite::set(KEY_CRYPTO_POLICY, SettingPlace::Vault, &value.to_value(), seen.iter().map(|s| s.0).collect());
    a.s.sign(owner, a.vault, core_setting::ACT_SET, SettingActPayload { writes: vec![write] }.encode(), parents)
}

/// The tables of a build that declares the policy's key with Secret's order and check, as the Gate's tables do
/// (`vault.crypto_policy`, the encryption switch's join line C1).
fn policy_tables() -> Arc<Tables> {
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    core.keys = vec![core_secret::policy::key()];
    Arc::new(core_pack::put_together_with(&core, &[], &core_secret::policy::supplied_rules_by_verdict()).expect("the core with the policy's key"))
}

/// After start A on [`policy_tables`]: a second person made an Owner with a key of owner grade, so two keys of Owners
/// may sign acts of one moment (one key signs a chain). Gives the machine, the signers, that key and every act in order.
fn two_owners() -> (TestMachine, StartA, KeyHandle, Vec<SignedAct>) {
    let mut m = TestMachine::new(&policy_tables(), false);
    let mut a = start_a(&m);
    m.take_all(&a.acts);
    let mut acts = a.acts.clone();
    let owner = PersonId::of(&[b"the second owner"]);
    let admitted = Admitted { person: owner, kind: PersonKind::Human, invitation: None, rooting: false, first: false };
    let admit = a.s.next(&m, &a.owner, a.vault, KIND_PERSON_ADMITTED, bytes(&admitted));
    assert_eq!(m.take(&admit), FoldOutcome::Counted);
    acts.push(admit);
    let (key, _, made) = made_an_owner_with_an_owner_key(&mut a, &mut m, owner);
    acts.extend(made);
    (m, a, key, acts)
}

/// Vault's order breaks a tie of one moment by act id, and the ids are new with each run: a case runs until each of
/// the two acts it names has come first in that order once (the rule of `owner_reach::in_both_orders_of`).
fn in_both_orders_of(case: impl Fn() -> (ActId, ActId)) {
    let (mut first, mut second) = (false, false);
    for _ in 0..64 {
        let (a, b) = case();
        (first, second) = (first || a < b, second || b < a);
        if first && second {
            return;
        }
    }
    panic!("64 runs with new keys met only one order of the two acts");
}

/// The promise: another Owner's act of the same moment as the Owner's act that raises the line to format 2, which
/// did not see the raise, replaced revision 1 alone and is judged by its line (format 1): it counts on every machine,
/// in every arrival order, whichever of the two Vault's order puts first. Before this change a machine that folded
/// the raise first read its line and refused the other act.
#[test]
fn an_act_of_the_same_moment_as_a_raise_of_the_line_is_judged_by_the_line_it_replaced_in_every_order() {
    in_both_orders_of(|| {
        let (m, mut a, second, acts) = two_owners();
        let (first, heads) = (a.owner, log::heads(&m.view()));
        let revision_1 = Policy::default_of_the_build();
        let raised = policy_act(&mut a, &first, &Policy { signed_as: 2, ..revision_1.next_revision() }, &[], heads.clone());
        let beside = policy_act(&mut a, &second, &revision_1.next_revision(), &[], heads);
        let m = every_arrival_order_on(&policy_tables(), &acts, &[raised.clone(), beside.clone()]);
        assert_eq!(log::verdict(&m.view(), &raised.id()), Some(Verdict::Counted), "the raise");
        assert_eq!(log::verdict(&m.view(), &beside.id()), Some(Verdict::Counted), "the act beside it");
        (raised.id(), beside.id())
    });
}

/// The door: an act signed format 1 that saw the raise to format 2 is refused on every machine, in every arrival
/// order, also where another Owner's act of the same moment as the raise left the slot in a fork that states line 1.
#[test]
fn an_act_below_the_line_of_the_head_it_replaced_counts_for_nothing_beside_a_fork_in_every_order() {
    in_both_orders_of(|| {
        let (m, mut a, second, mut base) = two_owners();
        let (first, heads) = (a.owner, log::heads(&m.view()));
        let revision_1 = Policy::default_of_the_build();
        let raise = Policy { signed_as: 2, ..revision_1.next_revision() };
        let raised = policy_act(&mut a, &first, &raise, &[], heads.clone());
        let below = policy_act(&mut a, &first, &raise.next_revision(), &[raised.id()], vec![raised.id()]);
        let fork = policy_act(&mut a, &second, &revision_1.next_revision(), &[], heads);
        base.push(raised);
        let m = every_arrival_order_on(&policy_tables(), &base, &[below.clone(), fork.clone()]);
        let signed_below = Some(Verdict::CountsForNothing(core_secret::words::POLICY_SIGNED_BELOW));
        assert_eq!(log::verdict(&m.view(), &below.id()), signed_below);
        assert_eq!(log::verdict(&m.view(), &fork.id()), Some(Verdict::Counted));
        (below.id(), fork.id())
    });
}
