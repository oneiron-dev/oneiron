//! A restored copy stays closed for sealing until an owner restates policy after the join.
use super::policy_line::{pinned_root_and_a_grant_holder, policy_act, policy_tables};
use super::*;
use core_secret::{
    PolicyStanding,
    policy::{KEY_CRYPTO_POLICY, Policy},
};
use core_setting::{SettingPlace, SlotId};

fn after_join(mut m: TestMachine, mut a: StartA, updates: &[(KeyHandle, PolicyStanding)]) {
    let slot = SlotId {
        key: KEY_CRYPTO_POLICY,
        place: SettingPlace::Vault,
    };
    let mut policy = Policy::default_of_the_build().next_revision();
    let owner = a.owner;
    let backup = policy_act(&mut a, &owner, &policy, &[], log::heads(&m.view()));
    assert_eq!(m.take(&backup), FoldOutcome::Counted);
    let word = core_replica::copies::NoOtherMachineLeft {
        storage: id("the landed copy"),
        vault: a.vault,
    };
    let join = a
        .submit(
            &mut m,
            core_replica::copies::KIND_ACT_NO_OTHER_MACHINE_LEFT,
            bytes(&word),
        )
        .id();
    let check = |m: &TestMachine, expected: &Policy, standing: &PolicyStanding| {
        let read = m.read().crypto_policy();
        assert_eq!(read.value, expected.to_value());
        assert_eq!(&read.standing, standing);
        let restated = crate::crypto_policy::stated_again_after_the_join(
            &m.folded.setting,
            &m.tables.keys,
            &m.folded.values.ancestry,
            &join,
            &read.value,
        );
        let lifted =
            restated && crate::fold::policy_restated_by_an_owner(&m.folded, &m.view(), &join);
        assert_eq!(lifted, *standing == PolicyStanding::Settled);
        restated
    };
    assert!(!check(&m, &policy, &PolicyStanding::Unreadable));
    for (key, standing) in updates {
        policy = policy.next_revision();
        let seen = m
            .folded
            .setting
            .heads(&slot)
            .into_iter()
            .map(ActId)
            .collect::<Vec<_>>();
        let act = policy_act(&mut a, key, &policy, &seen, log::heads(&m.view()));
        assert_eq!(m.take(&act), FoldOutcome::Counted);
        check(&m, &policy, standing);
    }
}

#[test]
fn after_a_join_on_the_owners_word_the_backups_policy_counts_for_sealing_only_once_stated_again() {
    let (m, a) = rooted(&policy_tables());
    let owner = a.owner;
    after_join(m, a, &[(owner, PolicyStanding::Settled)]);
}

#[test]
fn after_a_join_on_the_owners_word_only_an_owners_act_lifts_the_hold_on_the_backups_policy() {
    let (m, a, holder, _) = pinned_root_and_a_grant_holder();
    let owner = a.owner;
    after_join(
        m,
        a,
        &[
            (holder, PolicyStanding::Unreadable),
            (owner, PolicyStanding::Settled),
            (holder, PolicyStanding::Settled),
        ],
    );
}
