//! The encryption switch's seams 1 and 2 (its design, part 8), with a made-up key and a made-up rule: a key ordered
//! and never merged, whose order and whose check of a change are supplied by the notion that owns it.

use super::*;
use core_rows::act::FoldRule;
use std::collections::BTreeMap;

pub(super) const POLICY: Name = Name::new("test.policy");
const POLICY_RULE: Name = Name::new("test.policy_rule");
const REFUSED: Name = Name::new("test.policy_refused");

/// The made-up order: the larger level is the stricter.
pub(super) fn larger_is_no_wider(a: &Value, b: &Value) -> bool {
    matches!((a.as_int(), b.as_int()), (Some(a), Some(b)) if a >= b)
}

/// The made-up check. A clear never counts. Two or more values before are a conflict: only the Owner ends it, with a
/// level above both. Under a Grant a change may only tighten, from the default level 5 when nothing stood before.
pub(super) fn made_up_check(before: &[Value], after: Option<&Value>, signer: ChangeSigner) -> Result<(), core_base::register::Refusal> {
    let refuse = |why: &str| Err(core_base::register::Refusal::new(REFUSED, why.to_string()));
    let Some(after) = after.and_then(Value::as_int) else { return refuse("the policy is never cleared") };
    let highest = before.iter().filter_map(Value::as_int).max().unwrap_or(5);
    match (before.len() > 1, signer) {
        (true, ChangeSigner::UnderGrant) => refuse("only the Owner ends a conflict"),
        (true, ChangeSigner::Owner) if after <= highest => refuse("the act that ends a conflict stands above both"),
        (false, ChangeSigner::UnderGrant) if after < highest => refuse("under a Grant a change only tightens"),
        _ => Ok(()),
    }
}

const RULE: SuppliedRule = SuppliedRule { no_wider: larger_is_no_wider, check: made_up_check, check_signed: None };

fn policy_key() -> KeyDecl {
    KeyDecl::new(POLICY, Value::Int(5), Value::Int(i64::MAX), CompareRule::OrderedNeverMerged).supplied_rule(POLICY_RULE).risky()
}

pub(super) fn policy_table() -> KeyTable {
    policy_table_with(RULE)
}

/// [`policy_table`] with `rule` as the policy's supplied rule.
pub(super) fn policy_table_with(rule: SuppliedRule) -> KeyTable {
    let mut all = decls();
    all.push((CORE, policy_key()));
    KeyTable::build_with(all, [(CORE, POLICY_RULE, rule)]).expect("the policy key holds together")
}

pub(super) fn level(name: &str, level: i64, seen: &[&str]) -> core_rows::act::ActParts {
    let write = act(name, vec![SlotWrite::set(POLICY, SettingPlace::Vault, &Value::Int(level), seen.iter().map(|s| id(s)).collect())]);
    parts(name, write.kind, write.payload)
}

/// Folds each act as the Owner's (`true`) or as one under a Grant of the Owner's that names the policy. An act's
/// ancestors are handed as the Gate proves them: here, the acts it names as seen and theirs.
pub(super) fn folded(keys: &KeyTable, acts: &[(&core_rows::act::ActParts, bool)]) -> SettingPart {
    let named_only: Vec<_> = acts.iter().map(|(act, by_owner)| (*act, *by_owner, &[][..])).collect();
    folded_after(keys, &named_only)
}

/// As [`folded`], each act written after the acts of its third value as well, named as seen or not. The ancestry is
/// worked out from all the acts, so it is the same in whatever order they are folded.
pub(super) fn folded_after(keys: &KeyTable, acts: &[(&core_rows::act::ActParts, bool, &[&str])]) -> SettingPart {
    folded_at_lines(keys, acts, &BTreeMap::new())
}

