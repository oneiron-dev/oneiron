//! THE ORDER MACHINE of the pin line (the encryption switch's piece 11, a key's pins and line 2). Small worlds whose
//! steps are walked in EVERY order of arrival. Each prefix of each order is the log of one machine, so every set of
//! steps that two or three machines may hold, in every order they may get them, is among the states walked; after
//! each arrival the log is folded again (`refold`) and must say the same. After every step, on that machine:
//!
//! - S1: while line 2 stands among an act's ancestors, no act that binds an owner-grade key, or gives its person the
//!   Owner's Grant, COUNTS unless that key holds pins at it, whatever flow or machine signed it.
//! - S2: a key's pins are the pins vouched by the act that binds it (an offer among its own parents, signed by its
//!   own signer; for a hosted binding, by the enrolment it binds; for a landing, by the hold it lands) and no other;
//!   two such offers with different pins pin none.
//! - S3: every verdict on a raise is a function of the raise's own ancestry: the same as on a machine that holds
//!   only its ancestors, and the same after a refold.

use super::enrolment_pins::{an_owner_key_pinned_at_its_enrolment, offered, raise};
use super::policy_line::{dual_act, root_pinned};
use super::*;
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_vault::part::{KIND_SIGNER_PINNED, PinOffered, PostQuantumPins};
use std::cell::RefCell;

/// The tables of a build that declares the policy's key with Secret's order and check, and the recovery wait at no
/// length (a way back's hold counts at once).
fn machine_tables() -> Arc<Tables> {
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    let wait = KeyDecl::new(people_acts::RECOVERY_WAIT, Value::Int(0), Value::Int(259_200_000), CompareRule::LargerIsStricter).risky();
    core.keys = vec![core_secret::policy::key(), wait];
    let mut tables = core_pack::put_together_with(&core, &[], &core_secret::policy::supplied_rules_by_verdict()).expect("the core with the policy's key and the wait");
    // The pin line's tests build what the default build keeps closed: the raise of the line is allowed here.
    tables.line_raise_allowed = true;
    Arc::new(tables)
}

/// One small world: the acts every machine holds first, the steps walked in every order, the keys watched.
struct World {
    name: &'static str,
    tables: Arc<Tables>,
    base: Vec<SignedAct>,
    steps: Vec<(&'static str, SignedAct)>,
    keys: Vec<PublicKey>,
}

/// What a walk met: the orders of arrival walked and the states checked (one after each arrival).
#[derive(Clone, Copy, Debug, Default)]
struct Walked {
    sequences: usize,
    states: usize,
}

impl std::ops::AddAssign for Walked {
    fn add_assign(&mut self, other: Walked) {
        self.sequences += other.sequences;
        self.states += other.states;
    }
}

fn orders(n: usize) -> Vec<Vec<usize>> {
    let mut orders: Vec<Vec<usize>> = vec![vec![]];
    for _ in 0..n {
        orders = orders.into_iter().flat_map(|o| (0..n).filter(|i| !o.contains(i)).map(|i| o.iter().copied().chain([i]).collect::<Vec<_>>()).collect::<Vec<_>>()).collect();
    }
    orders
}

/// One act arrives; every act it let out of waiting is folded too.
fn arrive(m: &mut TestMachine, act: &SignedAct) {
    m.take(act);
    for _ in 0..8 {
        if m.view().markers(&log::WORK_RETRY_HELD).is_empty() {
            break;
        }
        m.tick();
    }
}

fn raises(act: &SignedAct) -> bool {
    crate::crypto_policy::policy_values_written(&act.body.kind, &act.body.payload).iter().filter_map(core_secret::policy::line_asked).any(|line| line >= core_secret::SIGNATURE_FORMAT_DUAL)
}

impl World {
    fn act(&self, id: &ActId) -> Option<&SignedAct> {
        self.base.iter().chain(self.steps.iter().map(|(_, s)| s)).find(|a| a.id() == *id)
    }
    fn name_of(&self, id: &ActId) -> String {
        self.steps.iter().find(|(_, s)| s.id() == *id).map_or_else(|| "an act of the base".to_string(), |(n, _)| n.to_string())
    }

