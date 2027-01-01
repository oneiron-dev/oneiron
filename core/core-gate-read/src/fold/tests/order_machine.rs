//! Each arrival prefix is a machine. Compare its verdicts and pins before and after
//! a refold, and compare every raise with a replay of just its own ancestors.
use super::enrolment_pins::raise;
use super::policy_line::{dual_act, root_pinned};
use super::*;
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_vault::part::{KIND_SIGNER_PINNED, PinOffered, PostQuantumPins};

fn machine_tables() -> Arc<Tables> {
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    let wait = KeyDecl::new(
        people_acts::RECOVERY_WAIT,
        Value::Int(0),
        Value::Int(259_200_000),
        CompareRule::LargerIsStricter,
    )
    .risky();
    core.keys = vec![core_secret::policy::key(), wait];
    let mut tables = core_pack::put_together_with(
        &core,
        &[],
        &core_secret::policy::supplied_rules_by_verdict(),
    )
    .expect("the core with the policy's key and the wait");
    tables.line_raise_allowed = true;
    Arc::new(tables)
}

struct World {
    name: &'static str,
    tables: Arc<Tables>,
    base: Vec<SignedAct>,
    steps: Vec<(&'static str, SignedAct)>,
    keys: Vec<PublicKey>,
}

fn raises(act: &SignedAct) -> bool {
    crate::crypto_policy::policy_values_written(&act.body.kind, &act.body.payload)
        .iter()
        .filter_map(core_secret::policy::line_asked)
        .any(|line| line >= core_secret::SIGNATURE_FORMAT_DUAL)
}

impl World {
    fn act(&self, id: &ActId) -> Option<&SignedAct> {
        self.base
            .iter()
            .chain(self.steps.iter().map(|(_, s)| s))
            .find(|a| a.id() == *id)
    }

    fn name_of(&self, id: &ActId) -> String {
        self.steps
            .iter()
            .find(|(_, s)| s.id() == *id)
            .map_or_else(|| "an act of the base".to_string(), |(n, _)| n.to_string())
    }

    fn walk(&self) {
        let mut reference = BTreeMap::new();
        let mut states = 0;
        for order in orders(self.steps.len()) {
            let mut m = TestMachine::new(&self.tables, false);
            m.take_all(&self.base);
            for (n, &i) in order.iter().enumerate() {
                arrive(&mut m, &self.steps[i].1);
                states += 1;
                let prefix = &order[..=n];
                let check = |m: &TestMachine, reference: &mut _| {
                    self.sentences(m, reference)
                        .unwrap_or_else(|e| panic!("{} {prefix:?}: {e}", self.name))
                };
                check(&m, &mut reference);
                let before = self.facts(&m);
                let again = refold(&m.read(), 0).unwrap();
                m.apply(vec![again], vec![]);
                assert!(
                    self.facts(&m) == before,
                    "{} {prefix:?}: refolding changed a verdict or pin",
                    self.name
                );
                check(&m, &mut reference);
            }
        }
        assert_eq!(
            states,
            self.steps.len() * (1..=self.steps.len()).product::<usize>()
        );
    }

    fn facts(
        &self,
        m: &TestMachine,
    ) -> (Vec<Option<Verdict>>, Vec<Option<core_secret::SignerKeys>>) {
        let verdicts = self
            .steps
            .iter()
            .map(|(_, s)| log::verdict(&m.view(), &s.id()))
            .collect();
        (
            verdicts,
            self.keys
                .iter()
                .map(|k| m.folded.vault.pins_of(k))
                .collect(),
        )
    }