/// As [`folded_after`], an act named in `lines` folded with the line its own signature meets
/// ([`SettingFold::fold_act_at_line`]), as the Gate's fold hands it; any other with none.
pub(super) fn folded_at_lines(keys: &KeyTable, acts: &[(&core_rows::act::ActParts, bool, &[&str])], lines: &BTreeMap<Id, u8>) -> SettingPart {
    let proofs = owner_proofs();
    let names_policy = [OwnerGrant { grant: id("grant for the policy"), keys: vec![POLICY] }];
    let parents: BTreeMap<Id, Vec<Id>> = acts
        .iter()
        .map(|(act, _, unnamed)| {
            let named = SettingActPayload::decode(&act.payload).expect("a test act decodes").writes.into_iter().flat_map(|w| w.seen);
            (act.id, named.chain(unnamed.iter().map(|s| id(s))).collect())
        })
        .collect();
    let mut part = SettingPart::new();
    for (act, by_owner, _) in acts {
        let (mut ancestors, mut todo) = (BTreeSet::new(), vec![act.id]);
        while let Some(next) = todo.pop() {
            todo.extend(parents.get(&next).into_iter().flatten().filter(|p| ancestors.insert(**p)));
        }
        let handed = SettingHanded { keys, proofs: &proofs, signer_is_owner: *by_owner, owner_grants: &names_policy, ancestors: &ancestors, rows: &BTreeMap::new(), rootings_batch: false };
        match lines.get(&act.id) {
            Some(line) => SettingFold.fold_act_at_line(&mut part, act, &handed, *line),
            None => SettingFold.fold_act(&mut part, act, &handed),
        }
        .expect("the fold holds the act");
    }
    part
}

/// Every order of `n` things.
fn orders(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    orders(n - 1).into_iter().flat_map(|o| (0..n).map(move |at| [&o[..at], &[n - 1], &o[at..]].concat())).collect()
}

pub(super) fn policy_read(part: &SettingPart, keys: &KeyTable) -> (SlotRead, SlotStanding) {
    part.read(&vault_slot(&POLICY), keys, &SlotRead::Value(Value::Int(5))).expect("the policy is a key of this build")
}

/// The promise of seam 2: a change the supplied check refuses does not count, and two machines that hold the same
/// acts agree on it whatever order the acts arrived in. The refused act is held (a replay changes nothing), is no
/// head that waits and no head in conflict, and an act that saw it stands on what it saw.
#[test]
fn a_change_the_supplied_check_refuses_does_not_count_on_two_folds_in_both_orders() {
    let keys = policy_table();
    let (first, loosens, tightens) = (level("first", 7, &[]), level("loosens", 3, &["first"]), level("tightens", 9, &["first"]));
    let one = folded(&keys, &[(&first, true), (&loosens, false), (&tightens, false)]);
    let other = folded(&keys, &[(&first, true), (&tightens, false), (&loosens, false)]);
    assert_eq!(one, other, "the same acts, the same part");
    for part in [&one, &other] {
        assert_eq!(policy_read(part, &keys), (SlotRead::Value(Value::Int(9)), SlotStanding::Settled));
        assert!(part.holds(&id("loosens")), "the refused act is held, so a replay changes nothing");
    }
    // Alone after the first, the refused act leaves the slot as it was: settled at 7, neither waiting nor in conflict.
    let alone = folded(&keys, &[(&first, true), (&loosens, false)]);
    assert_eq!(policy_read(&alone, &keys), (SlotRead::Value(Value::Int(7)), SlotStanding::Settled));
    // An act that saw only the refused one replaces what that one saw.
    let after = folded(&keys, &[(&first, true), (&loosens, false), (&level("after", 8, &["loosens"]), false)]);
    assert_eq!(policy_read(&after, &keys), (SlotRead::Value(Value::Int(8)), SlotStanding::Settled));
    // An act that saw the refused one beside the act that replaced the same head ends no conflict: it replaces one value.
    let beside = level("beside", 10, &["loosens", "tightens"]);
    for order in [[&loosens, &tightens], [&tightens, &loosens]] {
        let part = folded(&keys, &[(&first, true), (order[0], false), (order[1], false), (&beside, false)]);
        assert_eq!(policy_read(&part, &keys), (SlotRead::Value(Value::Int(10)), SlotStanding::Settled));
    }
    // A refused first act leaves the slot empty: the accepted default stands, with the standing of a slot never changed.
    let nothing = folded(&keys, &[(&level("below the default", 2, &[]), false)]);
    assert_eq!(policy_read(&nothing, &keys), (SlotRead::Value(Value::Int(5)), SlotStanding::Empty));
    // The fold's view writes no row for it.
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    assert!(projection(&store.snapshot(), &nothing, &keys).is_empty());
}