    /// Every order of arrival of the steps, each prefix checked, then folded again and checked to read the same.
    fn walk(&self) -> Result<Walked, String> {
        let reference: RefCell<BTreeMap<ActId, Option<Verdict>>> = RefCell::new(BTreeMap::new());
        let mut walked = Walked::default();
        for order in orders(self.steps.len()) {
            walked.sequences += 1;
            let mut m = TestMachine::new(&self.tables, false);
            m.take_all(&self.base);
            for n in 0..order.len() {
                arrive(&mut m, &self.steps[order[n]].1);
                walked.states += 1;
                let at = || format!("world {}, arrival order {:?}", self.name, order[..=n].iter().map(|i| self.steps[*i].0).collect::<Vec<_>>());
                self.sentences(&m, &reference).map_err(|e| format!("{e} ({})", at()))?;
                let before = self.facts(&m);
                let again = refold(&m.read(), 0).expect("the log folds again");
                m.apply(vec![again], vec![]);
                if self.facts(&m) != before {
                    return Err(format!("S3: folding again changed a verdict or a pin ({})", at()));
                }
                self.sentences(&m, &reference).map_err(|e| format!("{e}, after folding again ({})", at()))?;
            }
        }
        Ok(walked)
    }

    /// The verdict of every step and the pins of every key watched.
    fn facts(&self, m: &TestMachine) -> (Vec<Option<Verdict>>, Vec<Option<core_secret::SignerKeys>>) {
        let verdicts = self.steps.iter().map(|(_, s)| log::verdict(&m.view(), &s.id())).collect();
        (verdicts, self.keys.iter().map(|k| m.folded.vault.pins_of(k)).collect())
    }

    fn sentences(&self, m: &TestMachine, reference: &RefCell<BTreeMap<ActId, Option<Verdict>>>) -> Result<(), String> {
        let (f, view) = (&m.folded, m.view());
        let ancestry = &f.values.ancestry;
        let counted = |id: &ActId| log::verdict(&view, id) == Some(Verdict::Counted);
        let line_2 = |id: &ActId| self.base.iter().chain(self.steps.iter().map(|(_, s)| s)).any(|s| raises(s) && counted(&s.id()) && ancestry.is_ancestor(&s.id(), id));
        let pinned_at = |key: &PublicKey, id: &ActId| f.vault.pins_of(key).is_some() && f.vault.pinned_by(&key.id()).is_some_and(|by| by == *id || ancestry.is_ancestor(&by, id));
        for key in &self.keys {
            let pins = f.vault.pins_of(key).and_then(|k| PostQuantumPins::of(&k));
            let Some(bound) = f.people.key_bound_by(key) else {
                if pins.is_some() {
                    return Err("S2: a key no act binds holds pins".into());
                }
                continue;
            };
            let owner_grade = f.people.key_record(key).is_some_and(|r| r.owner_grade && r.class != KeyClass::RecoveryRoot);
            if owner_grade && line_2(&bound) && !pinned_at(key, &bound) {
                return Err(format!("S1: `{}` binds an owner-grade key with no pins while line 2 stands, and counts", self.name_of(&bound)));
            }
            let expected = self.pins_vouched_by_the_binding(m, key, &bound);
            if pins != expected {
                return Err(format!("S2: the key bound by `{}` holds {} pins, its binding vouched for {}", self.name_of(&bound), some(&pins), some(&expected)));
            }
        }
        // S1 for a give of the Owner's role: the person's owner-grade keys hold pins at it.
        for (name, give) in self.steps.iter().filter(|(_, s)| s.body.kind == grant_kinds::GIVE && counted(&s.id())) {
            let Some(g) = give.read::<Give>() else { continue };
            let Some(person) = core_grant::HolderPerson::as_person(&g.holder).filter(|_| g.role == Some(core_grant::roles::OWNER)) else { continue };
            let bound_before = |k: &PublicKey| f.people.key_bound_by(k).is_some_and(|b| ancestry.is_ancestor(&b, &give.id()));
            let unpinned = f.people.roster_keys_of(&person).into_iter().filter(|k| bound_before(k) && f.people.key_record(k).is_some_and(|r| r.owner_grade && r.class != KeyClass::RecoveryRoot && r.state == core_people::KeyState::With));
            if let Some(key) = unpinned.into_iter().find(|k| !pinned_at(k, &give.id())).filter(|_| line_2(&give.id())) {
                return Err(format!("S1: `{name}` gives the Owner's Grant to a person whose key {} holds no pins while line 2 stands, and counts", key.id()));
            }
        }
        // S3: a raise reads as it reads on a machine that holds only its ancestors.
        for (name, raise) in self.steps.iter().filter(|(_, s)| raises(s)) {
            let Some(here) = log::verdict(&view, &raise.id()) else { continue };
            let own = reference.borrow_mut().entry(raise.id()).or_insert_with(|| self.verdict_on_its_own_ancestry(raise)).clone();
            if Some(&here) != own.as_ref() {
                return Err(format!("S3: `{name}` reads {here:?} here and {own:?} on a machine that holds only its ancestors"));
            }
        }
        Ok(())
    }

