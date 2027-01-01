use super::*;

mod switch_review;
use crate::envelope::{Sealing, seal_for, seal_for_machine};
use crate::inventory::{CapsuleContext, Protects};
use crate::rule::{Level, Line};
use crate::{Keystore, world_key};
use core_base::fingerprint::{Id, Purpose};
use core_decls::setting::{PlaceKind, Restore, SetBy, Sync};
use core_rows::act::{ActParts, FoldRule};
use core_rows::scope::Moment;
use core_setting::{ACT_SET, ActProofs, Actor, Doubt, KeyTable, Kin, OwnerGrant, SettingActPayload, SettingFold, SettingHanded, SettingPart, SettingPlace, SlotId, SlotRead, SlotStanding, SlotWrite};
use std::collections::{BTreeMap, BTreeSet};

const P: Purpose = Purpose::new("test.crypto_policy");
const X25519: AlgorithmId = AlgorithmId::X25519;
const ML_KEM: AlgorithmId = AlgorithmId::ML_KEM_1024;
const A: &[AlgorithmId] = &[X25519, ML_KEM];
const F: &[AlgorithmId] = &[X25519, ML_KEM, AlgorithmId::FRODO_KEM_1344_AES];
const H: &[AlgorithmId] = &[X25519, ML_KEM, AlgorithmId::HQC_5];
const KEPT: usize = 0;

fn id(name: &str) -> Id {
    Id::of(P, &[name.as_bytes()])
}

fn two() -> Rule {
    Rule::default_of_the_build()
}

fn three() -> Rule {
    Rule::new(vec![Line::at_least(1, PartKind::Classical), Line::at_least(2, PartKind::PostQuantum).from_different(2, Level::Families)], &rule::catalogue_facts()).unwrap()
}

type Points<'a> = &'a [(&'a [AlgorithmId], u64, u64)];

fn class(rule: Rule, written: &[AlgorithmId], read: Points, leaving: Points) -> ClassPolicy {
    let spans = |points: Points| points.iter().map(|(list, from, to)| Span { list: list.to_vec(), from: *from, to: *to }).collect();
    ClassPolicy { rule, written: written.to_vec(), read: spans(read), leaving: spans(leaving) }
}

fn policy(revision: u64, kept: ClassPolicy, others: ClassPolicy) -> Policy {
    Policy { revision, classes: [kept, others.clone(), others], ..Policy::default_of_the_build() }
}

fn aes_policy(read: Vec<SuiteId>) -> Policy {
    Policy {
        payload_cipher: PayloadCipher { written: SuiteId::AES256GCM_V1, read },
        ..Policy::default_of_the_build().next_revision()
    }
}

fn rewrap_window() -> Policy {
    let mut window = Policy::default_of_the_build().next_revision();
    window.classes[1..].fill(class(two(), A, &[(A, 2, 2)], &[(A, 1, 1)]));
    window
}

fn end_rewrap(window: &Policy) -> Policy {
    let after = |from: u64| class(two(), A, &[(A, from, 3)], &[]);
    Policy {
        classes: [after(1), after(2), after(2)],
        closes: Some(Close::Anyway),
        ..window.next_revision()
    }
}

fn window() -> Policy {
    policy(2, class(three(), F, &[(F, 2, 2)], &[(A, 1, 1)]), class(two(), A, &[(A, 1, 2)], &[]))
}

fn closed() -> Policy {
    Policy { closes: Some(Close::Anyway), ..policy(3, class(three(), F, &[(F, 2, 3)], &[]), class(two(), A, &[(A, 1, 3)], &[])) }
}

fn keys() -> KeyTable {
    KeyTable::build_with([(KEY_OWNER, key())], supplied_rules()).expect("the policy's declaration holds together with Secret's rule")
}

struct Act {
    name: &'static str,
    parts: ActParts,
    by_owner: bool,
}

fn act(name: &'static str, value: &Value, seen: &[&str], by_owner: bool) -> Act {
    let write = SlotWrite::set(KEY_CRYPTO_POLICY, SettingPlace::Vault, value, seen.iter().map(|seen| id(seen)).collect());
    let parts = ActParts { id: id(name), vault: None, kind: ACT_SET, signer: id("the signer's key"), seq: 1, parents: Vec::new(), at: Moment(1), payload: SettingActPayload { writes: vec![write] }.encode() };
    Act { name, parts, by_owner }
}

fn machine(acts: &[&Act]) -> SettingPart {
    let (keys, none_before, no_rows) = (keys(), BTreeSet::new(), BTreeMap::new());
    let proofs = ActProofs { decider: Some(Actor::Person(id("owner"))), power_live: true, doubt: Doubt::None, kin: Kin::default() };
    let names_the_key = [OwnerGrant { grant: id("grant for the policy"), keys: vec![KEY_CRYPTO_POLICY] }];
    let mut part = SettingPart::new();
    for act in acts {
        let handed = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: act.by_owner, owner_grants: &names_the_key, ancestors: &none_before, rows: &no_rows, rootings_batch: false };
        SettingFold.fold_act(&mut part, &act.parts, &handed).expect("the fold holds the act");
    }
    part
}

fn slot() -> SlotId {
    SlotId { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault }
}

fn read(part: &SettingPart) -> (SlotRead, SlotStanding) {
    part.read(&slot(), &keys(), &SlotRead::Value(Policy::default_of_the_build().to_value())).expect("the policy is a key of the table")
}

fn settled(policy: &Policy) -> (SlotRead, SlotStanding) {
    (SlotRead::Value(policy.to_value()), SlotStanding::Settled)
}

fn policy_read(part: &SettingPart) -> PolicyRead {
    let (read, standing) = read(part);
    let standing = match standing {
        SlotStanding::Empty => PolicyStanding::Empty,
        SlotStanding::Settled => PolicyStanding::Settled,
        SlotStanding::Pending => PolicyStanding::Pending,
        SlotStanding::Held => PolicyStanding::Held,
        SlotStanding::Conflict => PolicyStanding::Conflict,
        SlotStanding::Unreadable => PolicyStanding::Unreadable,
    };
    let value = if let SlotRead::Value(value) = read { value } else { Value::Absent };
    PolicyRead { value, standing, restored_copy: false, heads: Vec::new() }
}

struct Chain {
    acts: Vec<Act>,
    head: Policy,
}

impl Chain {
    fn new() -> Chain {
        Chain { acts: Vec::new(), head: Policy::default_of_the_build() }
    }

    fn seen(&self) -> Vec<&'static str> {
        self.acts.last().map(|act| act.name).into_iter().collect()
    }

    fn heard(&self) -> Vec<&Act> {
        self.acts.iter().collect()
    }

    fn then(mut self, name: &'static str, policy: Policy) -> Chain {
        self.acts.push(act(name, &policy.to_value(), &self.seen(), true));
        assert_eq!(read(&machine(&self.heard())), settled(&policy), "{name} counts");
        self.head = policy;
        self
    }

    fn word(&self, attempt: &Value, by_owner: bool) -> Option<Name> {
        let signer = if by_owner { ChangeSigner::Owner } else { ChangeSigner::UnderGrant };
        machine(&self.heard()).check_next(&slot(), &keys(), Some(attempt), signer).err().map(|refusal| refusal.word)
    }

    // A refused act must leave both the current policy and a concurrent owner write unchanged.
    fn refuses(&self, attempt: &Policy, by_owner: bool, word: Name) {
        let value = attempt.to_value();
        assert_eq!(self.word(&value, by_owner), Some(word.clone()), "{word}");
        let (attempt, follows) = (act("attempt", &value, &self.seen(), by_owner), self.head.next_revision());
        let owners = act("the owner's next", &follows.to_value(), &self.seen(), true);
        let (mut first, mut second) = (self.heard(), self.heard());
        first.extend([&attempt, &owners]);
        second.extend([&owners, &attempt]);
        let (one, other) = (machine(&first), machine(&second));
        assert_eq!(one, other, "{word}: two machines, two orders, one part");
        assert_eq!(read(&one), settled(&follows), "{word}");
        let mut alone = self.heard();
        alone.push(&attempt);
        assert_eq!(read(&machine(&alone)), read(&machine(&self.heard())), "{word}: heard alone, the refused act changes nothing");
    }

    fn counts(&self, attempt: &Policy, by_owner: bool) {
        assert_eq!(self.word(&attempt.to_value(), by_owner), None);
        let attempt_act = act("attempt", &attempt.to_value(), &self.seen(), by_owner);
        let mut heard = self.heard();
        heard.push(&attempt_act);
        assert_eq!(read(&machine(&heard)), settled(attempt));
    }
}

