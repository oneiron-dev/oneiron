//! The switch review's first HIGH, closed at a key's enrolment: a key offers its post-quantum keys BEFORE the act that
//! binds it to its person, and they stand only where that act builds on the offer (Vault's `fold_pins_offered` and
//! `take_pins_at_binding`), so line 2 is entered in a vault whose Owner is not the root, and a pin nobody vouched
//! counts for nothing; no root that is no Owner's key raises the line before the Owner's first key is bound and
//! pinned. The set of Owner keys a raise asks is the act's own ancestry's.

use super::policy_line::{dual_act, in_both_orders_of, policy_act, policy_tables, root_pinned};
use super::*;
use core_secret::policy::Policy;

/// The key's own pin act after every head of `m`'s log: its pins and its dual proof over the vault and them.
fn own_pins(a: &mut StartA, m: &TestMachine, key: &KeyHandle) -> SignedAct {
    let pins = core_vault::signer_pinned(&a.s.ks, key, a.vault).expect("the key's post-quantum keys");
    a.s.next(m, key, a.vault, core_vault::part::KIND_SIGNER_PINNED, postcard::to_allocvec(&pins).expect("a pin encodes"))
}

/// The offer of `key`'s own pins (its proof, made where it is kept), signed by the key that will enrol it.
pub(super) fn offered(a: &StartA, key: &KeyHandle) -> Vec<u8> {
    let pinned = core_vault::signer_pinned(&a.s.ks, key, a.vault).expect("the key's post-quantum keys");
    postcard::to_allocvec(&core_vault::part::PinOffered { pinned, key: a.s.ks.public(key).expect("a key of this test") }).expect("a pin encodes")
}

pub(super) fn raise() -> Policy {
    Policy { signed_as: 2, ..Policy::default_of_the_build().next_revision() }
}

fn verdict_of(m: &TestMachine, act: &SignedAct) -> Option<Verdict> {
    log::verdict(&m.view(), &act.id())
}

/// A hosted vault (start B on [`policy_tables`]): our host's key roots it and signs the rooting's acts for the first
/// person, then enrols the Owner's device key on its word (enrolled, not bound). Gives the machine, the signers (the
/// host's key as `owner`), and the device key.
pub(super) fn hosted() -> (TestMachine, StartA, KeyHandle) {
    let mut m = TestMachine::new(&policy_tables(), false);
    let mut s = Signers { ks: Keystore::in_memory(), seq: BTreeMap::new() };
    let ((host, host_pub), (recovery, recovery_pub), (kit, _), (machine, _)) = (s.key(), s.key(), s.key(), s.key());
    let body = core_vault::start::first_act_body(host_pub, [4; 32], RootedBy::OurHost, Moment(1));
    let first_act = SignedAct::sign(body, &s.ks, &host).expect("the first act is signed");
    s.seq.insert(host_pub, 1);
    let vault = vault_id_of(&first_act);
    let rows = core_people::person::part_from_rows(&m.view());
    let admit = core_people::person::rooting_admissions(&rows).remove(0);
    let grants = grant_payload(&FirstGrants { first_person: first_person(), defaults: vec![], build_table: [9; 32] });
    let mut acts = vec![first_act];
    for (kind, payload) in [(admit.kind, admit.payload), (grant_kinds::FIRST_GRANTS, grants)] {
        let parent = acts.last().expect("the first act").id();
        acts.push(s.sign(&host, vault, kind, payload, vec![parent]));
    }
    let mut a = StartA { s, owner: host, owner_pub: host_pub, recovery, recovery_pub, kit, vault, acts, machine };
    assert!(m.take_all(&a.acts).iter().all(|o| *o == FoldOutcome::Counted), "the hosted rooting");
    let (device, _, enrol) = enrolment(&mut a, first_person());
    let enrol = a.s.next(&m, &host, a.vault, KIND_KEY_ENROLLED, enrol);
    assert_eq!(m.take(&enrol), FoldOutcome::Counted, "our host enrols the Owner's device key on its word");
    (m, a, device)
}

