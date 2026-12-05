//! THE GATE ON THE RAISE under the DEFAULT build (the switch's join, run 10): a build that does not allow the raise
//! (`Tables::line_raise_allowed` false, as the Gate's open builds its tables unless its host allows it) counts every
//! act on `vault.crypto_policy` that asks a signature line above format 1 for nothing, in the word
//! `secret.policy_line_raise_not_built`, whoever signed it and however it came. Each way to line 2 is walked here on
//! the real fold: after each the line in force is 1 and no key but the root holds pins.

use super::policy_line::{dual_act, in_both_orders_of, pinned_root_and_a_grant_holder, policy_act, policy_tables};
use super::*;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_decls::setting::Value;
use core_setting::SettingPlace;

/// The tables of the default build: the policy's key with Secret's order and check, the raise NOT allowed.
pub(super) fn default_tables() -> Arc<Tables> {
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    core.keys = vec![core_secret::policy::key()];
    let tables = core_pack::put_together_with(&core, &[], &core_secret::policy::supplied_rules_by_verdict()).expect("the core with the policy's key");
    assert!(!tables.line_raise_allowed, "the tables of a build allow no raise unless its host says so");
    Arc::new(tables)
}

fn not_built() -> Option<Verdict> {
    Some(Verdict::CountsForNothing(core_secret::words::POLICY_LINE_RAISE_NOT_BUILT))
}

/// The value in force of the policy as the fold holds it, with its standing.
fn in_force(m: &TestMachine) -> (core_setting::SlotRead, core_decls::setting::SlotStanding) {
    let slot = core_setting::SlotId { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault };
    m.folded.setting.read(&slot, &m.tables.keys, &core_setting::SlotRead::NoRow).expect("a key of the table")
}

/// THE WHOLE SENTENCE after every way to line 2: the line the value in force asks is 1 (the folded value and the one
/// read a seal is handed), and no key but the root holds pins, so no seal or signature waits for line 2.
pub(super) fn line_1_stands(m: &TestMachine, keys: &[PublicKey]) {
    let line_of = |value: &Value| core_secret::policy::line_asked(value).unwrap_or(core_secret::SIGNATURE_FORMAT);
    if let (core_setting::SlotRead::Value(value), _) = in_force(m) {
        assert_eq!(line_of(&value), core_secret::SIGNATURE_FORMAT, "the line in force as folded");
    }
    assert_eq!(line_of(&m.read().crypto_policy().value), core_secret::SIGNATURE_FORMAT, "the line a seal is handed");
    let root = m.folded.vault.root().map(|r| r.key);
    for key in keys.iter().filter(|key| Some(**key) != root) {
        assert!(m.folded.vault.pins_of(key).is_none(), "a key other than the root holds pins under the default build");
    }
}

fn line_2() -> Policy {
    Policy { signed_as: 2, ..Policy::default_of_the_build().next_revision() }
}

/// The acts `m` holds, in Vault's order.
fn held_in_order(m: &TestMachine) -> Vec<SignedAct> {
    let held = log::acts(&m.view());
    core_vault::fold_order(held.iter(), &BTreeSet::new()).acts.iter().filter_map(|id| held.iter().find(|a| a.id() == *id).cloned()).collect()
}

/// The door the raise had on `rebuild`: the pinned root, the one Owner's key, signs a dual act asking line 2. Under the
/// default build it counts for nothing in every order, the root's own pins still stand (format 2 by the pinned root
/// is what a vault does today), and the Owner's next act at line 1 counts: he keeps his say over the policy.
#[test]
fn the_pinned_roots_raise_counts_for_nothing_under_the_default_build_and_the_owner_keeps_line_1() {
    let (m, mut a, holder, base) = pinned_root_and_a_grant_holder();
    let root = a.owner;
    let raised = dual_act(&mut a, &root, &line_2(), &[], log::heads(&m.view()));
    let after = policy_act(&mut a, &root, &Policy::default_of_the_build().next_revision(), &[], vec![raised.id()]);
    let m = every_arrival_order_on(&default_tables(), &base, &[raised.clone(), after.clone()]);
    assert_eq!(log::verdict(&m.view(), &raised.id()), not_built());
    assert_eq!(log::verdict(&m.view(), &after.id()), Some(Verdict::Counted), "the Owner states the policy at line 1 after it");
    assert!(m.folded.vault.pins_of(&a.owner_pub).is_some(), "the root's own pins stand under the default build");
    line_1_stands(&m, &[a.owner_pub, a.s.ks.public(&holder).expect("a key of this test")]);
}