    /// S2's model: the pins of the offers of `key` that counted, are parents of the binding (or of the enrolment a
    /// hosted binding binds, or of the hold a landing lands) and were signed by its signer: one set of pins, or none.
    fn pins_vouched_by_the_binding(&self, m: &TestMachine, key: &PublicKey, bound: &ActId) -> Option<PostQuantumPins> {
        let binding = self.act(bound)?;
        let mut vouchers = vec![binding];
        if binding.body.kind == people_acts::KIND_HUMAN_BINDING {
            vouchers.extend(m.folded.people.key_standing_acts(key).0.and_then(|e| self.act(&e)));
        }
        if let (Some(person), Some(settler)) = (m.folded.people.person_of_key(key), m.folded.machine.machine_of_key(&binding.body.signer)) {
            vouchers.extend(m.folded.people.hold_landed_for(key, &person, &binding.body.parents, settler.0).and_then(|hold| self.act(&hold)));
        }
        let mut found: Vec<PostQuantumPins> = Vec::new();
        for voucher in vouchers {
            for parent in &voucher.body.parents {
                let Some(offer) = self.act(parent).filter(|o| o.body.signer == voucher.body.signer && log::verdict(&m.view(), parent) == Some(Verdict::Counted)) else { continue };
                if let Some((_, pinned)) = core_vault::offered_pins(offer).filter(|(named, _)| named == key) {
                    if !found.contains(&pinned.pins) {
                        found.push(pinned.pins);
                    }
                }
            }
        }
        (found.len() == 1).then(|| found.remove(0))
    }