#[test]
fn revision_1_is_todays_policy_in_every_class_and_the_key_is_declared_as_one_risky_setting_of_the_vault() {
    let (default, catalogue) = (Policy::default_of_the_build(), rule::catalogue_facts());
    assert_eq!(default.revision, 1);
    for class in CapsuleClass::ALL {
        let held = default.class(class);
        assert_eq!((held.written.as_slice(), &held.rule), (A, &two()), "{}", class.name());
        assert_eq!((held.read.as_slice(), held.leaving.as_slice()), (&[Span { list: A.to_vec(), from: 1, to: 1 }][..], &[][..]));
    }
    assert_eq!(exchange_of(A), Some(SuiteId(0x0101)), "today's two parts are written as today's exchange");
    assert_eq!((default.payload_cipher.written, default.signed_as), (SuiteId(0x0001), 1));
    assert!(default.counted_as_nothing.is_empty() && default.withdrawn.is_empty() && default.stands_alone(&catalogue).is_ok());
    assert_eq!(Policy::read(&default.to_value(), &catalogue), Ok(default.clone()), "the record reads back as itself");
    for drill in [window(), closed()] {
        assert_eq!(Policy::read(&Policy::read(&drill.to_value(), &catalogue).unwrap().to_value(), &catalogue).unwrap().to_value(), drill.to_value());
    }

    let decl = key();
    assert_eq!((decl.name.as_str(), decl.set_by, decl.sync, decl.restore), ("vault.crypto_policy", SetBy::Risky, Sync::Vault, Restore::Live));
    assert_eq!((decl.places.as_slice(), decl.rule, decl.value_type), (&[PlaceKind::Vault][..], CompareRule::OrderedNeverMerged, ValueType::Map));
    assert_eq!((decl.absent, &decl.strictest, &decl.default), (Some(AbsentEnd::Strictest), &Value::Absent, &default.to_value()));
    assert_eq!((decl.supplied_rule, decl.on_change.waits_cleared), (Some(POLICY_RULE), vec![WAIT_SEAL_FOR_POLICY]));
    assert_eq!(read(&SettingPart::new()), (SlotRead::Value(default.to_value()), SlotStanding::Empty), "Setting's table takes the key with Secret's rule");
    assert!(KeyTable::build([(Name::new("core"), key())]).is_err(), "and refuses it where the rule is not handed in");

    // The order of two whole policies: a stricter rule in one class, or one more algorithm counted as nothing, is no wider.
    let counted = Policy { counted_as_nothing: vec![ML_KEM], ..default.clone() };
    for stricter in [window().to_value(), counted.to_value(), Value::Text("no policy".into())] {
        assert!(no_wider(&stricter, &default.to_value()) && !no_wider(&default.to_value(), &stricter));
    }
    let same = default.next_revision().to_value();
    let first = default.to_value();
    assert!(no_wider(&first, &same) && no_wider(&same, &first));
}

#[test]
fn the_recipients_role_decides_the_class_and_a_declaration_only_raises_to_kept_for_years() {
    assert_eq!(CapsuleClass::ALL.len(), 3);
    for by_role in CapsuleClass::ALL {
        assert_eq!(class_of(by_role, None), by_role);
        assert_eq!(class_of(by_role, Some(CapsuleClass::KeptForYears)), CapsuleClass::KeptForYears);
        for lower in [CapsuleClass::BetweenYourMachines, CapsuleClass::ToSomeoneElse] {
            assert_eq!(class_of(by_role, Some(lower)), by_role, "a declaration never lowers a capsule and never moves it sideways");
        }
    }
}

const T: Purpose = Purpose::new("test.sealed_for_a_machine");

fn stamped(sealed: &crate::Envelope) -> (SuiteId, Option<SuiteId>, u64) {
    let part = leaf_crypto::Envelope::parse(&sealed.as_bytes()[1 + 16 + 4..]).unwrap();
    (part.header().suite, part.header().wrap_params.exchange(), part.header().epoch)
}

#[test]
fn a_seal_to_a_public_key_is_written_under_the_policy_read_for_it_and_stamps_its_revision() {
    let mut ks = Keystore::in_memory();
    let to = ks.receiving_key().unwrap();
    let today = seal_for_machine(&PolicyRead::never_changed(), &to, T, b"thing", b"plain").unwrap().sealed().unwrap().into_parts().0;
    assert_eq!(stamped(&today), (SuiteId(0x0001), Some(SuiteId(0x0101)), 1), "revision 1: no stored byte differs from before the policy");
    assert_eq!(ks.open_sealed_for_this_machine(&PolicyRead::never_changed(), T, b"thing", &today).unwrap(), b"plain");

    let second = Chain::new().then("second", Policy::default_of_the_build().next_revision());
    let read = policy_read(&machine(&second.heard()));
    assert_eq!(read.standing, PolicyStanding::Settled);
    let years = Some(CapsuleClass::KeptForYears);
    let sealed = seal_for(&read, &CapsuleContext::between_machines(Protects::Payload), &to, T, b"thing", b"plain").unwrap().sealed().unwrap().into_parts().0;
    assert_eq!(stamped(&sealed), (SuiteId(0x0001), Some(SuiteId(0x0101)), 2), "the revision is the object epoch");
    assert_eq!(ks.open_sealed_for_this_machine(&read, T, b"thing", &sealed).unwrap(), b"plain");
    // A capsule of another class than its purpose's is not written in the form that carries no class.
    for (by_role, declared) in [(CapsuleClass::BetweenYourMachines, years), (CapsuleClass::KeptForYears, years), (CapsuleClass::ToSomeoneElse, years)] {
        assert_eq!(seal_for(&read, &CapsuleContext { by_role, declared, protects: Protects::Payload, key_records: None, expected_slot: None }, &to, T, b"thing", b"plain").unwrap(), Sealing::Waits(WaitsFor::NotBuilt), "{by_role:?}");
    }
}

#[test]
fn a_seal_waits_and_seals_nothing_unless_the_policy_is_settled_or_never_changed() {
    let to = Keystore::in_memory().receiving_key().unwrap();
    let default = Policy::default_of_the_build().to_value();
    let at = |standing| PolicyRead { value: default.clone(), standing, restored_copy: false, heads: Vec::new() };
    let with = |value: Value| PolicyRead { value, standing: PolicyStanding::Settled, restored_copy: false, heads: Vec::new() };
    let later_grammar = || {
        let mut map = default.as_map().unwrap().clone();
        map.insert("grammar".to_string(), Value::Int(2));
        Value::Map(map)
    };
    let fails_its_rule = Policy { counted_as_nothing: vec![ML_KEM], ..Policy::default_of_the_build() };
    // A payload cipher this build's own open of a capsule does not read: sealing under it would write what cannot be opened.
    let other_cipher = aes_policy(vec![SuiteId::XCHACHA20POLY1305_V1, SuiteId::AES256GCM_V1]);
    let changed = with(Policy::default_of_the_build().next_revision().to_value());
    let waits = [
        (at(PolicyStanding::Pending), WaitsFor::Pending),
        (at(PolicyStanding::Held), WaitsFor::Held),
        (at(PolicyStanding::Conflict), WaitsFor::Conflict),
        (at(PolicyStanding::Unreadable), WaitsFor::Unreadable),
        (PolicyRead { restored_copy: true, ..PolicyRead::never_changed() }, WaitsFor::TheLiveVault),
        (PolicyRead { restored_copy: true, ..at(PolicyStanding::Settled) }, WaitsFor::TheLiveVault),
        (PolicyRead { standing: PolicyStanding::Empty, ..changed }, WaitsFor::Unreadable),
        (with(Value::Absent), WaitsFor::Unreadable),
        (with(later_grammar()), WaitsFor::Unreadable),
        (with(fails_its_rule.to_value()), WaitsFor::Unreadable),
        (with(window().to_value()), WaitsFor::NotBuilt),
        (with(other_cipher.to_value()), WaitsFor::NotBuilt),
    ];
    for (read, why) in waits {
        let kept = CapsuleClass::KeptForYears;
        let context = CapsuleContext {
            by_role: kept,
            declared: Some(kept),
            ..CapsuleContext::between_machines(Protects::Payload)
        };
        let sealing = seal_for(&read, &context, &to, T, b"thing", b"plain").unwrap();
        assert_eq!(sealing, Sealing::Waits(why), "{why:?}");
        let refusal = sealing.sealed().unwrap_err();
        assert!(refusal.word == words::SEAL_WAITS_FOR_POLICY && refusal.why.contains("vault.crypto_policy"), "a caller that cannot wait is told the key");
    }
    // The window is open in "kept for years" only: between machines today's list is still written, at epoch 2.
    assert!(matches!(seal_for_machine(&with(window().to_value()), &to, T, b"thing", b"plain").unwrap(), Sealing::Sealed(_)));
    // Every entry of Secret that seals to a public key goes through the one read.
    let conflict = at(PolicyStanding::Conflict);
    let (key, pad) = (world_key::WorldKey::fresh(), world_key::WorldKeyPad::fresh());
    let binding = world_key::WorldKeyBinding { vault: id("vault"), world: id("world"), generation: 1, owner: id("owner"), policy_revision: id("revision"), commitment: key.commitment() };
    assert_eq!(world_key::seal_world_key(&conflict, &to, &binding, &key, &pad).unwrap(), Sealing::Waits(WaitsFor::Conflict));
    let value = crate::SecretValue::from_text("stand-in-token-0001");
    assert_eq!(crate::custody::seal_value_for_custody(&conflict, &to, &value, b"request").unwrap(), Sealing::Waits(WaitsFor::Conflict));
    assert!(matches!(crate::custody::seal_value_for_custody(&PolicyRead::never_changed(), &to, &value, b"request").unwrap(), Sealing::Sealed(_)), "the value is still the caller's after the wait");
}