/// The sequences reading's HIGH, its sequence first: on a hosted vault, before any Owner key is bound, the host's root
/// pins itself and raises the line to format 2. Before the mend the raise counted (no key signed as an Owner), the
/// Owner's key then bound held no pins and never could, and the Owner was locked out of the policy for good. Now the
/// root's raise counts for nothing; the device key pins its keys by its first act and binds itself, the Owner raises
/// the line himself, and his next act on the policy counts.
#[test]
fn a_hosted_vault_enters_line_2_only_once_the_owners_first_key_is_bound_and_pinned_and_his_next_act_counts() {
    let (mut m, mut a, device) = hosted();
    let host = a.owner;
    root_pinned(&mut a, &mut m);
    let by_the_host = dual_act(&mut a, &host, &raise(), &[], log::heads(&m.view()));
    m.take(&by_the_host);
    let no_owner_key = Some(Verdict::CountsForNothing(core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED));
    assert_eq!(verdict_of(&m, &by_the_host), no_owner_key, "our host's root is no Owner's key: no raise before his first key");

    let pinned = own_pins(&mut a, &m, &device);
    assert_eq!(m.take(&pinned), FoldOutcome::Counted, "the device key pins its own keys at its enrolment");
    let device_pub = a.s.ks.public(&device).expect("a key of this test");
    let binding = a.s.next(&m, &device, a.vault, people_acts::KIND_HUMAN_BINDING, bytes(&people_acts::HumanBinding { person: first_person(), key: device_pub }));
    assert_eq!(m.take(&binding), FoldOutcome::Counted, "the Owner binds his key");
    let raised = dual_act(&mut a, &device, &raise(), &[], log::heads(&m.view()));
    m.take(&raised);
    assert_eq!(verdict_of(&m, &raised), Some(Verdict::Counted), "the Owner raises the line by his own pinned key");
    let next = dual_act(&mut a, &device, &raise().next_revision(), &[raised.id()], log::heads(&m.view()));
    m.take(&next);
    assert_eq!(verdict_of(&m, &next), Some(Verdict::Counted), "his next act on the policy counts at line 2");
}

/// Start A on [`policy_tables`] with the root pinned and line 2 raised by it (the one Owner's key). Gives the
/// machine, the signers, the raise, and every act in order.
pub(super) fn raised_by_the_pinned_root() -> (TestMachine, StartA, SignedAct, Vec<SignedAct>) {
    let mut m = TestMachine::new(&policy_tables(), false);
    let mut a = start_a(&m);
    m.take_all(&a.acts);
    let mut acts = a.acts.clone();
    acts.push(root_pinned(&mut a, &mut m));
    let root = a.owner;
    let raised = dual_act(&mut a, &root, &raise(), &[], log::heads(&m.view()));
    assert_eq!(m.take(&raised), FoldOutcome::Counted, "the pinned root, the one Owner's key, raises the line");
    acts.push(raised.clone());
    (m, a, raised, acts)
}