    /// The verdict of `raise` on a machine that holds the base, the steps among its ancestors and itself.
    fn verdict_on_its_own_ancestry(&self, raise: &SignedAct) -> Option<Verdict> {
        let all = Ancestry::of(self.base.iter().chain(self.steps.iter().map(|(_, s)| s)));
        let mut m = TestMachine::new(&self.tables, false);
        m.take_all(&self.base);
        for (_, step) in self.steps.iter().filter(|(_, s)| all.is_ancestor(&s.id(), &raise.id())) {
            arrive(&mut m, step);
        }
        arrive(&mut m, raise);
        log::verdict(&m.view(), &raise.id())
    }
}

impl World {
    /// THE DEFAULT BUILD'S SENTENCE (the switch's join, run 10): the world walked on the tables of a build that keeps
    /// the raise closed, its acts signed where it was allowed. In every order of arrival, after each arrival and after
    /// folding again: no act that asks line 2 counts, the line a seal is handed is 1, and no key watched but the root
    /// holds pins; and every order ends with the same verdicts and pins.
    fn walk_default(&self) -> Result<Walked, String> {
        let tables = super::raise_gate::default_tables();
        let all: Vec<&SignedAct> = self.base.iter().chain(self.steps.iter().map(|(_, s)| s)).collect();
        let check = |m: &TestMachine| -> Result<(), String> {
            if let Some(raise) = all.iter().find(|s| raises(s) && log::verdict(&m.view(), &s.id()) == Some(Verdict::Counted)) {
                return Err(format!("`{}` asks line 2 and counts under the default build", self.name_of(&raise.id())));
            }
            let line = core_secret::policy::line_asked(&m.read().crypto_policy().value).unwrap_or(core_secret::SIGNATURE_FORMAT);
            if line != core_secret::SIGNATURE_FORMAT {
                return Err(format!("line {line} is in force under the default build"));
            }
            let root = m.folded.vault.root().map(|r| r.key);
            match self.keys.iter().find(|key| Some(**key) != root && m.folded.vault.pins_of(key).is_some()) {
                Some(key) => Err(format!("the key {} holds pins under the default build", key.id())),
                None => Ok(()),
            }
        };
        let mut walked = Walked::default();
        let mut ends = None;
        for order in orders(self.steps.len()) {
            walked.sequences += 1;
            let mut m = TestMachine::new(&tables, false);
            m.take_all(&self.base);
            for n in 0..order.len() {
                arrive(&mut m, &self.steps[order[n]].1);
                walked.states += 1;
                let at = || format!("world {} under the default build, arrival order {:?}", self.name, order[..=n].iter().map(|i| self.steps[*i].0).collect::<Vec<_>>());
                check(&m).map_err(|e| format!("{e} ({})", at()))?;
                let before = self.facts(&m);
                let again = refold(&m.read(), 0).expect("the log folds again");
                m.apply(vec![again], vec![]);
                if self.facts(&m) != before {
                    return Err(format!("folding again changed a verdict or a pin ({})", at()));
                }
                check(&m).map_err(|e| format!("{e}, after folding again ({})", at()))?;
            }
            let end = self.facts(&m);
            match &ends {
                None => ends = Some(end),
                Some(first) if *first != end => return Err(format!("world {}: two orders of arrival end apart under the default build ({order:?})", self.name)),
                Some(_) => {}
            }
        }
        Ok(walked)
    }
}

fn some(pins: &Option<PostQuantumPins>) -> &'static str {
    if pins.is_some() { "some" } else { "no" }
}

/// The enrolment of the kept key `key` for `person`, with the key's own proof of possession.
fn enrolment_of(a: &StartA, key: &KeyHandle, person: PersonId) -> Vec<u8> {
    let key_pub = a.s.ks.public(key).expect("a key of this test");
    let possession = a.s.ks.sign(key, PURPOSE_KEY_POSSESSION, &possession_message(Some(a.vault), person, key_pub, KeyClass::Device)).expect("sign");
    bytes(&KeyEnrolment { person, key: key_pub, class: KeyClass::Device, possession: Some(possession) })
}

/// S1, the first HIGH's third way (a binding signed on another machine or by an older build, which no door of the
/// Gate's met): line 2 stands; the kit offers a new key's pins and enrols it on its offer, and beside it the root, the
/// Owner's own key, enrols another key with no offer.
fn bindings_under_line_2() -> World {
    let (m, mut a, _, base) = super::enrolment_pins::raised_by_the_pinned_root();
    let heads = log::heads(&m.view());
    let ((offering, offering_pub), (plain, plain_pub)) = (a.s.key(), a.s.key());
    let offer = offered(&a, &offering);
    let offer = as_the_kit(&mut a, KIND_SIGNER_PINNED, offer, heads.clone());
    let enrol = enrolment_of(&a, &offering, first_person());
    let on_its_offer = as_the_kit(&mut a, KIND_KEY_ENROLLED, enrol, vec![offer.id()]);
    let root = a.owner;
    let unpinned = a.s.sign(&root, a.vault, KIND_KEY_ENROLLED, enrolment_of(&a, &plain, first_person()), heads);
    World {
        name: "bindings under line 2",
        tables: super::policy_line::policy_tables(),
        base,
        steps: vec![("the kit offers K1's pins", offer), ("the kit enrols K1 on its offer", on_its_offer), ("the root enrols K2 with no pins", unpinned)],
        keys: vec![offering_pub, plain_pub]
    }
}

