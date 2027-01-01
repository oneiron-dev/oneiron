use super::*;
use crate::fold::{
    FoldOutcome, fold_one,
    tests::{Signers, TestMachine, admission, bytes, in_both_orders_of, make_room, start_thread},
};
use crate::folded::FoldContext;
use crate::types::{CoreFacts, Times};
use core_base::fingerprint::Purpose;
use core_decls::grant::{EndChoice, powers, roles};
use core_decls::setting::Loss;
use core_grant::fold::{FirstGrants, Give, act_kinds as grant_kinds, payload as grant_payload};
use core_grant::{
    ActPowerBasis, ActPowerBinding, ActPowerSource, GrantKind, Reach, RolePowerCell,
    RolePowerChange,
};
use core_machine::MachineId;
use core_pack::put_together;
use core_pack_api::{Declaration, Undo, VerbDecl, Version};
use core_people::PersonKind;
use core_people::acts::{Admitted, KIND_KEY_ENROLLED, KIND_PERSON_ADMITTED, KeyClass};
use core_project::{ProjectId, Revision, RevisionKind, Seats, SignedRevision, Slice};
use core_rows::replica::CopyState;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::Batch;
use core_secret::KeyHandle;
use core_setting::{ACT_MOVE_MARK, ACT_SET, MarkMove, SettingActPayload, SlotWrite};
use core_vault::{SignedAct, VaultId, log::Verdict};
use std::sync::Arc;
const P: Purpose = Purpose::new("test.gate_read.old_powers");

fn tid(label: &str) -> Id {
    Id::of(P, &[label.as_bytes()])
}

fn world() -> Place {
    Place::whole_world(tid("world"))
}

fn verb_decl(name: &'static str, effect: Name) -> VerbDecl {
    VerbDecl {
        losses: vec![Loss::SecretLeaving],
        ..VerbDecl::write(
            Name::new(name),
            Name::new("test.in"),
            Name::new("test.out"),
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[effect],
        )
    }
}