/// A policy value that ARRIVES asking line 2: the raise counted on the machine that signed it (a build that allowed
/// it), and a later act of that machine kept line 2. The same log folded on a machine of the default build (the way
/// acts from another machine, or a backup's or a joined image's log, are folded here) counts both for nothing. What
/// it does not walk: a restored image's own rows before the fold, and the join's hold (`fold::tests::joined_backup`).
#[test]
fn a_raise_that_counted_where_it_was_signed_counts_for_nothing_where_it_arrives() {
    let (m, mut a, _, base) = pinned_root_and_a_grant_holder();
    let root = a.owner;
    let heads = log::heads(&m.view());
    let raised = dual_act(&mut a, &root, &line_2(), &[], heads.clone());
    let kept = dual_act(&mut a, &root, &Policy { signed_as: 2, ..line_2().next_revision() }, &[raised.id()], vec![raised.id()]);
    let signed_there = every_arrival_order_on(&policy_tables(), &base, &[raised.clone(), kept.clone()]);
    assert_eq!(log::verdict(&signed_there.view(), &raised.id()), Some(Verdict::Counted), "a build that allows the raise counts it");
    let here = every_arrival_order_on(&default_tables(), &held_in_order(&signed_there), &[]);
    assert_eq!((log::verdict(&here.view(), &raised.id()), log::verdict(&here.view(), &kept.id())), (not_built(), not_built()));
    line_1_stands(&here, &[a.owner_pub]);
}

/// A hosted vault's root (our host's key, which is no Owner's) pins itself and raises the line before the Owner's key
/// is bound: counted for nothing under the default build, and the Owner's device key holds no pins after it.
#[test]
fn a_hosted_roots_raise_counts_for_nothing_under_the_default_build() {
    let (mut m, mut a, device) = super::enrolment_pins::hosted();
    let host = a.owner;
    super::policy_line::root_pinned(&mut a, &mut m);
    let raised = dual_act(&mut a, &host, &line_2(), &[], log::heads(&m.view()));
    let here = every_arrival_order_on(&default_tables(), &held_in_order(&m), &[raised.clone()]);
    assert_eq!(log::verdict(&here.view(), &raised.id()), not_built());
    line_1_stands(&here, &[a.s.ks.public(&device).expect("a key of this test")]);
}

/// A raise in the same commit as an enrolment (one chain: the Owner's enrolment of a second key of his, then the raise
/// naming it as its parent): the enrolment counts, the raise counts for nothing, and the key enrolled holds no pins.
#[test]
fn a_raise_in_the_same_commit_as_an_enrolment_counts_for_nothing_under_the_default_build() {
    let (m, mut a, _, base) = pinned_root_and_a_grant_holder();
    let root = a.owner;
    // The Owner enrols a second device key of his own, his root key vouching for it.
    let (_, key_pub, enrolment) = enrolment(&mut a, first_person());
    let enrol = a.s.sign(&root, a.vault, KIND_KEY_ENROLLED, enrolment, log::heads(&m.view()));
    let raised = dual_act(&mut a, &root, &line_2(), &[], vec![enrol.id()]);
    let mut here = TestMachine::new(&default_tables(), false);
    here.take_all(&base);
    here.take_all(&[enrol.clone(), raised.clone()]);
    assert_eq!(log::verdict(&here.view(), &enrol.id()), Some(Verdict::Counted), "the enrolment in the commit counts");
    assert_eq!(log::verdict(&here.view(), &raised.id()), not_built());
    line_1_stands(&here, &[key_pub]);
}