/// The promise behind judging at every read: the verdict follows what a seen act counts for, so a proof that arrives
/// late brings two machines to the same reading. On the machine that could not yet prove the first act, the second
/// replaced nothing and counted; once the proof is there it is refused, as on the machine that had it from the start.
#[test]
fn a_late_proof_of_a_seen_act_brings_two_machines_to_the_same_verdict() {
    let keys = policy_table();
    let write = |name: &str, value: i64, seen: &[&str]| {
        act(name, vec![SlotWrite::set(POLICY, SettingPlace::Vault, &Value::Int(value), seen.iter().map(|s| id(s)).collect())])
    };
    let (first, below) = (write("first", 7, &[]), write("below", 6, &["first"]));
    let mut had_the_proof = SettingPart::new();
    fold(&mut had_the_proof, &first, &owner_proofs(), &keys).unwrap();
    fold(&mut had_the_proof, &below, &owner_proofs(), &keys).unwrap();
    assert_eq!(policy_read(&had_the_proof, &keys), (SlotRead::Value(Value::Int(7)), SlotStanding::Settled), "6 under 7 is refused");
    let mut proof_came_late = SettingPart::new();
    fold(&mut proof_came_late, &first, &unproved(), &keys).unwrap();
    fold(&mut proof_came_late, &below, &owner_proofs(), &keys).unwrap();
    assert_eq!(policy_read(&proof_came_late, &keys).0, SlotRead::Value(Value::Int(6)), "the first is a proposal: 6 replaces nothing");
    recount(&mut proof_came_late, &id("first"), &owner_proofs(), &keys).unwrap();
    assert_eq!(policy_read(&proof_came_late, &keys), (SlotRead::Value(Value::Int(7)), SlotStanding::Settled));
    assert_eq!(proof_came_late, had_the_proof);
}

/// The promise: the check is told who signed. The same loosening counts when the Owner signs it and has no effect
/// under a Grant that names the key; the write of a vault with no root is told the same.
#[test]
fn an_act_under_a_grant_is_handed_under_a_grant_and_the_owners_is_handed_the_owner() {
    let keys = policy_table();
    let (first, loosens) = (level("first", 7, &[]), level("loosens", 3, &["first"]));
    let by_owner = folded(&keys, &[(&first, true), (&loosens, true)]);
    assert_eq!(policy_read(&by_owner, &keys).0, SlotRead::Value(Value::Int(3)));
    let under_grant = folded(&keys, &[(&first, true), (&loosens, false)]);
    assert_eq!(policy_read(&under_grant, &keys).0, SlotRead::Value(Value::Int(7)));
    // The question before signing has the fold's answer.
    let slot = vault_slot(&POLICY);
    assert_eq!(under_grant.check_next(&slot, &keys, Some(&Value::Int(6)), ChangeSigner::UnderGrant).unwrap_err().word, REFUSED);
    assert!(under_grant.check_next(&slot, &keys, Some(&Value::Int(6)), ChangeSigner::Owner).is_ok());
    assert!(under_grant.check_next(&slot, &keys, Some(&Value::Int(8)), ChangeSigner::UnderGrant).is_ok());
    // The fold's view of a slot in conflict is one row that cannot name both heads. With no fold to judge afterwards
    // the row stands as the key's strictest (the second reading, change.rs:151); in a rooted vault the answer is the
    // fold's own, which is handed both values.
    let forked = folded(&keys, &[(&first, true), (&level("eight", 8, &["first"]), true), (&level("nine", 9, &["first"]), true)]);
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    apply(&mut w, projection(&store.snapshot(), &forked, &keys), "the fold's view");
    let in_conflict = store.snapshot();
    assert_eq!(check_change(&in_conflict, &keys, &POLICY, SettingPlace::Vault, Some(&Value::Int(10)), ChangeSigner::UnderGrant).unwrap_err().word, REFUSED);
    assert_eq!(set(&in_conflict, &keys, &POLICY, SettingPlace::Vault, Value::Int(10)).unwrap_err().word, REFUSED, "no root: not passed on");
    let rooted = |level: i64, signer| set_as(&in_conflict, &keys, &POLICY, SettingPlace::Vault, Value::Int(level), signer, Some(&forked));
    assert_eq!(rooted(10, ChangeSigner::UnderGrant).unwrap_err().word, REFUSED, "only the Owner ends a conflict");
    assert_eq!(rooted(9, ChangeSigner::Owner).unwrap_err().word, REFUSED, "not above both heads");
    assert!(rooted(10, ChangeSigner::Owner).is_ok());
    assert_eq!(forked.check_next(&slot, &keys, Some(&Value::Int(10)), ChangeSigner::UnderGrant).unwrap_err().word, REFUSED);
    assert_eq!(forked.check_next(&slot, &keys, Some(&Value::Int(9)), ChangeSigner::Owner).unwrap_err().word, REFUSED);
    assert!(forked.check_next(&slot, &keys, Some(&Value::Int(10)), ChangeSigner::Owner).is_ok());
    // With no root: `set` and `clear` are checked as under a Grant; the Owner's change names the Owner.
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    assert_eq!(set(&store.snapshot(), &keys, &POLICY, SettingPlace::Vault, Value::Int(4)).unwrap_err().word, REFUSED);
    let by_owner = set_as(&store.snapshot(), &keys, &POLICY, SettingPlace::Vault, Value::Int(4), ChangeSigner::Owner, None).expect("the Owner loosens");
    apply(&mut w, by_owner, "the owner loosens");
    assert_eq!(set(&store.snapshot(), &keys, &POLICY, SettingPlace::Vault, Value::Int(3)).unwrap_err().word, REFUSED, "below the row now there");
    assert!(set(&store.snapshot(), &keys, &POLICY, SettingPlace::Vault, Value::Int(6)).is_ok());
    assert_eq!(clear_as(&store.snapshot(), &keys, &POLICY, SettingPlace::Vault, ChangeSigner::Owner, None).unwrap_err().word, REFUSED);
    // A row of a vault with no root was checked when it was written: the fold of the rows puts it to no check again.
    assert_eq!(policy_read(&SettingPart::from_rows(&store.snapshot()), &keys).0, SlotRead::Value(Value::Int(4)));
}