/// S2, the second HIGH: X, who holds a recovery root here (and K's classical key, the threat pins exist for), offers
/// pins for K and vouches for them by a hold of a way back for X's own person that names K; then the Owner's kit
/// enrols K for the Owner with no offer of its own, on top of X's acts.
fn an_offer_vouched_by_another_act() -> World {
    let tables = machine_tables();
    let mut m = TestMachine::new(&tables, false);
    let mut a = start_a(&m);
    m.take_all(&a.acts);
    let mut base = a.acts.clone();
    let x = PersonId::of(&[b"a person who holds a recovery root"]);
    let admitted = Admitted { person: x, kind: PersonKind::Human, invitation: None, rooting: false, first: false };
    let admit = a.s.next(&m, &a.owner, a.vault, KIND_PERSON_ADMITTED, bytes(&admitted));
    assert_eq!(m.take(&admit), FoldOutcome::Counted);
    let (first, _, first_key) = enrolment(&mut a, x);
    let first_key = a.s.next(&m, &a.owner, a.vault, KIND_KEY_ENROLLED, first_key);
    assert_eq!(m.take(&first_key), FoldOutcome::Counted);
    let ((root, root_pub), (_, kit_pub)) = (a.s.key(), a.s.key());
    let possession = a.s.ks.sign(&root, PURPOSE_KEY_POSSESSION, &possession_message(Some(a.vault), x, root_pub, KeyClass::RecoveryRoot)).expect("sign");
    let set = people_acts::RecoveryRootSet { person: x, root: root_pub, possession: Some(possession), anchor: kit_pub };
    let set = a.s.next(&m, &first, a.vault, people_acts::KIND_RECOVERY_ROOT_SET, bytes(&set));
    assert_eq!(m.take(&set), FoldOutcome::Counted);
    base.extend([admit, first_key, set]);
    let (k, k_pub) = a.s.key();
    let offer = PinOffered { pinned: core_vault::signer_pinned(&a.s.ks, &k, a.vault).expect("K's keys"), key: k_pub };
    let offer = a.s.next(&m, &root, a.vault, KIND_SIGNER_PINNED, bytes(&offer));
    let at = Moment(10 + a.s.seq.get(&root_pub).copied().unwrap_or(0) + 1);
    let possession = a.s.ks.sign(&k, PURPOSE_KEY_POSSESSION, &possession_message(Some(a.vault), x, k_pub, KeyClass::Device)).expect("sign");
    let settles = m.folded.machine.first_machine().expect("the machine at the root").0;
    let hold = people_acts::WayBackHeld { person: x, new_key: k_pub, class: KeyClass::Device, possession, remove: vec![], ends_at: at, settles };
    let hold = a.s.sign(&root, a.vault, people_acts::KIND_WAY_BACK_HELD, bytes(&hold), vec![offer.id()]);
    let enrol = enrolment_of(&a, &k, first_person());
    let enrol = as_the_kit(&mut a, KIND_KEY_ENROLLED, enrol, vec![hold.id()]);
    World {
        name: "an offer vouched by another act",
        tables,
        base,
        steps: vec![("X offers pins for K", offer), ("X holds a way back naming K", hold), ("the Owner's kit enrols K with no offer", enrol)],
        keys: vec![k_pub]
    }
}

/// S3, the first MED: the Owner's key K is bound by two acts on two branches (the kit's, on its own offer of K's pins
/// when `kit_offers`, and the root's with none), and a second Owner raises the line on top of the kit's only. Gives the
/// world and the two bindings.
fn two_bindings_of_one_key(kit_offers: bool) -> (World, ActId, ActId) {
    let tables = super::policy_line::policy_tables();
    let mut m = TestMachine::new(&tables, false);
    let mut a = start_a(&m);
    m.take_all(&a.acts);
    root_pinned(&mut a, &mut m);
    let second = an_owner_key_pinned_at_its_enrolment(&mut a, &mut m, PersonId::of(&[b"a second Owner"]));
    let base = held_in_order(&m);
    let heads = log::heads(&m.view());
    let (k, k_pub) = a.s.key();
    let mut steps = Vec::new();
    let mut on = heads.clone();
    if kit_offers {
        let offer = offered(&a, &k);
        let offer = as_the_kit(&mut a, KIND_SIGNER_PINNED, offer, heads.clone());
        on = vec![offer.id()];
        steps.push(("the kit offers K's pins", offer));
    }
    let enrol = enrolment_of(&a, &k, first_person());
    let by_the_kit = as_the_kit(&mut a, KIND_KEY_ENROLLED, enrol, on);
    let root = a.owner;
    let by_the_root = a.s.sign(&root, a.vault, KIND_KEY_ENROLLED, enrolment_of(&a, &k, first_person()), heads);
    let raised = dual_act(&mut a, &second, &raise(), &[], vec![by_the_kit.id()]);
    let (one, two) = (by_the_kit.id(), by_the_root.id());
    let world = World {
        name: "two bindings of one key",
        tables,
        base,
        steps: steps.into_iter().chain([("the kit binds K", by_the_kit), ("the root binds K", by_the_root), ("the second Owner raises on the kit's binding", raised)]).collect(),
        keys: vec![k_pub]
    };
    (world, one, two)
}