fn opening(verb: &str) -> KeyDecl {
    KeyDecl::new(
        owner_open_key(verb).unwrap(),
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
}

fn core_with_set_name() -> Declaration {
    let mut core = pack_decl("core", "machine.set_name");
    let effect = Name::new("machine.eff");
    core.keys.insert(
        0,
        KeyDecl::new(
            core_grant::KEY_ROLE_TABLE,
            core_grant::default_role_table(),
            Value::Map(BTreeMap::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    );
    // Only risky openings declared exactly at the vault can enable an act.
    for verb in ["machine.bad_normal", "machine.bad_place"] {
        core.verbs.push(verb_decl(verb, effect.clone()));
    }
    core.keys.push(opening("machine.bad_normal"));
    core.keys.push(
        opening("machine.bad_place")
            .at(&[PlaceKind::Vault, PlaceKind::Project])
            .risky(),
    );
    core
}

fn pack_decl(name: &'static str, verb: &'static str) -> Declaration {
    let mut d = Declaration::new(Name::new(name), Version::new(1, 0, 0));
    d.body = core_pack_api::BodyForm::Compiled;
    let (module, _) = verb.split_once('.').unwrap();
    let effect = Name::parse(&format!("{module}.eff")).unwrap();
    d.effects.push(core_pack_api::EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    d.verbs.push(verb_decl(verb, effect));
    d.keys.push(opening(verb).risky());
    d
}

fn core_with_set_name_and_scope_thread() -> Declaration {
    let mut d = core_with_set_name();
    d.verbs
        .push(verb_decl("scope.start_thread", Name::new("machine.eff")));
    d.keys.push(opening("scope.start_thread").risky());
    d
}

struct Bench {
    m: TestMachine,
    s: Signers,
    owner: PersonId,
    owner_key: KeyHandle,
    vault: VaultId,
}

impl Bench {
    fn new(extra_packs: &[Declaration]) -> Self {
        Self::new_with_core(core_with_set_name(), extra_packs)
    }

    // The legacy log roots without the recovery root and machine profile of normal start A.
    fn new_with_core(core: Declaration, extra_packs: &[Declaration]) -> Self {
        let tables = Arc::new(put_together(&core, extra_packs).unwrap());
        let mut m = TestMachine::with_defaults(&tables);
        let mut s = Signers::new();
        let (owner_key, owner_pub) = s.key();
        let owner = PersonId::of(&[b"owner"]);
        let chain = core_vault::start::start_a(&s.ks, &owner_key, [3; 32], Moment(10)).unwrap();
        let vault = chain.vault();
        s.seq.insert(owner_pub, 1);
        let mut acts = vec![chain.first().clone()];
        let admit = Admitted {
            person: owner,
            kind: PersonKind::Human,
            invitation: None,
            rooting: true,
            first: true,
        };
        for (kind, payload) in [
            (KIND_PERSON_ADMITTED, bytes(&admit)),
            (
                grant_kinds::FIRST_GRANTS,
                grant_payload(&FirstGrants::of_build(owner, vec![])),
            ),
            (KIND_KEY_ENROLLED, s.device(vault, owner, &owner_key)),
        ] {
            let parents = vec![acts.last().unwrap().id()];
            acts.push(s.sign(&owner_key, vault, kind, payload, parents));
        }
        assert_eq!(m.take_all(&acts), vec![FoldOutcome::Counted; 4]);
        Self {
            m,
            s,
            owner,
            owner_key,
            vault,
        }
    }

    fn heads(&self) -> Vec<ActId> {
        log::heads(&self.m.view())
    }

    fn sign(
        &mut self,
        key: KeyHandle,
        kind: Name,
        payload: Vec<u8>,
        parents: Vec<ActId>,
        at: u64,
    ) -> SignedAct {
        let signer = self.s.ks.public(&key).unwrap();
        let mut body = self.s.body(signer, self.vault, kind, payload, parents);
        body.at = Moment(at);
        SignedAct::sign(body, &self.s.ks, &key).unwrap()
    }

    #[track_caller]
    fn issue(&mut self, at: u64, kind: Name, payload: Vec<u8>) -> SignedAct {
        let act = self.sign(self.owner_key, kind, payload, self.heads(), at);
        assert_eq!(self.m.take(&act), FoldOutcome::Counted);
        act
    }

    fn admit_person(&mut self, label: &str) -> (PersonId, KeyHandle) {
        self.admit_person_kind(label, PersonKind::Human)
    }

    fn admit_person_kind(&mut self, label: &str, kind: PersonKind) -> (PersonId, KeyHandle) {
        let person = PersonId::of(&[label.as_bytes()]);
        let (key, _) = self.s.key();
        self.issue(50, KIND_PERSON_ADMITTED, admission(person, kind));
        self.issue(
            51,
            KIND_KEY_ENROLLED,
            self.s.device(self.vault, person, &key),
        );
        (person, key)
    }

    fn machine(&mut self, at: u64) -> MachineId {
        let (key, public) = self.s.key();
        let draft = core_machine::pairing::first_machine_draft(
            &self.s.ks,
            &key,
            self.vault,
            self.owner,
            core_machine::MachineClass::Yours,
        )
        .unwrap();
        self.issue(at, draft.kind, draft.payload);
        MachineId::of_key(&public)
    }

    fn give(&mut self, at: u64, give: Give) -> GrantId {
        let issued = self.issue(at, grant_kinds::GIVE, grant_payload(&give));
        GrantId::of(&[&issued.id().0.to_stored()])
    }

    fn power(&mut self, at: u64, person: PersonId, power: Name, kind: GrantKind) -> GrantId {
        self.give(
            at,
            Give::new(
                Holder::person(person),
                None,
                [power].into(),
                Reach::Vault,
                kind,
            ),
        )
    }

    fn role(&mut self, at: u64, person: PersonId, role: Name, reach: Reach) -> GrantId {
        self.give(
            at,
            Give::new(
                Holder::person(person),
                Some(role),
                BTreeSet::new(),
                reach,
                GrantKind::Ordinary,
            ),
        )
    }

    fn projects(&mut self, members: Vec<PersonId>) -> (Place, Place) {
        let parent = ProjectId::of(&[b"parent"]);
        let child = ProjectId::of(&[b"child"]);
        let place = |id: ProjectId| Place {
            project: Axis::One(id.0),
            ..world()
        };
        let mut batch = Batch::new();
        for (project, parents, at, room) in [
            (parent, vec![], 20, "parent-room"),
            (child, vec![parent], 21, "child-room"),
        ] {
            let revision = Revision {
                project,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(self.owner),
                    board: vec![self.owner],
                    members: members.clone(),
                    parents,
                }),
                goal: None,
                home_room: tid(room),
                place: place(project),
                slice: Slice::whole(),
                at: Moment(at),
            };
            let signed =
                SignedRevision::sign(revision, self.owner, &self.s.ks, &self.owner_key).unwrap();
            batch = batch.put(core_rows::store::Draft::of(
                core_project::read::revision_key(project, signed.id()),
                core_project::KIND_REVISION,
                place(project),
                &signed,
            ));
        }
        self.m.seed(batch);
        (place(parent), place(child))
    }

    fn rename(
        &mut self,
        key: KeyHandle,
        machine: MachineId,
        label: &str,
        parents: Vec<ActId>,
        at: u64,
    ) -> SignedAct {
        let name = core_machine::DisplayName::try_from(label.to_owned()).unwrap();
        self.sign(
            key,
            core_machine::acts::KIND_NAME_SET,
            bytes(&core_machine::acts::NameSet { machine, name }),
            parents,
            at,
        )
    }

    fn member_power(
        &mut self,
        key: KeyHandle,
        power: Name,
        reach: Reach,
        parents: Vec<ActId>,
        at: u64,
    ) -> SignedAct {
        let change = RolePowerChange::give(roles::MEMBER, power, reach, vec![]).unwrap();
        self.sign(
            key,
            grant_kinds::ROLE_POWER_CHANGE,
            grant_payload(&change),
            parents,
            at,
        )
    }

    fn history(&self) -> Vec<SignedAct> {
        let snap = self.m.view();
        self.m
            .folded
            .order()
            .iter()
            .map(|id| log::act(&snap, id).unwrap())
            .collect()
    }
}

fn set_open(key: &Name, seen: Vec<Id>) -> Vec<u8> {
    SettingActPayload {
        writes: vec![SlotWrite::set(
            key.clone(),
            SettingPlace::Vault,
            &Value::Bool(true),
            seen,
        )],
    }
    .encode()
}

fn mark(key: &Name, to: SetBy) -> Vec<u8> {
    MarkMove {
        key: key.clone(),
        to,
    }
    .encode()
}

impl Bench {
    // Sign with the same sequences and different moments until every reachable ActId order occurs.
    fn orders<const N: usize>(
        &mut self,
        count: usize,
        attempts: u64,
        mut sign: impl FnMut(&mut Self, u64) -> ([usize; 3], [SignedAct; N]),
    ) -> BTreeMap<[usize; 3], [SignedAct; N]> {
        let seq = self.s.seq.clone();
        let mut cases = BTreeMap::new();
        for n in 0..attempts {
            self.s.seq.clone_from(&seq);
            let (order, acts) = sign(self, n);
            cases.entry(order).or_insert(acts);
            if cases.len() == count {
                break;
            }
        }
        assert_eq!(cases.len(), count);
        cases
    }

    fn replay<const N: usize>(
        &self,
        acts: &[SignedAct; N],
        arrivals: &[[usize; N]],
        check: impl Fn(&TestMachine),
    ) {
        let base = self.history();
        let mut first = None;
        for order in arrivals {
            let mut m = TestMachine::with_defaults(&self.m.tables);
            for act in &base {
                m.take(act);
            }
            for &i in order {
                m.take(&acts[i]);
            }
            check(&m);
            m.assert_grants_replay();
            if let Some(expected) = &first {
                assert_eq!(expected, &m.folded.grant)
            } else {
                first = Some(m.folded.grant);
            }
        }
    }
}

#[test]
fn active_descriptors_exclude_inactive_packs_and_malformed_keys_and_expose_via_core_facts() {
    let alpha = pack_decl("alpha", "alpha.do_thing");
    let beta = pack_decl("beta", "beta.do_thing");
    let mut b = Bench::new(&[alpha.clone(), beta.clone()]);

    let active: Vec<Name> =
        b.m.folded
            .active_act_power_descriptors(&b.m.tables)
            .map(|d| d.verb().clone())
            .collect();
    assert_eq!(active, vec![Name::new("machine.set_name")]);

    for pack in [&alpha, &beta] {
        let (_, batch) = core_pack::install_given(&b.m.view(), pack, false, world()).unwrap();
        b.m.seed(batch);
    }
    let off = core_pack::switch_off(&b.m.view(), &Name::new("beta"), world()).unwrap();
    b.m.seed(off);
    let snapshot = b.m.view();
    b.m.folded.refresh_active_catalogue(&snapshot, &b.m.tables);
    let active2: Vec<Name> =
        b.m.folded
            .active_act_power_descriptors(&b.m.tables)
            .map(|d| d.verb().clone())
            .collect();
    assert_eq!(
        active2,
        vec![Name::new("alpha.do_thing"), Name::new("machine.set_name")]
    );

    let facts = CoreFacts {
        folded: &b.m.folded,
        tables: &b.m.tables,
        machine: tid("copy"),
        copy: CopyState {
            storage: tid("copy"),
            joined: true,
        },
        times: Times {
            recording: Moment(100),
            authority: Moment(100),
        },
        signer: None,
        large_bytes_of: &|_| Vec::new(),
        called_by: None,
        parent_fields: &[],
        children_in_vault: &|_, _| Vec::new(),
        live_held_of: &|_| Ok(std::collections::BTreeSet::new()),
        grant_basis: core_decls::grant::GrantBasis::None,
        heard_rows: None,
        person_labels_of: &|_| None,
    };
    let from_facts: Vec<ActPowerDescriptor> = facts.active_act_power_descriptors().collect();
    let from_folded: Vec<ActPowerDescriptor> =
        b.m.folded
            .active_act_power_descriptors(&b.m.tables)
            .collect();
    assert_eq!(from_facts, from_folded);
}

#[test]
fn legacy_slot_conflict_false_clear_mark_move_and_concurrent_true_heads() {
    let mut b = Bench::new(&[]);
    let key = Name::new("machine.owner_open.set_name");
    let verb = Name::new("machine.set_name");
    let slot = SlotId {
        key: key.clone(),
        place: SettingPlace::Vault,
    };
    let (alice, alice_key) = b.admit_person("alice");
    let (owner2, owner2_key) = b.admit_person("owner2");
    b.role(55, owner2, roles::OWNER, Reach::Vault);
    b.power(60, alice, verb.clone(), GrantKind::Ordinary);

    let base_heads = b.heads();

    let prop_true = b.sign(
        alice_key,
        ACT_SET,
        set_open(&key, vec![]),
        base_heads.clone(),
        61,
    );
    assert_eq!(b.m.take(&prop_true), FoldOutcome::Counted);
    assert!(b.m.folded.grant.legacy_opening_for_verb(&verb).is_none());

    let seen = b.m.folded.setting.heads(&slot);
    let set_true = b.issue(62, ACT_SET, set_open(&key, seen));
    let legacy =
        b.m.folded
            .grant
            .legacy_opening_for_verb(&verb)
            .expect("settled true creates legacy opening")
            .clone();
    assert_eq!(legacy.giver, Giver::Person(b.owner));
    assert_eq!(legacy.source_ids, vec![set_true.id().0]);

    b.issue(63, ACT_MOVE_MARK, mark(&key, SetBy::Normal));
    assert!(b.m.folded.grant.legacy_opening_for_verb(&verb).is_none());

    b.issue(64, ACT_MOVE_MARK, mark(&key, SetBy::Risky));
    assert_eq!(
        b.m.folded
            .grant
            .legacy_opening_for_verb(&verb)
            .map(|g| g.id),
        Some(legacy.id)
    );

    let heads_before_clear = b.heads();
    let seen_true = b.m.folded.setting.heads(&slot);
    let clear = b.sign(
        b.owner_key,
        ACT_SET,
        SettingActPayload {
            writes: vec![SlotWrite::clear(
                key.clone(),
                SettingPlace::Vault,
                seen_true.clone(),
            )],
        }
        .encode(),
        heads_before_clear.clone(),
        65,
    );
    assert_eq!(b.m.take(&clear), FoldOutcome::Counted);
    assert!(b.m.folded.grant.legacy_opening_for_verb(&verb).is_none());

    let branch_true = b.sign(
        owner2_key,
        ACT_SET,
        set_open(&key, seen_true.clone()),
        heads_before_clear,
        66,
    );

    assert_eq!(b.m.take(&branch_true), FoldOutcome::Counted);
    assert!(
        b.m.folded.grant.legacy_opening_for_verb(&verb).is_none(),
        "concurrent true and Clear must meet to false"
    );

    b.m.assert_grants_replay();
}

#[test]
fn fold_grant_reconstructs_actual_project_ancestry_and_verifies_act_power_binding() {
    let mut b = Bench::new(&[]);
    let (deputy, deputy_key) = b.admit_person("deputy");
    let (alice, alice_key) = b.admit_person("alice");

    let (parent_place, child_place) = b.projects(vec![b.owner, deputy, alice]);
    let branch_power = Name::new("machine.power.set_name");

    b.give(
        60,
        Give::new(
            Holder::person(deputy),
            None,
            [powers::ASSIGN_ROLE, branch_power.clone()].into(),
            Reach::At(parent_place),
            GrantKind::Ordinary,
        ),
    );

    let alice_mem_grant = b.role(61, alice, roles::MEMBER, Reach::At(child_place));

    let rpc = b.member_power(
        deputy_key,
        branch_power.clone(),
        Reach::At(child_place),
        b.heads(),
        62,
    );
    assert_eq!(
        b.m.take(&rpc),
        FoldOutcome::Counted,
        "parent-project Grant must reach child-project RolePowerChange via reconstructed Project ancestry"
    );

    let desc =
        b.m.folded
            .act_power_descriptor(&b.m.tables, &Name::new("machine.set_name"))
            .expect("descriptor");
    let cell =
        RolePowerCell::new(roles::MEMBER, branch_power.clone(), Reach::At(child_place)).unwrap();
    let role_rev = b.m.folded.grant.role_power_heads(&cell, None);
    assert_eq!(role_rev, vec![rpc.id()]);

    let alice_effect = b.sign(
        alice_key,
        Name::new("machine.name_set"),
        vec![],
        b.heads(),
        71,
    );
    let binding = ActPowerBinding {
        power: branch_power.clone(),
        reach: Reach::At(child_place),
        basis: ActPowerBasis::Role {
            role: roles::MEMBER,
            membership_grant: alice_mem_grant,
            role_reach: Reach::At(child_place),
        },
        declaration_pin: desc.pin_hash().unwrap(),
        role_revision: vec![rpc.id()],
    };

    let verify = |candidate: &ActPowerBinding| {
        b.m.folded.verify_act_power_binding(
            &b.m.view(),
            &b.m.tables,
            &alice_effect,
            &desc,
            candidate,
        )
    };
    let verified = verify(&binding).unwrap();
    assert!(verified.sources.iter().any(|s| matches!(
        s,
        ActPowerSource::Role { membership_grant, role_change_act: Some(a), .. }
            if *membership_grant == alice_mem_grant && *a == rpc.id()
    )));

    assert!(
        verify(&ActPowerBinding {
            declaration_pin: [0xee; 32],
            ..binding.clone()
        })
        .is_err()
    );
    assert!(
        verify(&ActPowerBinding {
            role_revision: vec![],
            ..binding
        })
        .is_err()
    );
}

#[test]
fn proved_project_role_power_off_refuses_concurrent_subproject_act_in_both_act_id_orders() {
    in_both_orders_of(|| {
        let mut b = Bench::new_with_core(core_with_set_name_and_scope_thread(), &[]);
        let (alice, alice_key) = b.admit_person("alice");

        let (parent_place, child_place) = b.projects(vec![b.owner, alice]);
        let room_place = Place {
            relationship: Axis::One(tid("hold2-room-rel")),
            ..world()
        };
        let thread_place = Place {
            relationship: Axis::One(tid("hold2-thread-rel")),
            ..child_place
        };
        let made_room = make_room(b.owner, room_place, 55, Some(tid("hold2-room-seed")));
        let (room_kind, room_payload) = made_room.as_act();
        b.issue(55, room_kind, room_payload);

        let power = Name::new("scope.power.start_thread");
        let enable_vault = b.member_power(b.owner_key, power.clone(), Reach::Vault, b.heads(), 56);
        assert_eq!(b.m.take(&enable_vault), FoldOutcome::Counted);
        b.role(57, alice, roles::MEMBER, Reach::Vault);

        let fork_heads = b.heads();

        let proj_off = b.sign(
            b.owner_key,
            grant_kinds::ROLE_POWER_CHANGE,
            grant_payload(
                &RolePowerChange::take(roles::MEMBER, power, Reach::At(parent_place), vec![])
                    .unwrap(),
            ),
            fork_heads.clone(),
            60,
        );
        let started = start_thread(
            &made_room.roster,
            thread_place,
            alice,
            60,
            tid("hold2-thread-seed"),
        );
        let (thread_kind, thread_payload) = started.as_act();
        let thread_act = b.sign(alice_key, thread_kind, thread_payload, fork_heads, 60);

        let step_alone = fold_one(&b.m.read(), &thread_act).expect("fold alone");
        assert_eq!(step_alone.outcome, FoldOutcome::Counted);

        assert_eq!(b.m.take(&thread_act), FoldOutcome::Counted);
        assert_eq!(b.m.take(&proj_off), FoldOutcome::Counted);
        assert_eq!(b.m.verdict(proj_off.id()), Verdict::Proved);
        assert!(
            matches!(b.m.verdict(thread_act.id()), Verdict::CountsForNothing(_)),
            "proved Project off must refuse concurrent sub-project act in both ActId orders"
        );
        assert!(
            b.m.folded.scope.threads.is_empty(),
            "refused thread must not stand in folded scope"
        );
        (proj_off.id(), thread_act.id())
    });
}

#[test]
fn concurrent_legacy_take_back_and_mark_normal_keeps_legacy_taken_back_in_both_orders() {
    let key = Name::new("machine.owner_open.set_name");
    let verb = Name::new("machine.set_name");

    in_both_orders_of(|| {
        let mut b = Bench::new(&[]);
        let (owner2, owner2_key) = b.admit_person("owner2");
        b.role(55, owner2, roles::OWNER, Reach::Vault);

        b.issue(60, ACT_SET, set_open(&key, vec![]));
        let legacy =
            b.m.folded
                .grant
                .legacy_opening_for_verb(&verb)
                .expect("settled true legacy opening")
                .clone();

        let fork_heads = b.heads();

        let tb = b.sign(
            owner2_key,
            grant_kinds::TAKE_BACK,
            grant_payload(&core_grant::fold::TakeBack { grant: legacy.id }),
            fork_heads.clone(),
            65,
        );
        let move_normal = b.sign(
            b.owner_key,
            ACT_MOVE_MARK,
            mark(&key, SetBy::Normal),
            fork_heads,
            65,
        );

        assert_eq!(b.m.take(&move_normal), FoldOutcome::Counted);
        assert_eq!(b.m.take(&tb), FoldOutcome::Counted);

        assert_eq!(
            b.m.verdict(tb.id()),
            Verdict::Proved,
            "proved TAKE_BACK(L) must not be dropped when concurrent ACT_MOVE_MARK(Normal) sorts first"
        );
        assert_eq!(
            b.m.folded.grant.legacy_opening(&legacy.id).map(|(_, s)| s),
            Some(GrantState::Ended)
        );
        assert!(b.m.folded.grant.is_legacy_opening_closed_for_verb(&verb));
        assert_eq!(
            b.m.folded.grant.end_of(&legacy.id).map(|e| e.by),
            Some(Some(tb.id()))
        );

        b.issue(70, ACT_MOVE_MARK, mark(&key, SetBy::Risky));
        assert!(
            b.m.folded.grant.legacy_opening_for_verb(&verb).is_none(),
            "L must remain taken back after ACT_MOVE_MARK(Risky) in both ActId sort orders"
        );
        assert_eq!(
            b.m.folded.grant.legacy_opening(&legacy.id).map(|(_, s)| s),
            Some(GrantState::Ended)
        );

        b.m.assert_grants_replay();
        (tb.id(), move_normal.id())
    });
}

#[test]
fn concurrent_non_owner_role_power_change_and_take_back_refused_in_both_act_id_orders() {
    let power = Name::new("machine.power.set_name");

    for take_assign in [true, false] {
        in_both_orders_of(|| {
            let mut b = Bench::new(&[]);
            let (deputy, deputy_key) = b.admit_person("deputy");
            let (alice, alice_key) = b.admit_person("alice");

            let mach_id = b.machine(52);
            let assign_grant = b.power(55, deputy, powers::ASSIGN_ROLE, GrantKind::Ordinary);

            let power_grant = b.power(56, deputy, power.clone(), GrantKind::Ordinary);

            b.role(57, alice, roles::MEMBER, Reach::Vault);

            let fork_heads = b.heads();
            let taken_grant = if take_assign {
                assign_grant
            } else {
                power_grant
            };
            let tb = b.sign(
                b.owner_key,
                grant_kinds::TAKE_BACK,
                grant_payload(&core_grant::fold::TakeBack { grant: taken_grant }),
                fork_heads.clone(),
                60,
            );
            let rpc = b.member_power(deputy_key, power.clone(), Reach::Vault, fork_heads, 60);
            let alice_rename = b.rename(alice_key, mach_id, "Sneaky", vec![rpc.id()], 65);

            assert_eq!(b.m.take(&rpc), FoldOutcome::Counted);
            assert_eq!(b.m.take(&alice_rename), FoldOutcome::Counted);
            assert_eq!(b.m.take(&tb), FoldOutcome::Counted);

            assert_eq!(b.m.verdict(tb.id()), Verdict::Proved);
            assert_eq!(
                log::verdict(&b.m.view(), &rpc.id()),
                Some(Verdict::CountsForNothing(
                    core_grant::words::CONCURRENT_TAKE_BACK
                )),
                "voided non-Owner RolePowerChange must count for nothing (take_assign={take_assign})"
            );
            assert!(
                matches!(b.m.verdict(alice_rename.id()), Verdict::CountsForNothing(_)),
                "descendant act relying on voided RolePowerChange must be refused in both ActId orders (take_assign={take_assign})"
            );
            assert!(b.m.folded.machine.display_name(&mach_id).is_none());
            assert!(b.m.folded.grant.is_role_power_change_voided(&rpc.id()));
            assert!(b.m.folded.grant.role_power_rows().is_empty());
            (tb.id(), rpc.id())
        });
    }
}

#[test]
fn proposal_only_act_power_grant_refused_for_signed_execution_and_binding() {
    let mut b = Bench::new(&[]);
    let verb = Name::new("machine.set_name");
    let branch_power = Name::new("machine.power.set_name");
    let legacy_key = Name::new("machine.owner_open.set_name");
    let sk_power = core_grant::judge::setting_key_power(&legacy_key).unwrap();

    use ActPowerBasis::{Explicit, LegacyOpening};
    use core_decls::grant::GrantBasis;
    let [(first, k1), (second, k2), (third, k3)] = ["scout", "translator", "legacy"]
        .map(|label| b.admit_person_kind(label, PersonKind::Agent));
    let machine = b.machine(52);
    let proposal = || GrantKind::Proposal {
        end: EndChoice::Never,
    };
    let direct = b.power(55, first, branch_power.clone(), proposal());
    b.power(56, second, verb.clone(), GrantKind::Ordinary);
    let translated = b.power(57, second, sk_power, proposal());
    let desc = b.m.folded.act_power_descriptor(&b.m.tables, &verb).unwrap();
    let pin = desc.pin_hash().unwrap();

    let check = |b: &mut Bench, key, at, label: &str, basis, expected| {
        let act = b.rename(key, machine, label, b.heads(), at);
        let read = b.m.read();
        let cx = FoldContext::of(&read);
        let opened = crate::fold::signer_act_power_opened_at(
            &b.m.folded,
            &read.snapshot,
            &cx,
            &act,
            &verb,
            &Reach::Vault,
        );
        let binding = ActPowerBinding {
            power: branch_power.clone(),
            reach: Reach::Vault,
            basis,
            declaration_pin: pin,
            role_revision: vec![],
        };
        let verified =
            b.m.folded
                .verify_act_power_binding(&read.snapshot, &b.m.tables, &act, &desc, &binding);
        if expected == FoldOutcome::Counted {
            assert!(opened.is_granted());
            verified.unwrap();
        } else {
            assert_eq!(opened, GrantBasis::None, "{label}");
            assert_eq!(
                verified.unwrap_err().word,
                core_grant::words::MISSING_POWER,
                "{label}"
            );
        }
        assert_eq!(b.m.take(&act), expected, "{label}");
        assert_eq!(
            b.m.folded.machine.display_name(&machine),
            (expected == FoldOutcome::Counted).then_some(label)
        );
    };

    use FoldOutcome::{Counted, Refused};
    for (key, grant, at, label) in [
        (k1, direct, 70, "direct"),
        (k2, translated, 71, "translated"),
    ] {
        check(&mut b, key, at, label, Explicit { grant }, Refused);
    }
    b.power(72, third, verb.clone(), proposal());
    b.issue(73, ACT_SET, set_open(&legacy_key, vec![]));
    let grant = b.m.folded.grant.legacy_opening_for_verb(&verb).unwrap().id;
    check(&mut b, k3, 74, "legacy", LegacyOpening { grant }, Refused);

    let grant = b.power(80, first, branch_power.clone(), GrantKind::Ordinary);
    check(&mut b, k1, 81, "ordinary", Explicit { grant }, Counted);
}

#[test]
fn concurrent_grant_lapse_and_pre_expiry_role_power_change_count_in_all_act_id_orders() {
    let power = Name::new("machine.power.set_name");
    for lapse_assign in [true, false] {
        let mut b = Bench::new(&[]);
        let (deputy, deputy_key) = b.admit_person("deputy");
        let (alice, alice_key) = b.admit_person("alice");
        let machine = b.machine(52);
        let kind = |ends| {
            if ends {
                GrantKind::OrdinaryEnding {
                    end: EndChoice::At(Moment(100)),
                }
            } else {
                GrantKind::Ordinary
            }
        };
        let assign = b.power(55, deputy, powers::ASSIGN_ROLE, kind(lapse_assign));
        let grant = b.power(56, deputy, power.clone(), kind(!lapse_assign));
        b.role(57, alice, roles::MEMBER, Reach::Vault);
        let lapsed = if lapse_assign { assign } else { grant };
        let parents = b.heads();
        let cases = b.orders(3, 512, |b, n| {
            let change = b.member_power(
                deputy_key,
                power.clone(),
                Reach::Vault,
                parents.clone(),
                60 + n % 20,
            );
            let rename = b.rename(
                alice_key,
                machine,
                "PreExpiry",
                vec![change.id()],
                80 + n % 19,
            );
            let lapse = b.sign(
                b.owner_key,
                grant_kinds::LAPSE,
                grant_payload(&core_grant::fold::Lapse { grant: lapsed }),
                parents.clone(),
                100 + n,
            );
            let order = if lapse.id() < change.id() {
                [2, 0, 1]
            } else if rename.id() < lapse.id() {
                [0, 1, 2]
            } else {
                [0, 2, 1]
            };
            (order, [change, rename, lapse])
        });
        for (order, acts) in cases {
            let [change, rename, lapse] = acts.each_ref().map(SignedAct::id);
            b.replay(&acts, &[[0, 1, 2], [2, 0, 1]], |m| {
                let tail = m
                    .folded
                    .order()
                    .iter()
                    .copied()
                    .filter(|id| [change, rename, lapse].contains(id))
                    .collect::<Vec<_>>();
                assert_eq!(tail, order.map(|i| acts[i].id()));
                let snap = m.view();
                assert_eq!(log::verdict(&snap, &lapse), Some(Verdict::Proved));
                for id in [change, rename] {
                    assert_eq!(log::verdict(&snap, &id), Some(Verdict::Counted));
                }
                assert_eq!(m.folded.machine.display_name(&machine), Some("PreExpiry"));
                assert!(!m.folded.grant.is_role_power_change_voided(&change));
                assert_eq!(
                    m.folded.grant.end_of(&lapsed).map(|e| e.cause),
                    Some(core_grant::EndCause::RanOut)
                );
            });
        }
    }
}

#[test]
fn concurrent_mutual_owner_take_backs_and_role_power_change_match_in_all_act_id_orders() {
    let power = Name::new("machine.power.set_name");
    let mut b = Bench::new(&[]);
    let owner1 = b.owner;
    let owner1_grant = b.m.folded.grant.standing_of(&Holder::person(owner1))[0].id;
    let (owner1_dev2, _) = b.s.key();
    b.issue(
        48,
        KIND_KEY_ENROLLED,
        b.s.device(b.vault, owner1, &owner1_dev2),
    );

    let (owner2, first) = b.admit_person("owner2");
    let owner2_grant = b.role(52, owner2, roles::OWNER, Reach::Vault);
    let (root, public) = b.s.key();
    let (kit, anchor) = b.s.key();
    let proof =
        b.s.possession(&root, b.vault, owner2, KeyClass::RecoveryRoot);
    let root_set = core_people::acts::RecoveryRootSet {
        person: owner2,
        root: public,
        possession: Some(proof),
        anchor,
    };
    let act = b.sign(
        first,
        core_people::acts::KIND_RECOVERY_ROOT_SET,
        bytes(&root_set),
        b.heads(),
        53,
    );
    assert_eq!(b.m.take(&act), FoldOutcome::Counted);
    let (owner2_key, owner2_pub) = b.s.key();
    let enrol = b.s.device(b.vault, owner2, &owner2_key);
    let mut body =
        b.s.body(public, b.vault, KIND_KEY_ENROLLED, enrol, b.heads());
    body.at = Moment(54);
    let signed = b.s.sign_kit(&root, &kit, body);
    assert_eq!(b.m.take(&signed), FoldOutcome::Counted);
    assert!(
        b.m.folded
            .people
            .key_record(&owner2_pub)
            .unwrap()
            .owner_grade
    );

    let (alice, alice_key) = b.admit_person("alice");
    b.role(55, alice, roles::MEMBER, Reach::Vault);
    let machine = b.machine(56);
    let parents = b.heads();
    let cases = b.orders(6, 1024, |b, n| {
        let take = |grant| grant_payload(&core_grant::fold::TakeBack { grant });
        let first = b.sign(
            b.owner_key,
            grant_kinds::TAKE_BACK,
            take(owner2_grant),
            parents.clone(),
            60 + n,
        );
        let second = b.sign(
            owner2_key,
            grant_kinds::TAKE_BACK,
            take(owner1_grant),
            parents.clone(),
            60 + n,
        );
        let change = b.member_power(
            owner1_dev2,
            power.clone(),
            Reach::Vault,
            parents.clone(),
            60 + n,
        );
        let rename = b.rename(
            alice_key,
            machine,
            "SurvivingOwner",
            vec![change.id()],
            65 + n,
        );
        let acts = [first, second, change, rename];
        let mut order = [0, 1, 2];
        order.sort_by_key(|&i| acts[i].id());
        (order, acts)
    });
    for acts in cases.values() {
        let [first, second, change, rename] = acts.each_ref().map(SignedAct::id);
        b.replay(acts, &[[1, 2, 3, 0], [2, 3, 1, 0], [0, 1, 2, 3]], |m| {
            let snap = m.view();
            assert_eq!(m.folded.owners(), &[owner1]);
            assert_eq!(log::verdict(&snap, &first), Some(Verdict::Proved));
            assert_eq!(
                log::verdict(&snap, &second),
                Some(Verdict::CountsForNothing(core_grant::words::LAST_OWNER))
            );
            for id in [change, rename] {
                assert_eq!(log::verdict(&snap, &id), Some(Verdict::Counted));
            }
            assert!(!m.folded.grant.is_role_power_change_voided(&change));
            let rows = m.folded.grant.role_power_rows();
            assert_eq!(rows.len(), 1);
            assert!(rows[0].member);
            assert_eq!(rows[0].act, Some(change));
            assert_eq!(
                m.folded.machine.display_name(&machine),
                Some("SurvivingOwner")
            );
        });
    }
}