/// The promise of seam 1: a key ordered and never merged never merges two differing heads. Two acts that saw the same
/// head stay a conflict in either order, the last value both descend from stays in force, and only an act that saw
/// both and that the check lets count ends it: the check is handed both values.
#[test]
fn a_key_ordered_and_never_merged_keeps_two_differing_heads_a_conflict_until_an_act_that_saw_both() {
    let keys = policy_table();
    let (first, eight, nine) = (level("first", 7, &[]), level("eight", 8, &["first"]), level("nine", 9, &["first"]));
    let ends_low = level("ends low", 9, &["eight", "nine"]);
    let ends = level("ends", 10, &["eight", "nine"]);
    for order in [[&eight, &nine], [&nine, &eight]] {
        let forked = [(&first, true), (order[0], true), (order[1], true)];
        let part = folded(&keys, &forked);
        assert_eq!(policy_read(&part, &keys), (SlotRead::Value(Value::Int(7)), SlotStanding::Conflict), "never the stricter of the two");
        // Under a Grant nobody ends it; the Owner's act that does not stand above both is refused as well.
        for (act, by_owner) in [(&ends, false), (&ends_low, true)] {
            let mut still = forked.to_vec();
            still.push((act, by_owner));
            assert_eq!(policy_read(&folded(&keys, &still), &keys).1, SlotStanding::Conflict);
        }
        let mut ended = forked.to_vec();
        ended.push((&ends, true));
        assert_eq!(policy_read(&folded(&keys, &ended), &keys), (SlotRead::Value(Value::Int(10)), SlotStanding::Settled));
    }
}

/// The promise of seam 1: the direction of a change, and the key's place on the taint line, are the supplied order's.
#[test]
fn the_direction_of_a_change_and_the_taint_line_follow_the_supplied_order() {
    let keys = policy_table();
    let decl = keys.get(&POLICY).unwrap();
    assert_eq!(direction_under(decl, keys.supplied(&POLICY), &Value::Int(7), &Value::Int(9)), Direction::Tightens);
    assert_eq!(direction_under(decl, keys.supplied(&POLICY), &Value::Int(7), &Value::Int(3)), Direction::Loosens);
    assert_eq!(direction_under(decl, None, &Value::Int(7), &Value::Int(9)), Direction::CannotCompare, "Setting knows no order of its own");
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    let owner = Actor::Person(id("owner"));
    let tighter = classify_change(&store.snapshot(), &keys, &owner, &Kin::default(), &POLICY, SettingPlace::Vault, Some(&Value::Int(6))).unwrap();
    assert_eq!(tighter.direction, Direction::Tightens);
    let looser = value_change(&store.snapshot(), &keys, &POLICY, SettingPlace::Vault, Some(&Value::Int(4))).unwrap();
    assert!(matches!(looser, ChangeOf::Value { direction: Direction::Loosens, .. }), "the list of changes says which way");
    assert!(relaxed_risky(&store.snapshot(), &keys).is_empty(), "at its default the key is not on the taint line");
    apply(&mut w, set_as(&store.snapshot(), &keys, &POLICY, SettingPlace::Vault, Value::Int(4), ChangeSigner::Owner, None).unwrap(), "looser");
    let relaxed = relaxed_risky(&store.snapshot(), &keys);
    assert!(relaxed.iter().any(|r| r.key == POLICY && r.value_looser && r.value_in_force == Value::Int(4)), "{relaxed:?}");
}