    fn sentences(
        &self,
        m: &TestMachine,
        reference: &mut BTreeMap<ActId, Option<Verdict>>,
    ) -> Result<(), String> {
        let (f, view) = (&m.folded, m.view());
        let ancestry = &f.values.ancestry;
        let counted = |id: &ActId| log::verdict(&view, id) == Some(Verdict::Counted);
        let line_2 = |id: &ActId| {
            self.base
                .iter()
                .chain(self.steps.iter().map(|(_, s)| s))
                .any(|s| raises(s) && counted(&s.id()) && ancestry.is_ancestor(&s.id(), id))
        };
        let pinned_at = |key: &PublicKey, id: &ActId| {
            f.vault.pins_of(key).is_some()
                && f.vault
                    .pinned_by(&key.id())
                    .is_some_and(|by| by == *id || ancestry.is_ancestor(&by, id))
        };
        for key in &self.keys {
            let pins = f.vault.pins_of(key).and_then(|k| PostQuantumPins::of(&k));
            let Some(bound) = f.people.key_bound_by(key) else {
                if pins.is_some() {
                    return Err("S2: a key no act binds holds pins".into());
                }
                continue;
            };
            let owner_grade = f
                .people
                .key_record(key)
                .is_some_and(|r| r.owner_grade && r.class != KeyClass::RecoveryRoot);
            if owner_grade && line_2(&bound) && !pinned_at(key, &bound) {
                return Err(format!(
                    "S1: `{}` binds an owner-grade key with no pins while line 2 stands, and counts",
                    self.name_of(&bound)
                ));
            }
            let expected = self.pins_vouched_by_the_binding(m, key, &bound);
            if pins != expected {
                return Err(format!(
                    "S2: the key bound by `{}` holds {} pins, its binding vouched for {}",
                    self.name_of(&bound),
                    some(&pins),
                    some(&expected)
                ));
            }
        }
        for (name, give) in self
            .steps
            .iter()
            .filter(|(_, s)| s.body.kind == grant_kinds::GIVE && counted(&s.id()))
        {
            let g = give.read::<Give>().expect("a valid grant");
            let Some(person) = core_grant::HolderPerson::as_person(&g.holder)
                .filter(|_| g.role == Some(core_grant::roles::OWNER))
            else {
                continue;
            };
            let bound_before = |k: &PublicKey| {
                f.people
                    .key_bound_by(k)
                    .is_some_and(|b| ancestry.is_ancestor(&b, &give.id()))
            };
            let unpinned = f.people.roster_keys_of(&person).into_iter().filter(|k| {
                bound_before(k)
                    && f.people.key_record(k).is_some_and(|r| {
                        r.owner_grade
                            && r.class != KeyClass::RecoveryRoot
                            && r.state == core_people::KeyState::With
                    })
            });
            if let Some(key) = unpinned
                .into_iter()
                .find(|k| !pinned_at(k, &give.id()))
                .filter(|_| line_2(&give.id()))
            {
                return Err(format!(
                    "S1: `{name}` gives the Owner's Grant to a person whose key {} holds no pins while line 2 stands, and counts",
                    key.id()
                ));
            }
        }
        for (name, raise) in self.steps.iter().filter(|(_, s)| raises(s)) {
            let Some(here) = log::verdict(&view, &raise.id()) else {
                continue;
            };
            let own = reference
                .entry(raise.id())
                .or_insert_with(|| self.verdict_on_its_own_ancestry(raise))
                .clone();
            if Some(&here) != own.as_ref() {
                return Err(format!(
                    "S3: `{name}` reads {here:?} here and {own:?} on a machine that holds only its ancestors"
                ));
            }
        }
        Ok(())
    }

    fn pins_vouched_by_the_binding(
        &self,
        m: &TestMachine,
        key: &PublicKey,
        bound: &ActId,
    ) -> Option<PostQuantumPins> {
        let binding = self.act(bound)?;
        let mut vouchers = vec![binding];
        if binding.body.kind == people_acts::KIND_HUMAN_BINDING {
            vouchers.extend(
                m.folded
                    .people
                    .key_standing_acts(key)
                    .0
                    .and_then(|e| self.act(&e)),
            );
        }
        if let (Some(person), Some(settler)) = (
            m.folded.people.person_of_key(key),
            m.folded.machine.machine_of_key(&binding.body.signer),
        ) {
            vouchers.extend(
                m.folded
                    .people
                    .hold_landed_for(key, &person, &binding.body.parents, settler.0)
                    .and_then(|hold| self.act(&hold)),
            );
        }
        let mut found: Vec<PostQuantumPins> = Vec::new();
        for voucher in vouchers {
            for parent in &voucher.body.parents {
                let Some(offer) = self.act(parent).filter(|o| {
                    o.body.signer == voucher.body.signer
                        && log::verdict(&m.view(), parent) == Some(Verdict::Counted)
                }) else {
                    continue;
                };
                if let Some((_, pinned)) =
                    core_vault::offered_pins(offer).filter(|(named, _)| named == key)
                {
                    if !found.contains(&pinned.pins) {
                        found.push(pinned.pins);
                    }
                }
            }
        }
        (found.len() == 1).then(|| found.remove(0))
    }

    fn verdict_on_its_own_ancestry(&self, raise: &SignedAct) -> Option<Verdict> {
        let all = Ancestry::of(self.base.iter().chain(self.steps.iter().map(|(_, s)| s)));
        let mut m = TestMachine::new(&self.tables, false);
        m.take_all(&self.base);
        for (_, step) in self
            .steps
            .iter()
            .filter(|(_, s)| all.is_ancestor(&s.id(), &raise.id()))
        {
            arrive(&mut m, step);
        }
        arrive(&mut m, raise);
        log::verdict(&m.view(), &raise.id())
    }
}

fn some(pins: &Option<PostQuantumPins>) -> &'static str {
    if pins.is_some() { "some" } else { "no" }
}

pub(super) fn check_raise(
    base: Vec<SignedAct>,
    raise: SignedAct,
    beside: SignedAct,
    key: PublicKey,
) {
    World {
        name: "line raise racing a lower policy",
        tables: super::policy_line::policy_tables(),
        base,
        steps: vec![("raise", raise), ("beside", beside)],
        keys: vec![key],
    }
    .walk()
}

