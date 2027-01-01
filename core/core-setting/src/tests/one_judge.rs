//! An owner's concurrent act can override a grant at a read, but cannot change what a
//! successor of the grant alone replaced. The Gate judges that successor before folding.

use super::supplied_rule::{POLICY, level, policy_table};
use super::*;

#[test]
fn the_values_an_act_replaced_are_the_same_whatever_act_beside_its_ancestry_is_held() {
    let keys = policy_table();
    let proofs = owner_proofs();
    let owner = owner_hand(&keys, &proofs);
    let grant = [OwnerGrant { grant: id("grant"), keys: vec![POLICY] }];
    let next = SettingHanded { ancestors: &BTreeSet::from([id("k0")]), owner_grants: &grant, ..owner };
    let holder = SettingHanded { signer_is_owner: false, ..next };
    let mut part = SettingPart::new();
    SettingFold.fold_act(&mut part, &level("k0", 7, &[]), &owner).unwrap();
    SettingFold.fold_act(&mut part, &level("g1", 9, &["k0"]), &holder).unwrap();

    let ancestors = BTreeSet::from([id("k0"), id("g1")]);
    let replaced = |part: &SettingPart| part.values_replaced(&vault_slot(&POLICY), &keys, &[id("g1")], &ancestors);
    assert_eq!(replaced(&part), Some(vec![Value::Int(9)]));
    SettingFold.fold_act(&mut part, &level("o1", 8, &["k0"]), &next).unwrap();
    assert_eq!(replaced(&part), Some(vec![Value::Int(9)]));
}