/// The door: a key that names a rule the table of keys was not handed is refused when the table is put together,
/// never passed with no check; so is a key ordered and never merged that names no rule.
#[test]
fn a_key_that_names_a_supplied_rule_the_table_was_not_handed_is_refused() {
    let refused = |decl: KeyDecl, supplied: Vec<(Name, Name, SuppliedRule)>| KeyTable::build_with(vec![(CORE, decl)], supplied).unwrap_err();
    assert_eq!(KeyTable::build(vec![(CORE, policy_key())]).unwrap_err().word, words::DECLARATION_INVALID);
    let other_name = refused(policy_key(), vec![(CORE, Name::new("test.another_rule"), RULE)]);
    assert!(other_name.to_string().contains("test.policy_rule"), "{other_name}");
    let no_name = KeyDecl::new(POLICY, Value::Int(5), Value::Int(9), CompareRule::OrderedNeverMerged);
    assert_eq!(refused(no_name, vec![(CORE, POLICY_RULE, RULE)]).word, words::DECLARATION_INVALID);
    assert_eq!(refused(policy_key(), vec![(CORE, POLICY_RULE, RULE), (CORE, POLICY_RULE, RULE)]).word, words::DECLARED_TWICE);
    // A rule is found by its owner and its name: the key of another owner (a pack's) cannot name a notion's rule.
    let anothers = KeyTable::build_with(vec![(GRANT, policy_key())], [(CORE, POLICY_RULE, RULE)]).unwrap_err();
    assert_eq!(anothers.word, words::DECLARATION_INVALID);
    assert!(anothers.to_string().contains("not handed by grant"), "{anothers}");
}

/// The door (the second reading, key.rs:52): a key ordered and never merged takes a value at the vault alone. Below
/// the vault the narrowest value would decide, and could be looser than the vault's with nothing on the taint line.
#[test]
fn a_key_ordered_and_never_merged_is_declared_at_the_vault_alone() {
    use PlaceKind::*;
    for places in [&[Vault, Person][..], &[Project], &[Vault, Machine], &[Vault, Item]] {
        let refused = KeyTable::build_with(vec![(CORE, policy_key().at(places))], [(CORE, POLICY_RULE, RULE)]).unwrap_err();
        assert_eq!(refused.word, words::DECLARATION_INVALID);
        assert!(refused.to_string().contains("at the vault alone"), "{refused}");
    }
    let at_a_row = policy_key().at(&[Vault, Row]).rows_of(&[Name::new("test.account")]);
    assert!(KeyTable::build_with(vec![(CORE, at_a_row)], [(CORE, POLICY_RULE, RULE)]).unwrap_err().to_string().contains("at the vault alone"));
    assert!(KeyTable::build_with(vec![(CORE, policy_key().at(&[Vault]))], [(CORE, POLICY_RULE, RULE)]).is_ok());
}

/// The door for the key the encryption switch declares: a key ordered and never merged may declare its absent value
/// as the strictest end (and only there), the absent value ranks there without being handed to the supplied order,
/// and a strictest value wider than the default by the supplied order does not enter the table of keys.
#[test]
fn a_key_ordered_and_never_merged_may_hold_its_absent_value_at_the_strictest_end() {
    let table = |decl: KeyDecl| KeyTable::build_with(vec![(CORE, decl)], [(CORE, POLICY_RULE, RULE)]);
    let nothing_allowed = KeyDecl::new(POLICY, Value::Int(5), Value::Absent, CompareRule::OrderedNeverMerged)
        .supplied_rule(POLICY_RULE)
        .absent(AbsentEnd::Strictest, ValueType::Int);
    let keys = table(nothing_allowed.clone()).expect("the absent value at the strictest end holds together");
    let (decl, rule) = (keys.get(&POLICY).unwrap(), keys.supplied(&POLICY));
    assert_eq!(direction_under(decl, rule, &Value::Int(7), &Value::Absent), Direction::Tightens);
    assert_eq!(direction_under(decl, rule, &Value::Absent, &Value::Int(i64::MAX)), Direction::Loosens);
    assert_eq!(direction_under(decl, rule, &Value::Absent, &Value::Absent), Direction::Same);
    let at_the_loosest_end = KeyDecl { strictest: Value::Int(9), ..nothing_allowed }.absent(AbsentEnd::Loosest, ValueType::Int);
    assert!(table(at_the_loosest_end).unwrap_err().to_string().contains("no order"));
    let wider_strictest = KeyDecl { strictest: Value::Int(1), ..policy_key() };
    assert!(table(wider_strictest).unwrap_err().to_string().contains("wider than its default"));
}