/// `person`, admitted, made an Owner whose kit enrols a key of owner grade on top of that key's own offer of its pins
/// (the order every flow of the Gate signs: the pin, then the act that binds). Gives that key.
pub(super) fn an_owner_key_pinned_at_its_enrolment(a: &mut StartA, m: &mut TestMachine, person: PersonId) -> KeyHandle {
    let admitted = Admitted { person, kind: PersonKind::Human, invitation: None, rooting: false, first: false };
    let admit = a.s.next(m, &a.owner, a.vault, KIND_PERSON_ADMITTED, bytes(&admitted));
    assert_eq!(m.take(&admit), FoldOutcome::Counted);
    let (first, _, first_key) = enrolment(a, person);
    let first_key = a.s.next(m, &a.owner, a.vault, KIND_KEY_ENROLLED, first_key);
    assert_eq!(m.take(&first_key), FoldOutcome::Counted);
    let role = Give { holder: Holder::person(person), role: Some(core_grant::roles::OWNER), powers: BTreeSet::new(), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
    let give = a.s.next(m, &a.owner, a.vault, grant_kinds::GIVE, grant_payload(&role));
    assert_eq!(m.take(&give), FoldOutcome::Counted);
    let ((root, root_pub), (kit, kit_pub)) = (a.s.key(), a.s.key());
    let possession = a.s.ks.sign(&root, PURPOSE_KEY_POSSESSION, &possession_message(Some(a.vault), person, root_pub, KeyClass::RecoveryRoot)).expect("sign");
    let set = people_acts::RecoveryRootSet { person, root: root_pub, possession: Some(possession), anchor: kit_pub };
    let set = a.s.next(m, &first, a.vault, people_acts::KIND_RECOVERY_ROOT_SET, bytes(&set));
    assert_eq!(m.take(&set), FoldOutcome::Counted);
    let (key, key_pub, enrol) = enrolment(a, person);
    let offer = offered(a, &key);
    let offer = as_a_kit(a, (&root, root_pub), &kit, core_vault::part::KIND_SIGNER_PINNED, offer, log::heads(&m.view()));
    assert_eq!(m.take(&offer), FoldOutcome::Counted, "their kit offers the new key's pins before its enrolment");
    let enrol = as_a_kit(a, (&root, root_pub), &kit, KIND_KEY_ENROLLED, enrol, log::heads(&m.view()));
    assert_eq!(m.take(&enrol), FoldOutcome::Counted, "their kit enrols it on top of the offer");
    assert!(m.folded.vault.pins_of(&key_pub).is_some(), "the pins stand from the enrolment");
    key
}

/// A second Owner enrolled AFTER the raise pins at enrolment, before any act of his is judged: his first act on the
/// policy counts at line 2. Before the mend his pin act was refused (only the root pinned) and every act of his on the
/// policy counted for nothing below the line.
#[test]
fn a_second_owner_enrolled_after_the_raise_is_pinned_before_his_first_act_on_the_policy() {
    let (mut m, mut a, raised, _) = raised_by_the_pinned_root();
    let key = an_owner_key_pinned_at_its_enrolment(&mut a, &mut m, PersonId::of(&[b"an Owner enrolled after the raise"]));
    let act = dual_act(&mut a, &key, &raise().next_revision(), &[raised.id()], log::heads(&m.view()));
    m.take(&act);
    assert_eq!(verdict_of(&m, &act), Some(Verdict::Counted), "his first act on the policy counts at line 2");
}

/// THE FORGED FIRST ACT (the switch review): a key enrolled with no pin of its own,
/// and not yet used, is handed a `vault.signer_pinned` of number 1 by whoever holds its classical key (parents: its
/// enrolment), beside the key's genuine first act. Before the mend the forger's pin counted in the order where it came
/// first, and the genuine act read SEQUENCE_REUSED. Now no pin after the act that bound the key counts, in either
/// order: the binding vouched for none. A pinned key is never pinned again.
#[test]
fn a_pin_the_binding_did_not_build_on_counts_for_nothing_in_both_orders() {
    in_both_orders_of(|| {
        let mut m = TestMachine::new(&policy_tables(), false);
        let mut a = start_a(&m);
        m.take_all(&a.acts);
        let mut base = a.acts.clone();
        let (key, key_pub, enrol) = enrolment(&mut a, first_person());
        let enrol = as_the_kit(&mut a, KIND_KEY_ENROLLED, enrol, log::heads(&m.view()));
        assert_eq!(m.take(&enrol), FoldOutcome::Counted, "the kit enrols a key that offered no pins");
        base.push(enrol.clone());
        let forged = own_pins(&mut a, &m, &key);
        a.s.seq.insert(key_pub, 0);
        let genuine = policy_act(&mut a, &key, &Policy::default_of_the_build().next_revision(), &[], vec![enrol.id()]);
        for late in [[&forged, &genuine], [&genuine, &forged]] {
            let mut m = TestMachine::new(&policy_tables(), false);
            m.take_all(&base);
            // The log refuses the second number 1 (SEQUENCE_REUSED) in each order: the act that came first is kept.
            for act in late {
                if let Ok(step) = fold_one(&m.read(), act) {
                    m.apply(vec![step], vec![]);
                }
            }
            assert!(m.folded.vault.pins_of(&key_pub).is_none(), "no pin the binding did not build on stands");
            assert_ne!(verdict_of(&m, &forged), Some(Verdict::Counted), "the forged pin counts in no order");
        }
        (forged.id(), genuine.id())
    });

    let (mut m, mut a, _, _) = raised_by_the_pinned_root();
    let (fresh, _, enrol) = enrolment(&mut a, first_person());
    let offer = offered(&a, &fresh);
    assert_eq!(m.take(&as_the_kit(&mut a, core_vault::part::KIND_SIGNER_PINNED, offer, log::heads(&m.view()))), FoldOutcome::Counted);
    let enrol = as_the_kit(&mut a, KIND_KEY_ENROLLED, enrol, log::heads(&m.view()));
    assert_eq!(m.take(&enrol), FoldOutcome::Counted);
    let again = own_pins(&mut a, &m, &fresh);
    m.take(&again);
    assert_eq!(verdict_of(&m, &again), Some(Verdict::CountsForNothing(core_vault::words::SIGNER_ALREADY_PINNED)));
}

/// A lost root device does not lock the vault: line 2 stands, the root's key (the Owner's first device) is never
/// heard from again, and the Owner's kit enrols a new device key, which pins its keys at its enrolment and states the
/// policy at line 2. Before the mend that key could never be pinned, and no act of the Owner's on the policy counted.
#[test]
fn a_lost_root_device_does_not_lock_the_owner_out_of_the_policy() {
    let (mut m, mut a, raised, _) = raised_by_the_pinned_root();
    let (new_device, _, enrol) = enrolment(&mut a, first_person());
    let offer = offered(&a, &new_device);
    assert_eq!(m.take(&as_the_kit(&mut a, core_vault::part::KIND_SIGNER_PINNED, offer, log::heads(&m.view()))), FoldOutcome::Counted, "the kit offers the new device's pins first");
    let enrol = as_the_kit(&mut a, KIND_KEY_ENROLLED, enrol, log::heads(&m.view()));
    assert_eq!(m.take(&enrol), FoldOutcome::Counted, "the Owner's kit enrols it on top of the offer");
    let act = dual_act(&mut a, &new_device, &raise().next_revision(), &[raised.id()], log::heads(&m.view()));
    m.take(&act);
    assert_eq!(verdict_of(&m, &act), Some(Verdict::Counted), "the Owner states the policy at line 2 without the root");
}

/// The sequences reading's MED on the set of Owner keys: an Owner key enrolled BESIDE the raise (not among its
/// ancestors) is not asked by it. Before the mend the set was People and Grant as folded so far, so in one order of
/// arrival the unpinned key was asked and the raise counted for nothing, in the other it counted. Now it counts in
/// every order.
#[test]
fn an_owner_key_enrolled_beside_the_raise_flips_no_verdict_in_any_order() {
    in_both_orders_of(|| {
        let mut m = TestMachine::new(&policy_tables(), false);
        let mut a = start_a(&m);
        m.take_all(&a.acts);
        let mut base = a.acts.clone();
        base.push(root_pinned(&mut a, &mut m));
        let person = PersonId::of(&[b"an Owner whose key comes beside the raise"]);
        let admitted = Admitted { person, kind: PersonKind::Human, invitation: None, rooting: false, first: false };
        let admit = a.s.next(&m, &a.owner, a.vault, KIND_PERSON_ADMITTED, bytes(&admitted));
        assert_eq!(m.take(&admit), FoldOutcome::Counted);
        let (own, _, first_key) = enrolment(&mut a, person);
        let first_key = a.s.next(&m, &a.owner, a.vault, KIND_KEY_ENROLLED, first_key);
        assert_eq!(m.take(&first_key), FoldOutcome::Counted);
        let role = Give { holder: Holder::person(person), role: Some(core_grant::roles::OWNER), powers: BTreeSet::new(), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
        let give = a.s.next(&m, &a.owner, a.vault, grant_kinds::GIVE, grant_payload(&role));
        assert_eq!(m.take(&give), FoldOutcome::Counted);
        let ((root, root_pub), (kit, kit_pub)) = (a.s.key(), a.s.key());
        let possession = a.s.ks.sign(&root, PURPOSE_KEY_POSSESSION, &possession_message(Some(a.vault), person, root_pub, KeyClass::RecoveryRoot)).expect("sign");
        let set = people_acts::RecoveryRootSet { person, root: root_pub, possession: Some(possession), anchor: kit_pub };
        let set = a.s.next(&m, &own, a.vault, people_acts::KIND_RECOVERY_ROOT_SET, bytes(&set));
        assert_eq!(m.take(&set), FoldOutcome::Counted);
        base.extend([admit, first_key, give, set]);
        let heads = log::heads(&m.view());
        let (_, _, enrol) = enrolment(&mut a, person);
        let beside = as_a_kit(&mut a, (&root, root_pub), &kit, KIND_KEY_ENROLLED, enrol, heads.clone());
        let owner = a.owner;
        let raised = dual_act(&mut a, &owner, &raise(), &[], heads);
        let m = every_arrival_order_on(&policy_tables(), &base, &[raised.clone(), beside.clone()]);
        assert_eq!(verdict_of(&m, &beside), Some(Verdict::Counted), "the Owner key beside the raise");
        assert_eq!(verdict_of(&m, &raised), Some(Verdict::Counted), "the raise asks only the Owner keys among its ancestors");
        (raised.id(), beside.id())
    });
}

/// The door of the pin's proof: a key's first act that carries pins proved by ANOTHER key (our host's, here, which
/// signs the hosted vault's acts and could hand any device's pins) counts for nothing, and the key stays unpinned:
/// only the key's own dual signature over the vault and its keys pins them.
#[test]
fn a_pin_proved_by_another_key_counts_for_nothing() {
    let (mut m, mut a, device) = hosted();
    let host = a.owner;
    let others = core_vault::signer_pinned(&a.s.ks, &host, a.vault).expect("the host's keys and its proof");
    let forged = a.s.next(&m, &device, a.vault, core_vault::part::KIND_SIGNER_PINNED, postcard::to_allocvec(&others).expect("a pin encodes"));
    m.take(&forged);
    assert_eq!(verdict_of(&m, &forged), Some(Verdict::CountsForNothing(core_vault::words::BAD_SIGNATURE)));
    assert!(m.folded.vault.pins_of(&a.s.ks.public(&device).expect("a key of this test")).is_none(), "the device holds no pins");
}

/// The door of the vouch: an offer of a key's pins that the act binding the key names as its parent but that ANOTHER
/// key signed (here the root, replaying the key's own proof before the kit's enrolment) was vouched by nobody: the key
/// stays unpinned. Only the offer the binding's own signer made and named pins it. Line 2 stands here, so the kit's
/// enrolment of an Owner's key left unpinned counts for nothing (S1 of the pin line, judged in the fold).
#[test]
fn an_offer_another_key_signed_is_vouched_by_nobody() {
    let (mut m, mut a, _, _) = raised_by_the_pinned_root();
    let (fresh, fresh_pub, enrol) = enrolment(&mut a, first_person());
    let owner = a.owner;
    let stray = a.s.next(&m, &owner, a.vault, core_vault::part::KIND_SIGNER_PINNED, offered(&a, &fresh));
    assert_eq!(m.take(&stray), FoldOutcome::Counted, "an offer is kept, vouched by nobody yet");
    let enrol = as_the_kit(&mut a, KIND_KEY_ENROLLED, enrol, vec![stray.id()]);
    assert_eq!(m.take(&enrol), FoldOutcome::Refused, "the kit enrols the key on top of an offer it did not sign");
    assert_eq!(verdict_of(&m, &enrol), Some(Verdict::CountsForNothing(core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED)));
    assert!(m.folded.vault.pins_of(&fresh_pub).is_none(), "no pin the binding's signer did not offer");
}