#[test]
fn condition_1_an_act_is_one_revision_higher_and_only_the_owner_ends_a_fork() {
    let (default, start) = (Policy::default_of_the_build(), Chain::new());
    start.refuses(&Policy { marks_seen: 4, ..default.clone() }, true, words::POLICY_NOT_NEXT);
    start.refuses(&default.next_revision().next_revision(), false, words::POLICY_NOT_NEXT);
    let second = Chain::new().then("second", default.next_revision());
    second.refuses(&Policy { marks_seen: 4, ..default.next_revision() }, true, words::POLICY_NOT_NEXT);
    second.refuses(&default.next_revision().next_revision().next_revision(), true, words::POLICY_NOT_NEXT);
    assert_eq!(second.word(&Value::Absent, true), Some(words::POLICY_UNREADABLE), "the policy is never written as absent");
    assert!(machine(&second.heard()).check_next(&slot(), &keys(), None, ChangeSigner::Owner).is_err(), "and never cleared: revision 1 would return");

    // A fork: two acts that differ and saw the same act before.
    let marked = Policy { marks_seen: 9, ..default.next_revision() };
    let one = act("one", &window().to_value(), &[], true);
    let other = act("other", &marked.to_value(), &[], true);
    let to = Keystore::in_memory().receiving_key().unwrap();
    for heard in [[&one, &other], [&other, &one]] {
        let forked = machine(&heard);
        assert_eq!(read(&forked).1, SlotStanding::Conflict);
        assert_eq!(seal_for_machine(&policy_read(&forked), &to, T, b"thing", b"plain").unwrap(), Sealing::Waits(WaitsFor::Conflict));
    }
    // The act that ends it states the whole policy at revision 3 and keeps the window's head: the point F@2 of
    // that head is covered, and A@2, sealed between machines under either head, as well.
    let ends = policy(3, class(three(), F, &[(F, 2, 3)], &[(A, 1, 2)]), class(two(), A, &[(A, 1, 3)], &[]));
    let seen = ["one", "other"];
    let (by_owner, under_grant, not_higher) = (act("ends", &ends.to_value(), &seen, true), act("grant ends", &ends.to_value(), &seen, false), act("not higher", &Policy { revision: 2, ..window() }.to_value(), &seen, true));
    for heard in [[&one, &other], [&other, &one]] {
        assert_eq!(read(&machine(&[heard[0], heard[1], &under_grant])).1, SlotStanding::Conflict, "an act under a Grant ends no fork");
        assert_eq!(read(&machine(&[heard[0], heard[1], &not_higher])).1, SlotStanding::Conflict, "nor an act that is not one higher than the higher head");
        assert_eq!(read(&machine(&[heard[0], heard[1], &under_grant, &by_owner])), settled(&ends));
    }
}

#[test]
fn an_act_that_asks_for_a_signature_format_this_build_cannot_make_has_no_effect() {
    let made = crate::SIGNATURE_FORMAT;
    for chain in [Chain::new(), Chain::new().then("a window opens", window())] {
        let asks = Policy { signed_as: made + 1, ..chain.head.next_revision() };
        chain.refuses(&asks, true, words::POLICY_SIGNATURE_FORMAT_NOT_MADE);
        // Under a Grant the line is not changed at all: condition 8 speaks first.
        chain.refuses(&asks, false, words::POLICY_GRANT_ONLY_TIGHTENS);
        chain.counts(&Policy { signed_as: made, ..asks }, true);
    }
    let asks = Policy { signed_as: made + 1, ..Policy::default_of_the_build().next_revision() };
    let refusal = check(&[], Some(&asks.to_value()), ChangeSigner::Owner).unwrap_err();
    assert!(refusal.why.contains(&format!("this build makes format {made}")), "{}", refusal.why);
}

#[test]
fn condition_7_an_algorithm_is_lifted_only_by_an_act_of_the_owner_alone_that_changes_nothing_else() {
    let moved = class(two(), H, &[(H, 2, 2)], &[(A, 1, 1)]);
    let counted = Policy { counted_as_nothing: vec![ML_KEM], ..policy(2, moved.clone(), moved) };
    let chain = Chain::new().then("ML-KEM counted as nothing", counted.clone());
    let lift = Policy { counted_as_nothing: Vec::new(), ..counted.next_revision() };
    chain.refuses(&lift, false, words::POLICY_LIFT_NOT_THE_OWNERS_ALONE);
    let mut and_more = lift.clone();
    and_more.classes[KEPT] = class(two(), A, &[(H, 2, 2), (A, 3, 3)], &[(A, 1, 1)]);
    chain.refuses(&and_more, true, words::POLICY_LIFT_NOT_THE_OWNERS_ALONE);
    chain.refuses(&Policy { withdrawn: vec![AlgorithmId::FRODO_KEM_1344_AES], ..lift.clone() }, true, words::POLICY_LIFT_NOT_THE_OWNERS_ALONE);
    chain.counts(&lift, true);
    let later = chain.then("a later revision", counted.next_revision());
    let delayed = Policy { counted_as_nothing: Vec::new(), ..later.head.next_revision() };
    later.refuses(&delayed, false, words::POLICY_LIFT_NOT_THE_OWNERS_ALONE);
    // "Withdrawn" is lifted the same way.
    let withdrawn = Policy { withdrawn: vec![AlgorithmId::HQC_5], ..Policy::default_of_the_build().next_revision() };
    let chain = Chain::new().then("HQC withdrawn", withdrawn.clone());
    let restore = Policy { withdrawn: Vec::new(), ..withdrawn.next_revision() };
    chain.refuses(&restore, false, words::POLICY_LIFT_NOT_THE_OWNERS_ALONE);
    chain.counts(&restore, true);
}

#[test]
fn condition_8_an_act_under_a_grant_only_tightens() {
    let (default, start) = (Policy::default_of_the_build(), Chain::new());
    let others = default.next_revision().classes[1].clone();
    let one_classical = Rule::new(vec![Line::at_least(1, PartKind::Classical)], &rule::catalogue_facts()).unwrap();
    let looser_rule = policy(2, class(one_classical, A, &[(A, 1, 2)], &[]), others.clone());
    let other_cipher = aes_policy(vec![SuiteId::XCHACHA20POLY1305_V1, SuiteId::AES256GCM_V1]);
    let attempts = [looser_rule, other_cipher, Policy { withdrawn: vec![AlgorithmId::HQC_5], ..default.next_revision() }];
    for attempt in &attempts {
        start.refuses(attempt, false, words::POLICY_GRANT_ONLY_TIGHTENS);
        start.counts(attempt, true);
    }
    // The signature line: no act under a Grant changes it. The Owner's own act that raises it counts in a build
    // that makes the format it asks for, which this build does not.
    let signature_line = Policy { signed_as: 2, ..default.next_revision() };
    start.refuses(&signature_line, false, words::POLICY_GRANT_ONLY_TIGHTENS);
    start.refuses(&signature_line, true, words::POLICY_SIGNATURE_FORMAT_NOT_MADE);
    // The rule stays and a part leaves a written list: FrodoKEM was written, and today's list is written again.
    let with_frodo = policy(2, class(two(), F, &[(A, 1, 1), (F, 2, 2)], &[]), others);
    let chain = Chain::new().then("FrodoKEM written", with_frodo.clone());
    let kept = class(two(), A, &[(A, 1, 1), (F, 2, 2), (A, 3, 3)], &[]);
    let part_removed = policy(3, kept, with_frodo.next_revision().classes[1].clone());
    chain.refuses(&part_removed, false, words::POLICY_GRANT_ONLY_TIGHTENS);
    chain.counts(&part_removed, true);
    // A close under a Grant: the acknowledgements it would rest on are not handed to the check.
    let open = Chain::new().then("window", window());
    open.refuses(&closed(), false, words::POLICY_GRANT_ONLY_TIGHTENS);
    open.refuses(&Policy { closes: Some(Close::Anyway), ..closed() }, false, words::POLICY_GRANT_ONLY_TIGHTENS);
    // What a Grant may do: a stricter rule with a part added (the window opens), one more algorithm counted as nothing.
    start.counts(&window(), false);
    let moved = class(two(), H, &[(H, 2, 2)], &[(A, 1, 1)]);
    start.counts(&Policy { counted_as_nothing: vec![ML_KEM], ..policy(2, moved.clone(), moved) }, false);
}