/// The door: no stored byte of a normal key that names no rule changes: the folded part of such a key does not name
/// the signer. The signer is kept for every signed act of a risky key, with a rule or without (the second reading,
/// slot.rs:649), so a key that gains a rule in a later build has its earlier acts checked; such a part reads back.
#[test]
fn the_folded_part_of_a_key_with_no_supplied_rule_keeps_its_bytes() {
    use core_rows::form::{decode, encode};
    let keys = policy_table();
    let names_the_signer = |part: &SettingPart| encode(part).unwrap().windows(6).any(|w| w == b"signer");
    let write = act("a cap", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(3), vec![])]);
    let plain = folded(&keys, &[(&parts("a cap", write.kind, write.payload), true)]);
    assert!(!names_the_signer(&plain), "a normal key's act with no rule does not name its signer");
    let checked = folded(&keys, &[(&level("first", 7, &[]), true)]);
    assert!(names_the_signer(&checked));
    assert_eq!(decode::<SettingPart>(&encode(&checked).unwrap()).unwrap(), checked);
    // A risky key that names no rule: the same act folded by this build and by one in which the key names a rule
    // holds the same bytes, and the later build's check finds who signed.
    let risky_no_rule = KeyDecl::new(POLICY, Value::Int(5), Value::Int(i64::MAX), CompareRule::LargerIsStricter).risky();
    let before_the_rule = KeyTable::build(vec![(CORE, risky_no_rule)]).unwrap();
    let (first, loosens) = (level("first", 7, &[]), level("loosens", 3, &["first"]));
    let earlier_build = folded(&before_the_rule, &[(&first, true), (&loosens, false)]);
    assert!(names_the_signer(&earlier_build));
    assert_eq!(earlier_build, folded(&keys, &[(&first, true), (&loosens, false)]));
    assert_eq!(policy_read(&earlier_build, &keys).0, SlotRead::Value(Value::Int(7)), "the act from before the rule is put to the check");
}

/// The door (the second reading of the mend, slot.rs:233): a key that names no rule reads on every build as it did
/// before the ancestry was kept. Two acts in conflict, one of them written after an act it did not name: the last
/// value both NAMED stays in force (7), whether the part keeps that ancestry (folded while the key named a rule) or
/// not; and the fold keeps none for a key with no rule, a risky one included. With the rule, the check is handed it.
#[test]
fn a_key_that_names_no_rule_reads_by_the_acts_each_act_named_alone() {
    let (with_the_rule, risky_no_rule) = (policy_table(), KeyDecl::new(POLICY, Value::Int(5), Value::Int(i64::MAX), CompareRule::NotComparable).risky());
    let no_rule = KeyTable::build(vec![(CORE, risky_no_rule)]).unwrap();
    let (first, nine) = (level("first", 7, &[]), level("nine", 9, &["first"]));
    let (ten, eleven) = (level("ten", 10, &["first"]), level("eleven", 11, &["first", "nine"]));
    let acts: [(&core_rows::act::ActParts, bool, &[&str]); 4] = [(&first, true, &[]), (&nine, true, &[]), (&ten, true, &["nine"]), (&eleven, true, &[])];
    let keeps_ancestry = |part: &SettingPart| core_rows::form::encode(part).unwrap().windows(8).any(|w| w == b"also_saw");
    let (kept, not_kept) = (folded_after(&with_the_rule, &acts), folded_after(&no_rule, &acts));
    assert!(keeps_ancestry(&kept) && !keeps_ancestry(&not_kept));
    for part in [&kept, &not_kept] {
        assert_eq!(policy_read(part, &no_rule), (SlotRead::Value(Value::Int(7)), SlotStanding::Conflict));
    }
    assert_eq!(policy_read(&kept, &with_the_rule), (SlotRead::Value(Value::Int(9)), SlotStanding::Conflict), "the rule's key: both replaced the 9");
}