/// S1 and S2 on a way back (the first HIGH's second way): line 2 stands; the Owner's recovery root holds a way back
/// for a new key K (on top of K's offer of its pins when `offer`), the machine at the root ends the hold as landed
/// and lands K. With the offer the landing binds K pinned (the hold it lands vouched for the offer); without, the
/// landing binds an owner key with no pins and counts for nothing.
fn a_way_back_under_line_2(offer: bool) -> World {
    let tables = machine_tables();
    let mut m = TestMachine::new(&tables, false);
    let mut a = start_a(&m);
    m.take_all(&a.acts);
    let mut base = a.acts.clone();
    base.push(root_pinned(&mut a, &mut m));
    let root = a.owner;
    let raised = dual_act(&mut a, &root, &raise(), &[], log::heads(&m.view()));
    assert_eq!(m.take(&raised), FoldOutcome::Counted, "the pinned root, the one Owner's key, raises the line");
    base.push(raised);
    let (k, k_pub) = a.s.key();
    let recovery = a.recovery;
    let mut steps = Vec::new();
    let mut parents = log::heads(&m.view());
    if offer {
        let offered = PinOffered { pinned: core_vault::signer_pinned(&a.s.ks, &k, a.vault).expect("K's keys"), key: k_pub };
        let offered = a.s.sign(&recovery, a.vault, KIND_SIGNER_PINNED, bytes(&offered), parents);
        parents = vec![offered.id()];
        steps.push(("the recovery root offers K's pins", offered));
    }
    let at = Moment(10 + a.s.seq.get(&a.recovery_pub).copied().unwrap_or(0) + 1);
    let possession = a.s.ks.sign(&k, PURPOSE_KEY_POSSESSION, &possession_message(Some(a.vault), first_person(), k_pub, KeyClass::Device)).expect("sign");
    let settles = m.folded.machine.first_machine().expect("the machine at the root").0;
    let hold = people_acts::WayBackHeld { person: first_person(), new_key: k_pub, class: KeyClass::Device, possession, remove: vec![], ends_at: at, settles };
    let hold = a.s.sign(&recovery, a.vault, people_acts::KIND_WAY_BACK_HELD, bytes(&hold), parents);
    let machine = a.machine;
    let end = people_acts::WayBackEnd { hold: hold.id(), how: people_acts::HowEnded::Landed };
    let end = signed_at(&mut a, &machine, people_acts::KIND_WAY_BACK_ENDED, bytes(&end), vec![hold.id()], at);
    let enrol = enrolment_of(&a, &k, first_person());
    let landing = signed_at(&mut a, &machine, KIND_KEY_ENROLLED, enrol, vec![end.id()], at);
    steps.extend([("the recovery root holds a way back for K", hold), ("the machine ends the hold, landed", end), ("the machine lands K", landing)]);
    World { name: if offer { "a way back with K's pins" } else { "a way back with no pins" }, tables, base, steps, keys: vec![k_pub] }
}

#[test]
fn s1_s2_a_way_back_lands_an_owner_key_only_with_the_pins_its_hold_vouched_for_in_any_order() {
    let mut walked = Walked::default();
    for offer in [true, false] {
        let world = a_way_back_under_line_2(offer);
        let landing = world.steps.last().expect("the landing").1.id();
        let k = world.keys[0];
        walked += world.walk().unwrap_or_else(|e| panic!("{e}"));
        let mut m = TestMachine::new(&world.tables, false);
        m.take_all(&world.base);
        world.steps.iter().for_each(|(_, step)| arrive(&mut m, step));
        let verdict = log::verdict(&m.view(), &landing);
        match offer {
            true => assert!(verdict == Some(Verdict::Counted) && m.folded.vault.pins_of(&k).is_some(), "the landing binds K pinned: {verdict:?}"),
            false => assert_eq!(verdict, Some(Verdict::CountsForNothing(core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED)), "a landing with no pins under line 2"),
        }
    }
    eprintln!("the order machine, a way back: {} sequences, {} states", walked.sequences, walked.states);
}