#[test]
fn the_first_act_is_judged_against_revision_1_and_a_later_grammar_stops_the_seal() {
    let (default, start) = (Policy::default_of_the_build(), Chain::new());
    assert_eq!(check(&[], Some(&default.to_value()), ChangeSigner::UnderGrant).map_err(|refusal| refusal.word), Ok(()), "revision 1 stated again changes nothing");
    let stood_later = policy(5, class(three(), F, &[(F, 2, 5)], &[]), class(two(), A, &[(A, 1, 5)], &[]));
    start.refuses(&stood_later, false, words::POLICY_NOT_NEXT);
    start.refuses(&stood_later, true, words::POLICY_NOT_NEXT);
    assert_eq!(start.word(&Policy { counted_as_nothing: vec![ML_KEM], ..stood_later }.to_value(), true), Some(words::POLICY_LIST_FAILS), "it still stands by itself");

    let later = act("later grammar", &of_a_later_grammar(2), &[], true);
    let part = machine(&[&later]);
    assert_eq!(read(&part).1, SlotStanding::Settled);
    let to = Keystore::in_memory().receiving_key().unwrap();
    assert_eq!(seal_for_machine(&policy_read(&part), &to, T, b"thing", b"plain").unwrap(), Sealing::Waits(WaitsFor::Unreadable));
    let with = |entry: &str, inner: &str, to: Value| edited(entry, Some(inner), Some(to));
    let mut kept = default.next_revision().classes[KEPT].to_value().as_map().unwrap().clone();
    kept.insert("written".to_string(), Value::List(vec![Value::Int(0x0301), Value::Int(0x0302), Value::Int(0x03f0)]));
    let unknown = [with("classes", "kept-for-years", Value::Map(kept)), with("payload_cipher", "written", Value::Int(0x0009))];
    for malformed in unknown.into_iter().chain([Value::Text("policy".into()), with("payload_cipher", "written", Value::Text("xchacha".into())), with("classes", "a-fourth-class", Value::Bool(true))]) {
        assert_eq!((start.word(&malformed, true), start.word(&malformed, false)), (Some(words::POLICY_UNREADABLE), Some(words::POLICY_UNREADABLE)));
    }
    // Only the Owner's act follows a policy this build cannot read.
    let follows = default.next_revision().next_revision().to_value();
    assert_eq!(part.check_next(&slot(), &keys(), Some(&follows), ChangeSigner::UnderGrant).unwrap_err().word, words::POLICY_NOT_NEXT);
    assert!(part.check_next(&slot(), &keys(), Some(&follows), ChangeSigner::Owner).is_ok());
}

// Independent fixture for list form 0x0110.
fn hand_made_list_part(parts: &[AlgorithmId]) -> Vec<u8> {
    let sizes = |id| leaf_crypto::facts_of(id).unwrap().sizes.encapsulation;
    let mut part = b"ONEV".to_vec();
    part.extend_from_slice(&1u16.to_be_bytes());
    part.extend_from_slice(&SuiteId::XCHACHA20POLY1305_V1.0.to_be_bytes());
    part.push(leaf_crypto::WrapType::HybridCapsule as u8);
    part.extend_from_slice(&(leaf_crypto::Purpose::HomeHandoff as u16).to_be_bytes());
    part.extend_from_slice(&1u64.to_be_bytes());
    for name in [b"core-secret"; 3] {
        part.push(name.len() as u8);
        part.extend_from_slice(name);
    }
    part.push(1);
    part.extend_from_slice(&[0xa5; 32]);
    part.extend_from_slice(&SuiteId::KEM_PART_LIST_V1.0.to_be_bytes());
    part.extend_from_slice(&[CapsuleClass::BetweenYourMachines as u8, parts.len() as u8]);
    // The list's own extent: the bytes all its parts take (per part: id 2, key record reference 16, length 4, encapsulation).
    let extent: usize = parts.iter().map(|algorithm| 2 + 16 + 4 + sizes(*algorithm)).sum();
    part.extend_from_slice(&(extent as u32).to_be_bytes());
    for algorithm in parts {
        part.extend_from_slice(&algorithm.0.to_be_bytes());
        part.extend_from_slice(&[7; 16]);
        part.extend_from_slice(&(sizes(*algorithm) as u32).to_be_bytes());
        part.extend(std::iter::repeat_n(0x42, sizes(*algorithm)));
    }
    part.extend_from_slice(&[0x11; 24]);
    part.extend_from_slice(&(5u32 + 16).to_be_bytes());
    part.extend_from_slice(&[0x77; 5 + 16]);
    part
}

fn framed(part: &[u8]) -> Vec<u8> {
    [&[crate::ENVELOPE_FORMAT][..], &[9; 16], &(part.len() as u32).to_le_bytes(), part].concat()
}

#[test]
fn a_capsule_in_an_exchange_this_build_does_not_open_is_refused_at_the_reader_before_any_key_is_asked() {
    // Today's two parts as a LIST (`0x0110`).
    let part = hand_made_list_part(A);
    let parsed = leaf_crypto::Envelope::parse(&part).expect("the leaf reads the list form");
    assert_eq!(parsed.header().wrap_params.exchange(), Some(SuiteId(0x0110)));
    assert!(crate::Envelope::from_bytes(framed(&part)).is_none(), "no envelope is made of it");
    assert!(postcard::from_bytes::<crate::Envelope>(&postcard::to_allocvec(&framed(&part)).unwrap()).is_err(), "nor from a stored form");
    // The same framing around a capsule of today's exchange reads: the refusal is the exchange's.
    let to = Keystore::in_memory().receiving_key().unwrap();
    let today = seal_for_machine(&PolicyRead::never_changed(), &to, T, b"thing", b"plain").unwrap().sealed().unwrap().into_parts().0;
    assert!(crate::Envelope::from_bytes(framed(&today.as_bytes()[1 + 16 + 4..])).is_some());
}

#[test]
fn a_registration_under_leaving_alone_is_not_under_read_alone() {
    let to = Keystore::in_memory().receiving_key().unwrap();
    let window = rewrap_window();
    let open = policy_read(&machine(&Chain::new().then("window", window).heard()));
    let first = PolicyRead::never_changed();
    let sealed = |read: &PolicyRead| seal_for_machine(read, &to, T, b"thing", b"plain").unwrap().sealed().unwrap().into_parts();
    let ((at_1, of_1), (at_2, of_2)) = (sealed(&first), sealed(&open));
    assert_eq!((crate::capsule_id(&at_1), crate::capsule_id(&at_2)), (of_1.capsule, of_2.capsule));
    assert!(first.reads_under_read_alone(&of_1), "revision 1 reads its own point");
    assert_eq!(at_1.every_capsule_point(&|point| open.reads(CapsuleClass::BetweenYourMachines, point)), Some(true), "the leaving point still opens");
    assert!(!open.reads_under_read_alone(&of_1), "and is not under read alone: the window wraps it again");
    assert!(open.reads_under_read_alone(&of_2));
    assert!(!PolicyRead { value: Value::Absent, ..open }.reads_under_read_alone(&of_2));
}