/// The promise (the second reading's HIGH): an act under a Grant never puts an older, looser value back in force.
/// Written after the Owner's act and naming only an older head, it replaces what it was written after and the check
/// refuses it as the loosening it is. Written beside the Owner's act, neither seeing the other, it never forks it: the
/// Owner's act counts, in every order of arrival. Two acts under Grants that saw the same head stay a conflict.
#[test]
fn an_act_under_a_grant_never_forks_the_owners_act_nor_brings_an_older_value_back() {
    let keys = policy_table();
    let settled_at = |part: &SettingPart, level: i64| assert_eq!(policy_read(part, &keys), (SlotRead::Value(Value::Int(level)), SlotStanding::Settled));
    let (first, nine, eight) = (level("first", 7, &[]), level("nine", 9, &["first"]), level("eight", 8, &["first"]));
    // 7, then 9 by the Owner, then 8 under a Grant, written after the 9 and naming only the first.
    let stale = folded_after(&keys, &[(&first, true, &[]), (&nine, true, &[]), (&eight, false, &["nine"])]);
    settled_at(&stale, 9);
    // The same between two acts under Grants: the stale name reaches no earlier value either.
    let stale_under_grants = folded_after(&keys, &[(&first, true, &[]), (&nine, false, &[]), (&eight, false, &["nine"])]);
    settled_at(&stale_under_grants, 9);
    // Neither saw the other: the Owner's 9 counts whichever arrives first, and both machines hold the same part.
    let owner_first = folded(&keys, &[(&first, true), (&nine, true), (&eight, false)]);
    let grant_first = folded(&keys, &[(&first, true), (&eight, false), (&nine, true)]);
    assert_eq!(owner_first, grant_first);
    settled_at(&owner_first, 9);
    assert!(owner_first.holds(&id("eight")), "the overruled act is held, so a replay changes nothing");
    // The Owner's act counts also where it is the looser of the two: the rule asks who signed, not which is stricter.
    let (six, ten) = (level("six", 6, &["first"]), level("ten", 10, &["first"]));
    for order in [[(&six, true), (&ten, false)], [(&ten, false), (&six, true)]] {
        settled_at(&folded(&keys, &[(&first, true), order[0], order[1]]), 6);
    }
    // An act that saw only the overruled one stands on what that one saw: under a Grant it is still beside the Owner's
    // act and overruled with it; the Owner's own is a second act of the Owner's on the same head, a conflict.
    let (after_eight, both) = (level("after eight", 10, &["eight"]), level("both", 10, &["nine", "eight"]));
    settled_at(&folded(&keys, &[(&first, true), (&nine, true), (&eight, false), (&after_eight, false)]), 9);
    let owners_fork = folded(&keys, &[(&first, true), (&nine, true), (&eight, false), (&after_eight, true)]);
    assert_eq!(policy_read(&owners_fork, &keys), (SlotRead::Value(Value::Int(7)), SlotStanding::Conflict));
    // An act that saw both replaces the Owner's value alone, so one under a Grant may tighten from it.
    settled_at(&folded(&keys, &[(&first, true), (&nine, true), (&eight, false), (&both, false)]), 10);
    // Two acts under Grants that differ and saw the same head stay a conflict, as two of the Owner's do.
    for order in [[&nine, &eight], [&eight, &nine]] {
        let part = folded(&keys, &[(&first, true), (order[0], false), (order[1], false)]);
        assert_eq!(policy_read(&part, &keys), (SlotRead::Value(Value::Int(7)), SlotStanding::Conflict));
    }
}

/// The limit of the rule above, held as built (the second reading of the mend, slot.rs:356): an Owner's act that the
/// check refuses still overrules an act under a Grant written beside it. 7 by the Owner; 9 under a Grant; the Owner's
/// clear beside the 9, which the check refuses. Neither counts: the read falls back to the 7 both were written after,
/// settled, with the same part in every order of arrival. It takes the Owner's own signature, and the holder of the
/// Grant signs again after seeing the Owner's act.
#[test]
fn an_owners_act_the_check_refuses_still_overrules_an_act_under_a_grant_beside_it() {
    let keys = policy_table();
    let clear = act("clear", vec![SlotWrite::clear(POLICY, SettingPlace::Vault, vec![id("first")])]);
    let acts = [(&level("first", 7, &[]), true), (&level("nine", 9, &["first"]), false), (&parts("clear", clear.kind, clear.payload), true)];
    assert_eq!(policy_read(&folded(&keys, &acts[..2]), &keys), (SlotRead::Value(Value::Int(9)), SlotStanding::Settled), "before the clear");
    let in_order = folded(&keys, &acts);
    for order in orders(acts.len()) {
        let part = folded(&keys, &order.iter().map(|at| acts[*at]).collect::<Vec<_>>());
        assert_eq!(policy_read(&part, &keys), (SlotRead::Value(Value::Int(7)), SlotStanding::Settled), "the order {order:?}");
        assert_eq!(part, in_order, "the order {order:?}");
    }
}