/// An act of `key` stamped `at` (a settling machine's end and landing, at or after the end of the wait).
fn signed_at(a: &mut StartA, key: &KeyHandle, kind: Name, payload: Vec<u8>, parents: Vec<ActId>, at: Moment) -> SignedAct {
    let signer = a.s.ks.public(key).expect("a key of this test");
    let seq = a.s.seq.entry(signer).or_insert(0);
    *seq += 1;
    let body = ActBody { vault: Some(a.vault), kind, payload, signer, seq: *seq, parents, at, actor: None };
    SignedAct::sign(body, &a.s.ks, key).expect("the keystore signs")
}

/// Every act `m` holds, parents first.
fn held_in_order(m: &TestMachine) -> Vec<SignedAct> {
    let held = log::acts(&m.view());
    core_vault::fold_order(held.iter(), &BTreeSet::new()).acts.iter().filter_map(|id| held.iter().find(|a| a.id() == *id).cloned()).collect()
}

/// S1 for a give of the Owner's role: a second Owner whose kit bound a key of owner grade with no pins has the
/// Owner's role taken back; the root raises the line (that key is no Owner's then); the root gives the role again.
fn an_owners_grant_given_again_under_line_2() -> World {
    let tables = super::policy_line::policy_tables();
    let mut m = TestMachine::new(&tables, false);
    let mut a = start_a(&m);
    m.take_all(&a.acts);
    root_pinned(&mut a, &mut m);
    let q = PersonId::of(&[b"an Owner whose key holds no pins"]);
    let admitted = Admitted { person: q, kind: PersonKind::Human, invitation: None, rooting: false, first: false };
    let admit = a.s.next(&m, &a.owner, a.vault, KIND_PERSON_ADMITTED, bytes(&admitted));
    assert_eq!(m.take(&admit), FoldOutcome::Counted);
    let (key, give, _) = made_an_owner_with_an_owner_key(&mut a, &mut m, q);
    let key_pub = a.s.ks.public(&key).expect("a key of this test");
    let take = a.s.next(&m, &a.owner, a.vault, grant_kinds::TAKE_BACK, grant_payload(&TakeBack { grant: GrantId::of(&[&give.id().0.to_stored()]) }));
    assert_eq!(m.take(&take), FoldOutcome::Counted, "the Owner's role taken back");
    let root = a.owner;
    let raised = dual_act(&mut a, &root, &raise(), &[], log::heads(&m.view()));
    assert_eq!(m.take(&raised), FoldOutcome::Counted, "the raise asks no key of a person who is no Owner");
    let role = Give { holder: Holder::person(q), role: Some(core_grant::roles::OWNER), powers: BTreeSet::new(), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
    let again = a.s.next(&m, &root, a.vault, grant_kinds::GIVE, grant_payload(&role));
    World { name: "an Owner's Grant given again", tables, base: held_in_order(&m), steps: vec![("the root gives the Owner's role again", again)], keys: vec![key_pub] }
}

#[test]
fn s1_the_owners_grant_is_not_given_to_a_person_with_an_unpinned_owner_key_under_line_2() {
    let world = an_owners_grant_given_again_under_line_2();
    let again = world.steps[0].1.id();
    let walked = world.walk().unwrap_or_else(|e| panic!("{e}"));
    let mut m = TestMachine::new(&world.tables, false);
    m.take_all(&world.base);
    arrive(&mut m, &world.steps[0].1);
    assert_eq!(log::verdict(&m.view(), &again), Some(Verdict::CountsForNothing(core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED)));
    eprintln!("the order machine, a give: {} sequences, {} states", walked.sequences, walked.states);
}

#[test]
fn s1_no_owner_key_is_bound_unpinned_under_line_2_in_any_order() {
    let walked = bindings_under_line_2().walk().unwrap_or_else(|e| panic!("{e}"));
    eprintln!("the order machine, S1: {} sequences, {} states", walked.sequences, walked.states);
}

#[test]
fn s2_only_the_offer_the_binding_vouched_for_pins_in_any_order() {
    let walked = an_offer_vouched_by_another_act().walk().unwrap_or_else(|e| panic!("{e}"));
    eprintln!("the order machine, S2: {} sequences, {} states", walked.sequences, walked.states);
}

/// Vault's order breaks the tie of the two bindings by act id, new with each run: each world (the kit's binding on its
/// own offer of K's pins, and with none) is walked until each binding has come first once.
#[test]
fn s3_a_raise_on_one_of_two_bindings_of_a_key_reads_as_on_its_own_ancestry_in_any_order() {
    let mut walked = Walked::default();
    for kit_offers in [false, true] {
        let mut firsts = (false, false);
        for _ in 0..64 {
            let (world, one, two) = two_bindings_of_one_key(kit_offers);
            walked += world.walk().unwrap_or_else(|e| panic!("{e}"));
            firsts = (firsts.0 || one < two, firsts.1 || two < one);
            if firsts.0 && firsts.1 {
                break;
            }
        }
        assert!(firsts.0 && firsts.1, "64 runs met only one order of the two bindings");
    }
    eprintln!("the order machine, S3: {} sequences, {} states", walked.sequences, walked.states);
}

/// THE DEFAULT BUILD'S MACHINE (the switch's join, run 10, piece 3): every world of the machine, its acts signed
/// where the raise was allowed, walked on a build that keeps it closed: no world reaches line 2, and every machine
/// agrees on that in every order. The pin line's sentences S1 to S3 are walked above with the raise allowed.
#[test]
fn under_the_default_build_no_world_reaches_line_2_and_every_order_agrees() {
    let worlds = [
        bindings_under_line_2(),
        an_offer_vouched_by_another_act(),
        two_bindings_of_one_key(false).0,
        two_bindings_of_one_key(true).0,
        a_way_back_under_line_2(false),
        a_way_back_under_line_2(true),
        an_owners_grant_given_again_under_line_2(),
    ];
    let mut walked = Walked::default();
    for world in &worlds {
        walked += world.walk_default().unwrap_or_else(|e| panic!("{e}"));
    }
    eprintln!("the order machine under the default build: {} worlds, {} sequences, {} states", worlds.len(), walked.sequences, walked.states);
}

/// The invitee's accept carries its key's own pins (S1 and S2 for the accept, piece 1a): under line 2 an accept that
/// brings the new key's own proof of its post-quantum keys pins the key AT the accept; one that brings another key's
/// proof counts (the invitee's key is no Owner's: a fresh invitee is no Owner as the fold knows the Grants) and pins
/// nothing.
#[test]
fn an_invitees_accept_pins_its_key_by_its_own_proof_alone_under_line_2() {
    for own in [true, false] {
        let (mut m, mut a, _, _) = super::enrolment_pins::raised_by_the_pinned_root();
        let owner = a.owner;
        let invitation = invite_by_link(&mut m, &mut a, &owner, 1);
        let (new, new_pub, plain) = invitee_accept(&m, &mut a, invitation);
        let prover = if own { new } else { a.s.key().0 };
        let pinned = core_vault::signer_pinned(&a.s.ks, &prover, a.vault).expect("the prover's keys");
        let accepted = people_acts::InviteeAcceptedPinned { accepted: plain.read().expect("People's payload"), pinned };
        a.s.seq.insert(new_pub, 0);
        let accept = a.s.next(&m, &new, a.vault, people_acts::KIND_INVITEE_ACCEPTED, bytes(&accepted));
        assert_eq!(m.take(&accept), FoldOutcome::Counted, "the accept binds the invitee's key");
        assert_eq!(m.folded.people.key_bound_by(&new_pub), Some(accept.id()));
        match own {
            true => assert_eq!(m.folded.vault.pinned_by(&new_pub.id()), Some(accept.id()), "its own proof pins it at the accept"),
            false => assert!(m.folded.vault.pins_of(&new_pub).is_none(), "another key's proof pins nothing"),
        }
    }
}