fn an_offer_vouched_by_another_act() -> World {
    let tables = machine_tables();

    let (mut m, mut a) = rooted(&tables);
    let mut base = a.acts.clone();
    let x = PersonId::of(&[b"a person who holds a recovery root"]);

    let admit = a.admit(&mut m, x, PersonKind::Human);
    let (first, first_key) = a.enrol(&mut m, x);
    let (kit, set) = Kit::install(&mut a, &mut m, x, first);
    let (root, root_pub) = (kit.root, kit.public);
    base.extend([admit, first_key, set]);
    let (k, k_pub) = a.s.key();
    let offer = PinOffered {
        pinned: core_vault::signer_pinned(&a.s.ks, &k, a.vault).expect("K's keys"),
        key: k_pub,
    };
    let offer =
        a.s.next(&m, &root, a.vault, KIND_SIGNER_PINNED, bytes(&offer));
    let at = Moment(10 + a.s.seq.get(&root_pub).copied().unwrap_or(0) + 1);
    let possession = a.s.possession(&k, a.vault, x, KeyClass::Device);
    let settles = m
        .folded
        .machine
        .first_machine()
        .expect("the machine at the root")
        .0;
    let hold = people_acts::WayBackHeld {
        person: x,
        new_key: k_pub,
        class: KeyClass::Device,
        possession,
        remove: vec![],
        ends_at: at,
        settles,
    };
    let hold = a.s.sign(
        &root,
        a.vault,
        people_acts::KIND_WAY_BACK_HELD,
        bytes(&hold),
        vec![offer.id()],
    );
    let enrol = a.s.device(a.vault, first_person(), &k);
    let enrol = as_the_kit(&mut a, KIND_KEY_ENROLLED, enrol, vec![hold.id()]);
    World {
        name: "an offer vouched by another act",
        tables,
        base,
        steps: vec![
            ("X offers pins for K", offer),
            ("X holds a way back naming K", hold),
            ("the Owner's kit enrols K with no offer", enrol),
        ],
        keys: vec![k_pub],
    }
}

fn held_in_order(m: &TestMachine) -> Vec<SignedAct> {
    let held = log::acts(&m.view());
    core_vault::fold_order(held.iter(), &BTreeSet::new())
        .acts
        .iter()
        .filter_map(|id| held.iter().find(|a| a.id() == *id).cloned())
        .collect()
}

fn an_owners_grant_given_again_under_line_2() -> World {
    let tables = super::policy_line::policy_tables();

    let (mut m, mut a) = rooted(&tables);
    root_pinned(&mut a, &mut m);
    let q = PersonId::of(&[b"an Owner whose key holds no pins"]);

    a.admit(&mut m, q, PersonKind::Human);
    let (key, give, _) = made_an_owner_with_an_owner_key(&mut a, &mut m, q);
    let key_pub = a.s.ks.public(&key).expect("a key of this test");

    a.submit(&mut m, grant_kinds::TAKE_BACK, revoke_grant(give.id()));
    let root = a.owner;
    let raised = dual_act(&mut a, &root, &raise(), &[], log::heads(&m.view()));
    assert_eq!(
        m.take(&raised),
        FoldOutcome::Counted,
        "the raise asks no key of a person who is no Owner"
    );

    let role = owner_role(q);
    let again =
        a.s.next(&m, &root, a.vault, grant_kinds::GIVE, grant_payload(&role));
    World {
        name: "an Owner's Grant given again",
        tables,
        base: held_in_order(&m),
        steps: vec![("the root gives the Owner's role again", again)],
        keys: vec![key_pub],
    }
}

#[test]
fn s1_the_owners_grant_is_not_given_to_a_person_with_an_unpinned_owner_key_under_line_2() {
    let world = an_owners_grant_given_again_under_line_2();

    world.walk();
    let again = &world.steps[0].1;
    let mut m = TestMachine::new(&world.tables, false);
    m.take_all(&world.base);
    arrive(&mut m, again);
    assert_eq!(
        log::verdict(&m.view(), &again.id()),
        Some(Verdict::CountsForNothing(
            core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED
        ))
    );
}

#[test]
fn s2_only_the_offer_the_binding_vouched_for_pins_in_any_order() {
    an_offer_vouched_by_another_act().walk();
}

#[test]
fn an_owner_key_is_not_bound_unpinned_while_line_2_stands() {
    let (mut m, mut a, _) = super::enrolment_pins::raised_by_the_pinned_root();
    let (key, key_pub) = a.s.key();
    let root = a.owner;
    let bind = a.s.sign(
        &root,
        a.vault,
        KIND_KEY_ENROLLED,
        a.s.device(a.vault, first_person(), &key),
        log::heads(&m.view()),
    );
    m.take(&bind);
    assert_eq!(
        log::verdict(&m.view(), &bind.id()),
        Some(Verdict::CountsForNothing(
            core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED
        )),
        "the binding counts for nothing"
    );
    assert_eq!(
        m.folded.people.person_of_key(&key_pub),
        None,
        "the unpinned owner key is not bound"
    );
}