/// The promise (the second reading, slot.rs:656): the fold holds the same acts in every order of arrival. Two acts
/// under a Grant that named the Owner's act as seen arrive before it: alone each is refused (under the default), and
/// the slot reads as empty. The Owner's act arrives, both count and differ: a conflict, as in the order the Gate folds.
#[test]
fn an_act_that_arrives_after_the_acts_that_saw_it_is_held_and_they_count_as_in_the_other_order() {
    let keys = policy_table();
    let (owners, three, four) = (level("owners", 2, &[]), level("three", 3, &["owners"]), level("four", 4, &["owners"]));
    let before_it = folded(&keys, &[(&three, false), (&four, false)]);
    assert_eq!(policy_read(&before_it, &keys), (SlotRead::Value(Value::Int(5)), SlotStanding::Empty));
    let late = folded(&keys, &[(&three, false), (&four, false), (&owners, true)]);
    let in_order = folded(&keys, &[(&owners, true), (&three, false), (&four, false)]);
    assert_eq!(late, in_order, "the same acts, the same part");
    assert_eq!(policy_read(&late, &keys), (SlotRead::Value(Value::Int(2)), SlotStanding::Conflict));
    // One act that waited: the slot goes from empty to settled at its value.
    let one = folded(&keys, &[(&three, false), (&owners, true)]);
    assert_eq!(policy_read(&one, &keys), (SlotRead::Value(Value::Int(3)), SlotStanding::Settled));
}

/// The promise (SG-1) of the two rules above, and its limit. Acts that named every act they were written after: the
/// fold holds every act and the slot reads the same in all 24 orders of arrival. An act written after one it did NOT
/// name (the third set: the 8 was written after the 9 and names only the first; the check refuses it as the loosening
/// it is, and a 10 that saw the 9 stands): the read is the same in every order in which it arrives after that act,
/// which the Gate guarantees (it folds an act's parents first); folded before it, the act reads as written beside it,
/// here a conflict of acts under Grants over the 7. In every parents-first order the part is the same to the byte. The first set ends with an act that saw the Owner's act and the overruled one; the second
/// has the Owner's act beside two acts under Grants that fork each other.
#[test]
fn a_checked_slot_reads_the_same_in_every_order_that_folds_an_act_after_the_acts_it_did_not_name() {
    let keys = policy_table();
    let (first, nine, eight) = (level("first", 7, &[]), level("nine", 9, &["first"]), level("eight", 8, &["first"]));
    let (both, six) = (level("both", 10, &["nine", "eight"]), level("six", 6, &["first"]));
    type Set<'a> = Vec<(&'a core_rows::act::ActParts, bool, &'a [&'a str])>;
    let ends_at_ten: Set = vec![(&first, true, &[]), (&nine, true, &[]), (&eight, false, &[]), (&both, false, &[])];
    let owner_beside_two: Set = vec![(&first, true, &[]), (&nine, false, &[]), (&eight, false, &[]), (&six, true, &[])];
    let ten = level("ten", 10, &["nine"]);
    let stale: Set = vec![(&first, true, &[]), (&nine, false, &[]), (&eight, false, &["nine"]), (&ten, false, &[])];
    let named = |act: &core_rows::act::ActParts| SettingActPayload::decode(&act.payload).unwrap().writes.into_iter().flat_map(|w| w.seen).collect::<Vec<Id>>();
    for (acts, level) in [(ends_at_ten, 10), (owner_beside_two, 6), (stale, 10)] {
        let in_order = folded_after(&keys, &acts);
        assert_eq!(policy_read(&in_order, &keys), (SlotRead::Value(Value::Int(level)), SlotStanding::Settled));
        let mut parents_first = 0;
        for order in orders(acts.len()) {
            let arrived: Set = order.iter().map(|at| acts[*at]).collect();
            let part = folded_after(&keys, &arrived);
            let all_earlier = |n: usize, ids: &[Id]| ids.iter().all(|s| arrived[..n].iter().any(|(a, ..)| a.id == *s));
            let after_unnamed = arrived.iter().enumerate().all(|(n, (_, _, unnamed))| all_earlier(n, &unnamed.iter().map(|s| id(s)).collect::<Vec<Id>>()));
            if after_unnamed {
                assert_eq!(policy_read(&part, &keys), policy_read(&in_order, &keys), "the order {order:?}");
            } else {
                assert_eq!(policy_read(&part, &keys), (SlotRead::Value(Value::Int(7)), SlotStanding::Conflict), "the order {order:?}: read as beside it");
            }
            if after_unnamed && arrived.iter().enumerate().all(|(n, (act, ..))| all_earlier(n, &named(act))) {
                assert_eq!(part, in_order, "the order {order:?}");
                parents_first += 1;
            }
        }
        assert!(parents_first > 1, "more than one order of the Gate's was folded");
    }
}