#[test]
fn a_capsule_opens_only_at_a_point_the_policy_in_force_reads() {
    let mut ks = Keystore::in_memory();
    let to = ks.receiving_key().unwrap();
    // Between machines the Owner asks for the whole class to be wrapped again (the list stays), then closes.
    let window = rewrap_window();
    let closed = end_rewrap(&window);
    let open = Chain::new().then("window", window.clone());
    let shut = Chain::new().then("window", window).then("closed", closed);
    let (first, second, third) = (PolicyRead::never_changed(), policy_read(&machine(&open.heard())), policy_read(&machine(&shut.heard())));
    let seal = |read: &PolicyRead| seal_for_machine(read, &to, T, b"thing", b"plain").unwrap().sealed().unwrap().into_parts().0;
    let (at_1, at_2, at_3) = (seal(&first), seal(&second), seal(&third));
    assert_eq!([stamped(&at_1).2, stamped(&at_2).2, stamped(&at_3).2], [1, 2, 3]);
    let opens = |read: &PolicyRead, sealed: &crate::Envelope| ks.open_sealed_for_this_machine(read, T, b"thing", sealed).map_err(|refusal| refusal.word);
    let (plain, not_read) = (Ok(b"plain".to_vec()), Err(words::CAPSULE_POINT_NOT_READ));
    assert_eq!([opens(&first, &at_1), opens(&first, &at_2), opens(&first, &at_3)], [plain.clone(), not_read.clone(), not_read.clone()], "a machine still at revision 1");
    assert_eq!([opens(&second, &at_1), opens(&second, &at_2), opens(&second, &at_3)], [plain.clone(), plain.clone(), not_read.clone()], "the window is open: the leaving point still opens");
    assert_eq!([opens(&third, &at_1), opens(&third, &at_2), opens(&third, &at_3)], [not_read.clone(), plain.clone(), plain.clone()], "closed: the point that left stays out, the same list at a later epoch opens");
    // The standing stops the seal and not the open; a policy that cannot be read opens nothing.
    assert_eq!(opens(&PolicyRead { standing: PolicyStanding::Conflict, ..third.clone() }, &at_3), plain);
    assert_eq!(opens(&PolicyRead { restored_copy: true, ..third.clone() }, &at_3), plain);
    assert_eq!(opens(&PolicyRead { value: Value::Absent, ..third.clone() }, &at_3), not_read);
    // The refusal is the point's, before any key: a keystore with no receiving key answers the same.
    assert_eq!(Keystore::in_memory().open_sealed_for_this_machine(&third, T, b"thing", &at_1).unwrap_err().word, words::CAPSULE_POINT_NOT_READ);
    assert_eq!(Keystore::in_memory().open_sealed_for_this_machine(&third, T, b"thing", &at_3).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
    // What was sealed under a key of this machine is no capsule and has no point: it fails for its own reason.
    let under_a_key = crate::envelope::seal_with(&[7; 32], T, b"thing", b"plain");
    assert_eq!(opens(&PolicyRead { value: Value::Absent, ..third.clone() }, &under_a_key), Err(words::NOT_SEALED_FOR_THIS_MACHINE));
    // The other entries that open a capsule take the read too.
    let (key, pad) = (world_key::WorldKey::fresh(), world_key::WorldKeyPad::fresh());
    let binding = world_key::WorldKeyBinding { vault: id("vault"), world: id("world"), generation: 1, owner: id("owner"), policy_revision: id("revision"), commitment: key.commitment() };
    let wrap = world_key::seal_world_key(&first, &to, &binding, &key, &pad).unwrap().sealed().unwrap().into_parts().0;
    assert_eq!(ks.open_world_key(&third, &binding, &wrap, &pad).unwrap_err().word, words::CAPSULE_POINT_NOT_READ);
    assert!(ks.open_world_key(&second, &binding, &wrap, &pad).is_ok());
    let travelling = crate::custody::seal_value_for_custody(&first, &to, &crate::SecretValue::from_text("stand-in-token-0001"), b"request").unwrap().sealed().unwrap().into_parts().0;
    assert_eq!(crate::custody::deposit_travelled(&mut ks, &third, &travelling, b"request", None).unwrap_err().word, words::CAPSULE_POINT_NOT_READ);
    assert!(crate::custody::deposit_travelled(&mut ks, &first, &travelling, b"request", None).is_ok());
}

// Start at the next revision. None removes the field.
fn edited(entry: &str, inner: Option<&str>, to: Option<Value>) -> Value {
    let mut map = Policy::default_of_the_build().next_revision().to_value().as_map().unwrap().clone();
    let set = |map: &mut BTreeMap<String, Value>, entry: &str, to: Option<Value>| match to {
        Some(to) => map.insert(entry.to_string(), to),
        None => map.remove(entry),
    };
    let to = match inner {
        Some(inner) => {
            let mut held = map[entry].as_map().unwrap().clone();
            set(&mut held, inner, to);
            Some(Value::Map(held))
        }
        None => to,
    };
    set(&mut map, entry, to);
    Value::Map(map)
}

fn of_a_later_grammar(revision: i64) -> Value {
    let mut map = edited("grammar", None, Some(Value::Int(2))).as_map().unwrap().clone();
    map.insert("revision".to_string(), Value::Int(revision));
    map.insert("a_word_of_the_later_grammar".to_string(), Value::Bool(true));
    Value::Map(map)
}

#[test]
fn a_value_counts_unread_only_in_a_higher_grammar_at_the_next_revision_with_its_signature_line() {
    let start = Chain::new();
    let later = of_a_later_grammar(2);
    assert_eq!((start.word(&later, true), start.word(&later, false)), (None, None), "a later build's act counts, whoever signed it");
    let to = Keystore::in_memory().receiving_key().unwrap();
    let part = machine(&[&act("a later build's", &later, &[], false)]);
    assert_eq!(seal_for_machine(&policy_read(&part), &to, T, b"thing", b"plain").unwrap(), Sealing::Waits(WaitsFor::Unreadable), "and this build stops sealing");
    let mut kept = Policy::default_of_the_build().next_revision().classes[KEPT].to_value().as_map().unwrap().clone();
    kept.insert("written".to_string(), Value::List(vec![Value::Int(0x0301), Value::Int(0x0302), Value::Int(0x03f0)]));
    let no = |entry: &str, of: &Value| {
        let mut map = of.as_map().unwrap().clone();
        map.remove(entry);
        Value::Map(map)
    };
    let malformed = [
        ("nothing but a grammar of zero", Value::Map([("grammar".to_string(), Value::Int(0))].into())),
        ("a lower grammar", edited("grammar", None, Some(Value::Int(0)))),
        ("this grammar with an unknown cipher", edited("payload_cipher", Some("written"), Some(Value::Int(0x0009)))),
        ("this grammar with an unknown cipher and no revision", no("revision", &edited("payload_cipher", Some("written"), Some(Value::Int(0x0009))))),
        ("this grammar with an unknown algorithm", edited("classes", Some("kept-for-years"), Some(Value::Map(kept)))),
        ("a higher grammar with no revision", no("revision", &later)),
        ("a higher grammar at the revision in force", of_a_later_grammar(1)),
        ("a higher grammar three revisions on", of_a_later_grammar(4)),
        ("a higher grammar with no signature line", no("signed_as", &later)),
    ];
    for (what, value) in &malformed {
        for by_owner in [true, false] {
            assert!(start.word(value, by_owner).is_some(), "{what}, by the Owner: {by_owner}");
            let heard = machine(&[&act("malformed", value, &[], by_owner)]);
            assert_eq!(read(&heard), read(&machine(&[])), "{what}: the policy in force is as it was");
        }
    }
}

#[test]
fn a_rule_of_an_unknown_grammar_inside_a_policy_of_this_grammar_is_malformed_and_counts_for_no_signer() {
    let start = Chain::new();
    let mut rule = Rule::default_of_the_build().to_value().as_map().unwrap().clone();
    rule.insert("grammar".to_string(), Value::Int(2));
    let mut kept = Policy::default_of_the_build().next_revision().classes[KEPT].to_value().as_map().unwrap().clone();
    kept.insert("rule".to_string(), Value::Map(rule));
    let nested = edited("classes", Some("kept-for-years"), Some(Value::Map(kept)));
    for by_owner in [true, false] {
        assert_eq!(start.word(&nested, by_owner), Some(words::POLICY_UNREADABLE), "by the Owner: {by_owner}");
        let heard = machine(&[&act("a nested rule of a later grammar", &nested, &[], by_owner)]);
        assert_eq!(read(&heard), read(&machine(&[])), "the policy in force is as it was");
    }
}

fn algorithms(stored: &[Value], most: usize, what: &str, catalogue: &[AlgorithmFacts]) -> Result<Vec<AlgorithmId>, Unreadable> {
    checked_algorithms(stored, most, what, catalogue).map(|()| collected(stored))
}

#[test]
fn a_policys_list_is_checked_on_the_borrowed_values_before_it_is_collected() {
    let stored = |ids: &[i64]| ids.iter().map(|id| Value::Int(*id)).collect::<Vec<Value>>();
    let catalogue = rule::catalogue_facts();
    let looked_at = std::cell::RefCell::new(Vec::new());
    let each = |id: u16| {
        looked_at.borrow_mut().push(id);
        Ok(())
    };
    let checked: Result<(), Unreadable> = checked_ids(&stored(&[0x0301, 0x0302]), 4, "a list", &each);
    assert!(checked.is_ok() && *looked_at.borrow() == [0x0301, 0x0302]);
    for (what, ids, seen) in [("an id twice", &[0x0301, 0x0301, 0x0302][..], &[0x0301][..]), ("a falling pair", &[0x0302, 0x0301, 0x0303], &[0x0302]), ("an id of three bytes", &[0x0301, 0x10000, 0x0302], &[0x0301]), ("more than there can be", &[1, 2, 3, 4, 5], &[])] {
        looked_at.borrow_mut().clear();
        assert!(matches!(checked_ids(&stored(ids), 4, "a list", &each), Err(Unreadable::Shape(_))), "{what}");
        assert_eq!(*looked_at.borrow(), seen, "{what}: nothing past the fault is looked at");
    }
    // A list of algorithms: an id of no row is refused by the same walk, as the algorithm it names.
    assert_eq!(algorithms(&stored(&[0x0301, 0x0302]), 4, "a list", &catalogue), Ok(vec![X25519, ML_KEM]));
    assert_eq!(algorithms(&stored(&[0x0301, 0x03fe, 0x0302]), 4, "a list", &catalogue), Err(Unreadable::UnknownAlgorithm(AlgorithmId(0x03fe))));
}

#[test]
fn a_policy_whose_list_is_longer_than_it_can_be_or_names_no_row_of_the_catalogue_does_not_read() {
    let catalogue = rule::catalogue_facts();
    let ids = |ids: &[i64]| Some(Value::List(ids.iter().map(|id| Value::Int(*id)).collect()));
    let many: Vec<i64> = (1..=4096).collect();
    assert!(Policy::read(&edited("counted_as_nothing", None, ids(&[0x0304])), &catalogue).is_ok(), "a row of the catalogue");
    for (entry, inner, to) in [("counted_as_nothing", None, ids(&many)), ("withdrawn", None, ids(&many)), ("payload_cipher", Some("read"), ids(&many)), ("counted_as_nothing", None, ids(&[0x03f0])), ("withdrawn", None, ids(&[0x0304, 0x03f0]))] {
        assert!(Policy::read(&edited(entry, inner, to), &catalogue).is_err(), "{entry}");
    }
}

#[test]
fn an_algorithm_named_twice_in_a_stored_list_keeps_its_own_variant() {
    let catalogue = rule::catalogue_facts();
    let stored = |ids: &[i64]| ids.iter().map(|id| Value::Int(*id)).collect::<Vec<Value>>();
    for twice in [&[0x0301, 0x0301][..], &[0x0301, 0x0302, 0x0301]] {
        assert_eq!(algorithms(&stored(twice), 4, "a list", &catalogue), Err(Unreadable::RepeatedAlgorithm(X25519)));
        let ids: Vec<AlgorithmId> = twice.iter().map(|id| AlgorithmId(*id as u16)).collect();
        assert_eq!(rule::check_list(&ids, &catalogue), Err(Unreadable::RepeatedAlgorithm(X25519)), "as a list handed to a rule");
    }
    assert!(matches!(algorithms(&stored(&[0x0302, 0x0301]), 4, "a list", &catalogue), Err(Unreadable::Shape(_))));
    // ONE priority of faults, the one of a list handed to a rule (second reading of the mend, LOW on
    // `policy.rs:208`): an id of no row of the catalogue is that fault also where it stands below the id before it.
    assert_eq!(algorithms(&stored(&[0x0302, 0x0001]), 4, "a list", &catalogue), Err(Unreadable::UnknownAlgorithm(AlgorithmId(0x0001))));
    assert_eq!(crate::rule::check_list(&[AlgorithmId(0x0302), AlgorithmId(0x0001)], &catalogue), Err(Unreadable::UnknownAlgorithm(AlgorithmId(0x0001))));
}

#[test]
fn the_ciphers_and_the_spans_of_a_policy_are_judged_through_before_anything_is_collected() {
    let catalogue = rule::catalogue_facts();
    let ciphers = |ids: &[i64]| edited("payload_cipher", Some("read"), Some(Value::List(ids.iter().map(|id| Value::Int(*id)).collect())));
    assert_eq!(Policy::read(&ciphers(&[0x7777, -1]), &catalogue).unwrap_err(), Unreadable::UnknownCipher(0x7777), "the first fault ends the walk");
    assert!(matches!(Policy::read(&ciphers(&[-1, 0x7777]), &catalogue), Err(Unreadable::Shape(_))));
    assert!(Policy::read(&ciphers(&[0x0001]), &catalogue).is_ok());
    // A class's spans: many good ones and a last one that names no row of the catalogue.
    let mut policy = Policy::default_of_the_build();
    policy.revision = 4000;
    policy.classes[KEPT].read = (1..=3000).map(|epoch| Span { list: A.to_vec(), from: epoch, to: epoch }).collect();
    assert!(Policy::read(&policy.to_value(), &catalogue).is_ok());
    policy.classes[KEPT].read.push(Span { list: vec![X25519, AlgorithmId(0x03fe)], from: 3500, to: 3500 });
    assert_eq!(Policy::read(&policy.to_value(), &catalogue).unwrap_err(), Unreadable::UnknownAlgorithm(AlgorithmId(0x03fe)));
}

#[test]
fn the_first_act_states_revision_2_and_after_an_unread_head_only_the_owners_next_revision_counts() {
    let start = Chain::new();
    let at = |revision: u64| policy(revision, class(two(), A, &[(A, 1, revision)], &[]), class(two(), A, &[(A, 1, revision)], &[]));
    for by_owner in [true, false] {
        start.refuses(&at(5), by_owner, words::POLICY_NOT_NEXT);
        start.refuses(&at(3), by_owner, words::POLICY_NOT_NEXT);
    }
    start.counts(&at(2), true);
    let part = machine(&[&act("a later build's", &of_a_later_grammar(2), &[], true)]);
    let word = |revision: u64, signer: ChangeSigner| part.check_next(&slot(), &keys(), Some(&at(revision).to_value()), signer).err().map(|refusal| refusal.word);
    assert_eq!(word(3, ChangeSigner::Owner), None, "the Owner states the whole policy at the next revision");
    assert_eq!(word(3, ChangeSigner::UnderGrant), Some(words::POLICY_NOT_NEXT));
    for revision in [2, 4, 7] {
        assert_eq!(word(revision, ChangeSigner::Owner), Some(words::POLICY_NOT_NEXT), "revision {revision} after an unread head at revision 2");
    }
}

#[test]
fn no_registration_present_absent_or_changed_moves_the_class_an_unstamped_capsule_is_judged_by() {
    use core_decls::secret::CapsuleClass as Declared;
    let mut ks = Keystore::in_memory();
    let to = ks.receiving_key().unwrap();
    let shut = Chain::new().then("window", window()).then("closed", closed());
    let (first, third) = (PolicyRead::never_changed(), policy_read(&machine(&shut.heard())));
    let (capsule, between) = seal_for_machine(&first, &to, T, b"thing", b"plain").unwrap().sealed().unwrap().into_parts();
    // As stored: the capsule read back from its bytes. At revision 3 its point A@1 left "kept for years" and is
    // still read "between your machines": the two classes give two verdicts, and the open gives the purpose's.
    let capsule = crate::Envelope::from_bytes(capsule.into_bytes()).unwrap();
    let read_as = |class| capsule.every_capsule_point(&|point| third.reads(class, point));
    assert_eq!((read_as(CapsuleClass::KeptForYears), read_as(CapsuleClass::BetweenYourMachines)), (Some(false), Some(true)));
    assert_eq!(ks.open_sealed_for_this_machine(&third, T, b"thing", &capsule).unwrap(), b"plain");
    // The open is handed no row, and still opens for the capsule's own binding alone.
    assert_eq!(ks.open_sealed_for_this_machine(&third, T, b"another thing", &capsule).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
    // The relabelled row, as stored, is no registration of this capsule; the true row is, and no row is no fault.
    let relabelled = |class| -> crate::Registration { core_rows::form::decode(&core_rows::form::encode(&crate::Registration { class, ..between.clone() }).unwrap()).unwrap() };
    for class in [Declared::KeptForYears, Declared::ToSomeoneElse] {
        assert_eq!(crate::in_inventory(&capsule, Some(&relabelled(class))).unwrap_err().word, words::REGISTRATION_OF_ANOTHER_CAPSULE, "{class:?}");
    }
    assert_eq!(crate::in_inventory(&capsule, Some(&relabelled(Declared::BetweenYourMachines))), Ok(crate::InInventory::Registered(&between)));
    assert_eq!(crate::in_inventory(&capsule, None), Ok(crate::InInventory::MadeBefore));
    // The wait: every role and every declaration, through both seals that take them.
    let classes = [CapsuleClass::KeptForYears, CapsuleClass::BetweenYourMachines, CapsuleClass::ToSomeoneElse];
    let mut sealed = 0;
    for by_role in classes {
        for declared in [None].into_iter().chain(classes.map(Some)) {
            let context = CapsuleContext { by_role, declared, protects: Protects::Payload, key_records: None, expected_slot: None };
            let mut draw = |bytes: &mut [u8]| Ok(bytes.fill(7));
            for sealing in [seal_for(&first, &context, &to, T, b"thing", b"plain"), crate::seal_for_from(&first, &context, &to, T, b"thing", b"plain", &mut draw)] {
                let raised_or_moved = crate::policy::class_of(by_role, declared) != crate::policy::unstamped_class(T);
                match sealing {
                    Ok(Sealing::Sealed(registered)) => {
                        let (capsule, registration) = registered.into_parts();
                        assert!(!raised_or_moved && registration.class == Declared::BetweenYourMachines, "{by_role:?} declared {declared:?}");
                        assert!(crate::in_inventory(&capsule, Some(&registration)).is_ok());
                        sealed += 1;
                    }
                    Ok(Sealing::Waits(why)) => assert!(raised_or_moved && why == WaitsFor::NotBuilt, "{by_role:?} declared {declared:?}"),
                    Err(refusal) => assert_eq!(refusal.word, words::DECLARED_CLASS_CONFLICTS),
                }
            }
        }
    }
    assert_eq!(sealed, 4, "the role's class alone, and restated, through each of the two seals");
}

#[test]
fn a_declared_class_that_conflicts_with_the_recipients_role_refuses_the_seal() {
    use CapsuleClass::{BetweenYourMachines, KeptForYears, ToSomeoneElse};
    let to = Keystore::in_memory().receiving_key().unwrap();
    let seal = |by_role, declared| seal_for(&PolicyRead::never_changed(), &CapsuleContext { by_role, declared, protects: Protects::Payload, key_records: None, expected_slot: None }, &to, T, b"thing", b"plain");
    for (by_role, declared) in [(BetweenYourMachines, ToSomeoneElse), (ToSomeoneElse, BetweenYourMachines), (KeptForYears, BetweenYourMachines), (KeptForYears, ToSomeoneElse)] {
        assert_eq!(seal(by_role, Some(declared)).unwrap_err().word, words::DECLARED_CLASS_CONFLICTS, "{by_role:?} declared {declared:?}");
        assert_eq!(crate::policy::class_for_seal(by_role, Some(declared)), None);
    }
    assert!(matches!(seal(BetweenYourMachines, Some(BetweenYourMachines)), Ok(Sealing::Sealed(_))), "the role's class restated");
    for by_role in [BetweenYourMachines, KeptForYears, ToSomeoneElse] {
        assert_eq!(crate::policy::class_for_seal(by_role, Some(KeptForYears)), Some(KeptForYears), "the raise stays");
        assert_eq!(crate::policy::class_for_seal(by_role, None), Some(by_role));
    }
}

#[test]
fn every_order_of_hearing_the_same_acts_gives_one_part_and_one_policy() {
    let default = Policy::default_of_the_build();
    let last = Policy { marks_seen: 3, ..closed().next_revision() };
    let restored = class(two(), A, &[(F, 2, 3), (A, 1, 1), (A, 4, 4)], &[]);
    let looser = policy(4, restored, last.classes[1].clone());
    let acts = [
        (act("window", &window().to_value(), &[], true), vec![]),
        (act("under a grant, looser", &Policy { signed_as: 2, ..default.next_revision() }.to_value(), &[], false), vec![]),
        (act("closed", &closed().to_value(), &["window"], true), vec![0]),
        (act("no close", &Policy { closes: None, ..closed() }.to_value(), &["window"], true), vec![0]),
        (act("last", &last.to_value(), &["closed"], true), vec![2]),
        (act("a point returns", &looser.to_value(), &["closed"], true), vec![2]),
    ];
    // Every order of the six in which each act stands after the acts it saw.
    fn orders(placed: &mut Vec<usize>, saw: &[Vec<usize>], all: &mut Vec<Vec<usize>>) {
        if placed.len() == saw.len() {
            return all.push(placed.clone());
        }
        for at in 0..saw.len() {
            if !placed.contains(&at) && saw[at].iter().all(|seen| placed.contains(seen)) {
                placed.push(at);
                orders(placed, saw, all);
                placed.pop();
            }
        }
    }
    let saw: Vec<Vec<usize>> = acts.iter().map(|(_, saw)| saw.clone()).collect();
    let mut all = Vec::new();
    orders(&mut Vec::new(), &saw, &mut all);
    // 6 acts in a forest: the act "window" stands above 4 others and "closed" above 2, so 6! / (5 * 3) orders.
    assert_eq!(all.len(), 48, "every order that keeps an act after what it saw");
    let part_of = |order: &[usize]| machine(&order.iter().map(|at| &acts[*at].0).collect::<Vec<&Act>>());
    let first = part_of(&all[0]);
    assert_eq!(read(&first), settled(&last));
    for order in &all[1..] {
        assert!(part_of(order) == first, "the order {order:?} gives another part");
    }
}

fn act_verdicts() -> [crate::SignatureVerdict; 3] {
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let keys = ks.signer_keys(&key).expect("kept here");
    let purpose = Purpose::new("test.policy.act");
    let verdict = |signature: Option<crate::Signature>| {
        crate::verify_verdict(&keys, purpose, b"an act", &signature.expect("kept here"))
    };
    let classical = verdict(ks.sign(&key, purpose, b"an act"));
    let lattice = verdict(ks.sign_for_use(&key, crate::SignatureUse::Receipt, purpose, b"an act"));
    let hash = verdict(ks.sign_for_use(&key, crate::SignatureUse::PolicyAct, purpose, b"an act"));
    [classical, lattice, hash]
}

#[test]
fn an_act_signed_format_2_may_ask_format_2_of_the_next_and_the_next_is_held_to_it() {
    use core_decls::setting::ChangeSigner::Owner;
    let [classical, _, hash] = act_verdicts();
    let asks = Policy { signed_as: 2, ..Policy::default_of_the_build().next_revision() };
    assert_eq!(check(&[], Some(&asks.to_value()), Owner).unwrap_err().word, words::POLICY_SIGNATURE_FORMAT_NOT_MADE);
    let at = |verdict| Owner.signed_in(line_met(verdict));
    assert_eq!(check_at_line(&[], Some(&asks.to_value()), at(hash)), Ok(()));
    let then = Policy { signed_as: 2, ..asks.next_revision() };
    let before = [asks.to_value()];
    assert_eq!(check_at_line(&before, Some(&then.to_value()), at(classical)).unwrap_err().word, words::POLICY_SIGNED_BELOW);
    assert_eq!(signed_at_least(&before, classical).unwrap_err().word, words::POLICY_SIGNED_BELOW, "the verdict decides, whatever format is named");
    assert_eq!(check_at_line(&before, Some(&then.to_value()), at(hash)), Ok(()));
    assert_eq!(signed_at_least(&before, hash), Ok(()));
    let asks_3 = Policy { signed_as: 3, ..asks.next_revision() };
    assert_eq!(check_at_line(&before, Some(&asks_3.to_value()), at(hash)).unwrap_err().word, words::POLICY_SIGNATURE_FORMAT_NOT_MADE);
    // The supplied check of a Gate that judges the verdict in its fold: condition 2 is left to that verdict alone.
    assert_eq!(check_line_by_verdict(&before, Some(&then.to_value()), Owner), Ok(()));
    assert_eq!(check_line_by_verdict(&before, Some(&asks_3.to_value()), Owner).unwrap_err().word, words::POLICY_SIGNATURE_FORMAT_NOT_MADE);
    assert_eq!(check_line_by_verdict(&[], Some(&then.to_value()), Owner).unwrap_err().word, words::POLICY_NOT_NEXT, "the other conditions hold as in check");
}

#[test]
fn the_rule_judged_by_verdict_lets_a_vault_enter_format_2_and_holds_the_next_act_to_it() {
    use core_decls::setting::ChangeSigner::Owner;
    let by_verdict = supplied_rules_by_verdict();
    let live = supplied_rules();
    assert_eq!(by_verdict.len(), live.len());
    assert!(by_verdict[0].0 == live[0].0 && by_verdict[0].1 == live[0].1, "the same owner and name");
    let asks = Policy { signed_as: 2, ..Policy::default_of_the_build().next_revision() };
    assert_eq!((live[0].2.check)(&[], Some(&asks.to_value()), Owner).unwrap_err().word, words::POLICY_SIGNATURE_FORMAT_NOT_MADE);
    assert_eq!((by_verdict[0].2.check)(&[], Some(&asks.to_value()), Owner), Ok(()));
    let [classical, _, hash] = act_verdicts();
    let then = Policy { signed_as: 2, ..asks.next_revision() };
    assert_eq!((by_verdict[0].2.check)(&[asks.to_value()], Some(&then.to_value()), Owner), Ok(()), "the line is left to the verdict");
    assert_eq!(signed_at_least(&[asks.to_value()], classical).unwrap_err().word, words::POLICY_SIGNED_BELOW);
    assert_eq!(signed_at_least(&[asks.to_value()], hash), Ok(()));
    let restated = Policy::default_of_the_build().to_value();
    assert_eq!((line_met(hash), line_met(classical)), (2, 1), "the line is the verdict's own, never a format a caller names");
    assert_eq!(check_at_line(&[], Some(&restated), Owner.signed_in(line_met(hash))), Ok(()));
}

#[test]
fn a_policy_list_with_nine_algorithms_reads_cleanly() {
    let mut catalogue = rule::catalogue_facts();
    let nine_ids: Vec<AlgorithmId> = (0..9u16).map(|i| AlgorithmId(0x9100 + i)).collect();
    for id in &nine_ids {
        catalogue.push(AlgorithmFacts {
            id: *id,
            name: "nine-test-alg",
            kind: leaf_crypto::PartKind::PostQuantum,
            family: leaf_crypto::Family::ModuleLattice,
            sizes: leaf_crypto::PartSizes {
                public_key: 32,
                secret_key: 32,
                encapsulation: 32,
                shared_secret: 32,
            },
            combiner_key: leaf_crypto::CombinerKey::Whole,
        });
    }
    let mut policy = Policy::default_of_the_build();
    policy.classes[0].written = nine_ids.clone();
    policy.classes[0].read = vec![Span { list: nine_ids.clone(), from: 1, to: 1 }];
    let encoded = policy.to_value();
    let decoded = Policy::read(&encoded, &catalogue).expect("9-algorithm policy reads");
    assert_eq!(decoded.classes[0].written, nine_ids);
    assert_eq!(decoded.classes[0].read[0].list, nine_ids);
}

#[test]
fn condition_6_a_point_leaves_the_coverage_only_in_an_act_that_closes_the_window() {
    let (default, open) = (
        Policy::default_of_the_build(),
        Chain::new().then("window", window()),
    );
    open.refuses(
        &Policy {
            closes: None,
            ..closed()
        },
        true,
        words::POLICY_LEAVES_WITHOUT_CLOSE,
    );
    open.counts(&closed(), true);
    // A close that says every machine acknowledged rests on acts this check is not handed yet: it lets no point
    // leave, for the Owner as for a Grant, until the acknowledgements reach the check.
    for by_owner in [true, false] {
        open.refuses(
            &Policy {
                closes: Some(Close::Acknowledged),
                ..closed()
            },
            by_owner,
            words::POLICY_LEAVES_WITHOUT_CLOSE,
        );
    }
    // A point under "read" does not vanish in one act, close or no close: it passes through "leaving" first.
    let others = default.next_revision().classes[1].clone();
    let dropped = policy(2, class(three(), F, &[(F, 2, 2)], &[]), others);
    Chain::new().refuses(&dropped, true, words::POLICY_LEAVES_WITHOUT_CLOSE);
    Chain::new().refuses(
        &Policy {
            closes: Some(Close::Anyway),
            ..dropped
        },
        true,
        words::POLICY_LEAVES_WITHOUT_CLOSE,
    );
}

#[test]
fn condition_5_a_point_that_left_comes_back_neither_through_read_nor_through_leaving() {
    let chain = Chain::new()
        .then("window", window())
        .then("closed", closed());
    let others = closed().next_revision().classes[1].clone();
    let looser =
        |read: Points, leaving: Points| policy(4, class(two(), A, read, leaving), others.clone());
    chain.refuses(
        &looser(&[(F, 2, 3), (A, 1, 1), (A, 4, 4)], &[]),
        true,
        words::POLICY_POINT_RETURNS,
    );
    chain.refuses(
        &looser(&[(F, 2, 3), (A, 4, 4)], &[(A, 1, 1)]),
        true,
        words::POLICY_POINT_RETURNS,
    );
    chain.refuses(
        &looser(&[(F, 2, 3), (A, 3, 4)], &[]),
        true,
        words::POLICY_POINT_RETURNS,
    );
    chain.refuses(
        &looser(&[(F, 2, 3), (A, 4, 4)], &[(H, 2, 2)]),
        true,
        words::POLICY_POINT_RETURNS,
    );
    // The looser rule itself counts: A is written at epoch 4, FrodoKEM's points are kept, A@1 stays out.
    chain.counts(&looser(&[(F, 2, 3), (A, 4, 4)], &[]), true);
    // A turn back: while the window is open, a point may move from "leaving" back under "read".
    Chain::new().then("window", window()).counts(
        &policy(
            3,
            class(two(), F, &[(A, 1, 1), (F, 2, 3)], &[]),
            window().next_revision().classes[1].clone(),
        ),
        true,
    );
}

#[test]
fn condition_3_a_written_or_read_list_that_fails_its_rule_or_names_a_withdrawn_algorithm_has_no_effect()
 {
    let (default, start) = (Policy::default_of_the_build(), Chain::new());
    // ML-KEM counted as nothing with the written lists unchanged (the drill's step 7, offer a).
    start.refuses(
        &Policy {
            counted_as_nothing: vec![ML_KEM],
            ..default.next_revision()
        },
        true,
        words::POLICY_LIST_FAILS,
    );
    let moved = class(two(), H, &[(H, 2, 2)], &[(A, 1, 1)]);
    let offer = Policy {
        counted_as_nothing: vec![ML_KEM],
        ..policy(2, moved.clone(), moved)
    };
    for index in 0..offer.classes.len() {
        let mut partial = offer.clone();
        partial.classes[index] = default.next_revision().classes[index].clone();
        start.refuses(&partial, true, words::POLICY_LIST_FAILS);
    }
    start.counts(&offer, true);
    // A stricter rule while today's list stays under "read"; and a written list that names a withdrawn algorithm.
    start.refuses(
        &policy(
            2,
            class(three(), F, &[(A, 1, 1), (F, 2, 2)], &[]),
            default.next_revision().classes[1].clone(),
        ),
        true,
        words::POLICY_LIST_FAILS,
    );
    start.refuses(
        &Policy {
            withdrawn: vec![AlgorithmId::HQC_5],
            ..policy(
                2,
                class(two(), H, &[(A, 1, 1), (H, 2, 2)], &[]),
                default.next_revision().classes[1].clone(),
            )
        },
        true,
        words::POLICY_LIST_FAILS,
    );
}

#[test]
fn condition_4_a_written_list_that_is_not_under_read_at_its_own_epoch_has_no_effect() {
    let start = Chain::new();
    let others = Policy::default_of_the_build().next_revision().classes[1].clone();
    let attempt = |written: &[AlgorithmId], read: Points| {
        policy(2, class(two(), written, read, &[]), others.clone())
    };
    for invalid in [attempt(F, &[(A, 1, 2)]), attempt(A, &[(A, 1, 1)])] {
        start.refuses(&invalid, true, words::POLICY_WRITTEN_NOT_READ);
    }
    start.counts(&attempt(F, &[(A, 1, 1), (F, 2, 2)]), true);
}

#[test]
fn a_capsule_whose_payload_cipher_the_policy_no_longer_reads_does_not_open() {
    let mut ks = Keystore::in_memory();
    let to = ks.receiving_key().unwrap();
    let sealed = seal_for_machine(&PolicyRead::never_changed(), &to, T, b"thing", b"plain")
        .unwrap()
        .sealed()
        .unwrap()
        .into_parts()
        .0;
    let under = |read| PolicyRead {
        value: aes_policy(read).to_value(),
        standing: PolicyStanding::Settled,
        restored_copy: false,
        heads: Vec::new(),
    };
    let both = under(vec![SuiteId::XCHACHA20POLY1305_V1, SuiteId::AES256GCM_V1]);
    let open = |keys: &Keystore, read: &PolicyRead| {
        keys.open_sealed_for_this_machine(read, T, b"thing", &sealed)
    };
    assert_eq!(open(&ks, &both).unwrap(), b"plain");
    let other_only = under(vec![SuiteId::AES256GCM_V1]);
    for keys in [&ks, &Keystore::in_memory()] {
        assert_eq!(open(keys, &other_only).unwrap_err().word, words::CAPSULE_POINT_NOT_READ);
    }
}

#[test]
fn an_unreadable_head_of_the_policy_asks_the_strictest_line_not_the_default() {
    let [classical, lattice, hash] = act_verdicts();
    let malformed = Value::Map(BTreeMap::from([("revision".to_string(), Value::Int(2))]));
    let default = Policy::default_of_the_build().to_value();
    for head in [Value::Absent, malformed, Value::Int(7)] {
        for heads in [vec![head.clone()], vec![head, default.clone()]] {
            for below in [classical, lattice] {
                assert_eq!(
                    signed_at_least(&heads, below).unwrap_err().word,
                    words::POLICY_SIGNED_BELOW,
                    "{heads:?} {below:?}"
                );
            }
            assert_eq!(signed_at_least(&heads, hash), Ok(()));
        }
    }
}

#[test]
fn a_policy_that_does_not_read_the_cipher_it_writes_does_not_stand() {
    let blind = Policy {
        payload_cipher: PayloadCipher {
            written: SuiteId::AES256GCM_V1,
            read: vec![SuiteId::XCHACHA20POLY1305_V1],
        },
        ..Policy::default_of_the_build()
    };
    assert!(blind.stands_alone(&rule::catalogue_facts()).is_err());
}