/// A Grant holder's act that asks line 2 (a Grant of the Owner's names the policy's key; the holder's key has no
/// pins): the gate's word comes first, before the holder's own line or the Owners' pins are asked.
#[test]
fn a_grant_holders_act_asking_line_2_counts_for_nothing_under_the_default_build() {
    let (m, mut a, holder, base) = pinned_root_and_a_grant_holder();
    let asks = policy_act(&mut a, &holder, &line_2(), &[], log::heads(&m.view()));
    let here = every_arrival_order_on(&default_tables(), &base, &[asks.clone()]);
    assert_eq!(log::verdict(&here.view(), &asks.id()), not_built());
    line_1_stands(&here, &[a.s.ks.public(&holder).expect("a key of this test")]);
}

/// A record of grammar 2 (the close's grammar, with `drops`) and a record of a later grammar this build cannot read,
/// each asking line 2 in the fields every grammar keeps, each signed as a dual record by the pinned root: both count
/// for nothing under the default build.
#[test]
fn records_of_grammar_2_and_of_a_later_grammar_asking_line_2_count_for_nothing_under_the_default_build() {
    let (m, mut a, _, base) = pinned_root_and_a_grant_holder();
    let root = a.owner;
    let heads = log::heads(&m.view());
    let grammar_2 = Policy { drops: vec![Id::of(P, &[b"a dropped capsule"])], ..line_2() };
    assert_eq!(grammar_2.to_value().as_map().and_then(|map| map.get("grammar")).and_then(Value::as_int), Some(core_secret::policy::GRAMMAR_DROPS));
    let signer = a.owner_pub;
    let seq_before = a.s.seq.get(&signer).copied().unwrap_or(0);
    let of_grammar_2 = dual_act(&mut a, &root, &grammar_2, &[], heads.clone());
    // The other record is the root's next act after the same heads, folded on its own: the same number.
    a.s.seq.insert(signer, seq_before);
    let Value::Map(mut later) = line_2().to_value() else { panic!("a policy is a map") };
    later.insert("grammar".to_string(), Value::Int(9));
    let write = core_setting::SlotWrite::set(KEY_CRYPTO_POLICY, SettingPlace::Vault, &Value::Map(later), vec![]);
    let seq = a.s.seq.entry(signer).or_insert(0);
    *seq += 1;
    let body = ActBody { vault: Some(a.vault), kind: core_setting::ACT_SET, payload: core_setting::SettingActPayload { writes: vec![write] }.encode(), signer, seq: *seq, parents: heads, at: Moment(10 + *seq), actor: None };
    let of_a_later_grammar = SignedAct::sign_for_use(body, &a.s.ks, &root, core_secret::SignatureUse::PolicyAct).expect("the keystore signs");
    for act in [of_grammar_2, of_a_later_grammar] {
        let here = every_arrival_order_on(&default_tables(), &base, &[act.clone()]);
        assert_eq!(log::verdict(&here.view(), &act.id()), not_built());
        line_1_stands(&here, &[a.owner_pub]);
    }
}

/// A conflict whose one head asks line 2: the pinned root's raise and a Grant holder's act at line 1 of the same
/// moment. Under the default build the raise counts for nothing, so there is no conflict: the holder's value is in
/// force, Settled, on every machine in every order.
#[test]
fn a_conflict_whose_one_head_asks_line_2_leaves_line_1_settled_under_the_default_build_in_every_order() {
    in_both_orders_of(|| {
        let (m, mut a, holder, base) = pinned_root_and_a_grant_holder();
        let (root, heads) = (a.owner, log::heads(&m.view()));
        let raised = dual_act(&mut a, &root, &line_2(), &[], heads.clone());
        let at_line_1 = Policy::default_of_the_build().next_revision();
        let beside = policy_act(&mut a, &holder, &at_line_1, &[], heads);
        let here = every_arrival_order_on(&default_tables(), &base, &[raised.clone(), beside.clone()]);
        assert_eq!(log::verdict(&here.view(), &raised.id()), not_built());
        assert_eq!(log::verdict(&here.view(), &beside.id()), Some(Verdict::Counted));
        assert_eq!(in_force(&here), (core_setting::SlotRead::Value(at_line_1.to_value()), core_decls::setting::SlotStanding::Settled));
        line_1_stands(&here, &[a.s.ks.public(&holder).expect("a key of this test")]);
        (raised.id(), beside.id())
    });
}
