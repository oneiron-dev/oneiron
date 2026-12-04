//! The switch review's second HIGH (the switch's design, part 15, R7), the Gate's share: on a copy that joined on the
//! Owner's word `replica.no_other_machine_left`, the policy its backup held is not sealed under until an act written
//! after the join states it again ([`crate::crypto_policy::stated_again_after_the_join`], which
//! `ReadState::crypto_policy` asks on such a copy, reading the policy Unreadable for sealing until then).

use super::*;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_decls::setting::Value;
use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotWrite};

fn policy_payload(value: &Policy, seen: &[ActId]) -> Vec<u8> {
    SettingActPayload { writes: vec![SlotWrite::set(KEY_CRYPTO_POLICY, SettingPlace::Vault, &value.to_value(), seen.iter().map(|s| s.0).collect())] }.encode()
}

fn policy_tables() -> Arc<Tables> {
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    core.keys = vec![core_secret::policy::key()];
    Arc::new(core_pack::put_together_with(&core, &[], &core_secret::policy::supplied_rules_by_verdict()).expect("the core with the policy's key"))
}

/// The review's sequence: the backup's log states revision 2 (in the review, the revision before the lost machines
/// counted ML-KEM-1024 as nothing); the copy is joined on the Owner's word that no other machine is left. Before the
/// mend the copy sealed under revision 2 at once. Now revision 2, in force, is not stated again after the join; the
/// Owner's revision 3, written after the join act, is.
#[test]
fn after_a_join_on_the_owners_word_the_backups_policy_counts_for_sealing_only_once_stated_again() {
    let tables = policy_tables();
    let mut m = TestMachine::new(&tables, false);
    let mut a = start_a(&m);
    m.take_all(&a.acts);
    let owner = a.owner;
    let revision_2 = Policy::default_of_the_build().next_revision();
    let backups = a.s.next(&m, &owner, a.vault, core_setting::ACT_SET, policy_payload(&revision_2, &[]));
    assert_eq!(m.take(&backups), FoldOutcome::Counted, "the backup's own policy");
    let word = core_replica::copies::NoOtherMachineLeft { storage: id("the landed copy"), vault: a.vault };
    let join = a.s.next(&m, &owner, a.vault, core_replica::copies::KIND_ACT_NO_OTHER_MACHINE_LEFT, bytes(&word));
    assert_eq!(m.take(&join), FoldOutcome::Counted, "the Owner's word that no other machine is left");
    let slot = SlotId { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault };
    let in_force = || m.read().crypto_policy().value;
    assert_eq!(in_force(), revision_2.to_value());
    let stated_again = |m: &TestMachine, value: &Value| crate::crypto_policy::stated_again_after_the_join(&m.folded.setting, &m.tables.keys, &m.folded.values.ancestry, &join.id(), value);
    assert!(!stated_again(&m, &revision_2.to_value()), "the backup's revision 2 is not sealed under after the join");

    let revision_3 = revision_2.next_revision();
    let again = a.s.next(&m, &owner, a.vault, core_setting::ACT_SET, policy_payload(&revision_3, &m.folded.setting.heads(&slot).into_iter().map(ActId).collect::<Vec<_>>()));
    assert_eq!(m.take(&again), FoldOutcome::Counted, "the Owner states the policy again after the join");
    assert_eq!(m.read().crypto_policy().value, revision_3.to_value());
    assert!(stated_again(&m, &revision_3.to_value()), "stated again, one revision up, after the join");
}
