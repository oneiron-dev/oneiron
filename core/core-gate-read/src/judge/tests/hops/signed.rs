use super::*;

struct SignedVault {
    db: TestStore,
    folded: Folded,
    ks: Keystore,
    seq: BTreeMap<core_secret::PublicKey, u64>,
    vault: core_vault::VaultId,
    owner_key: KeyHandle,
    w_b: Place,
    parent_pid: ProjectId,
    child_pid: ProjectId,
    parent_place: Place,
    child_place: Place,
}

impl SignedVault {
    fn new(tag_prefix: &str) -> (Self, Delegates) {
        use core_people::acts::{
            Admitted, KIND_KEY_ENROLLED, KIND_PERSON_ADMITTED, KeyClass, KeyEnrolment,
            PURPOSE_KEY_POSSESSION, possession_message,
        };
        use core_project::{Revision, RevisionKind, SignedRevision, Slice};
        use core_vault::{RootedBy, vault_id_of};

        let mut core = delegation_core();
        core.kinds.extend(core_vault::kinds());
        core.kinds.extend(core_people::kinds());
        core.kinds.extend(core_machine::kinds());
        let [owner_p, ord_p, mid_p, d1_p, d2_p] = ["owner", "ord", "mid", "d1", "d2"]
            .map(|name| PersonId::of(&[tag_prefix.as_bytes(), name.as_bytes()]));
        let w_b = world("b");
        let parent_pid = ProjectId(id("parent"));
        let child_pid = ProjectId(id("child"));
        let parent_place = project_place(w_b, parent_pid);
        let child_place = project_place(w_b, child_pid);
        let vault_place = core_vault::log::log_place();

        let mut db = TestStore::open(owner_p, &core, &[notes()]);
        db.apply_at(
            core_setting::first_commit(&db.tables.keys),
            "first-commit",
            1,
        );
        db.apply_at(
            core_people::person::first_person(owner_p, PersonKind::Human, "owner", w_b),
            "first-person",
            1,
        );
        let pre_people = core_people::person::part_from_rows(&db.store.snapshot());
        let (_pre_grants, fg_batch) = core_grant::rows::first_commit(
            owner_p,
            vec![],
            [1; 32],
            &vault_place,
            id(&format!("{tag_prefix}-fg")),
            &pre_people,
        )
        .expect("first grants");
        db.apply_at(fg_batch, "first-grants", 1);

        let mut ks = Keystore::in_memory();
        let mut seq: BTreeMap<core_secret::PublicKey, u64> = BTreeMap::new();
        let gen_key = |ks: &mut Keystore| {
            let h = ks.generate();
            let p = ks.public(&h).expect("public key");
            (h, p)
        };
        let (owner_key, owner_pub) = gen_key(&mut ks);
        let (recovery_key, recovery_pub) = gen_key(&mut ks);
        let (_kit_key, kit_pub) = gen_key(&mut ks);
        let (machine_key, _machine_pub) = gen_key(&mut ks);
        let (ord_key, ord_pub) = gen_key(&mut ks);
        let (mid_key, mid_pub) = gen_key(&mut ks);

        let first_body =
            core_vault::start::first_act_body(owner_pub, [3; 32], RootedBy::OwnerKey, Moment(1));
        let first_act = SignedAct::sign(first_body, &ks, &owner_key).expect("sign first act");
        seq.insert(owner_pub, 1);
        let vault = vault_id_of(&first_act);

        let admit_owner = core_people::person::rooting_admissions(&pre_people).remove(0);
        let enrol_owner =
            core_people::keys::enrol_key(&pre_people, owner_p, owner_pub, KeyClass::Device, None)
                .expect("enrol owner");
        let rec_poss = ks
            .sign(
                &recovery_key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(Some(vault), owner_p, recovery_pub, KeyClass::RecoveryRoot),
            )
            .expect("recovery possession");
        let root_rec = core_people::keys::set_recovery_root_keys(
            &pre_people,
            owner_p,
            recovery_pub,
            Some(kit_pub),
            Some(rec_poss),
        )
        .expect("recovery root");
        let mach_prof = core_machine::pairing::first_machine_draft(
            &ks,
            &machine_key,
            vault,
            owner_p,
            MachineClass::Yours,
        )
        .expect("machine profile");
        let fg_payload = payload(&FirstGrants {
            first_person: owner_p,
            defaults: vec![],
            build_table: [9; 32],
        });

        let desc = send_descriptor();
        let branch_power = desc.branch_power().clone();
        let initial_cx_read = db.snapshot(Folded::empty());
        let folded = Folded::from_rows(
            &initial_cx_read.snapshot,
            &crate::folded::FoldContext::of(&initial_cx_read),
        )
        .expect("initial from_rows");

        let mut h = Self {
            db,
            folded,
            ks,
            seq,
            vault,
            owner_key,
            w_b,
            parent_pid,
            child_pid,
            parent_place,
            child_place,
        };

        h.commit_act(&first_act);
        for (kind, body_bytes) in [
            (admit_owner.kind, admit_owner.payload),
            (act_kinds::FIRST_GRANTS, fg_payload),
            (enrol_owner.kind, enrol_owner.payload),
            (root_rec.kind, root_rec.payload),
            (mach_prof.kind, mach_prof.payload),
        ] {
            let act = h.sign_next(&owner_key, kind, body_bytes);
            h.commit_act(&act);
        }
        assert!(h.folded.rooted, "harness vault must be rooted");

        for (project, place, parents, when, tag) in [
            (parent_pid, parent_place, vec![], 20, "parent"),
            (child_pid, child_place, vec![parent_pid], 21, "child"),
        ] {
            let rev = SignedRevision::sign(
                Revision {
                    project,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: seats(&[owner_p], &parents),
                    goal: None,
                    home_room: id(&format!("{tag_prefix}-{tag}-home")),
                    place,
                    slice: Slice::whole(),
                    at: Moment(when),
                },
                owner_p,
                &h.ks,
                &h.owner_key,
            )
            .unwrap();
            let batch = core_project::moves::receive(
                &h.db.store.snapshot(),
                &rev,
                &crate::fold::project_handed(&h.folded),
            )
            .unwrap();
            h.db.apply_at(batch, tag, 1);
        }

        for person in [ord_p, mid_p, d1_p, d2_p] {
            let act = h.sign_next(
                &owner_key,
                KIND_PERSON_ADMITTED,
                postcard::to_allocvec(&Admitted {
                    person,
                    kind: PersonKind::Human,
                    invitation: None,
                    rooting: false,
                    first: false,
                })
                .expect("encode Admitted"),
            );
            h.commit_act(&act);
        }
        for (person, key, pub_key) in [(ord_p, &ord_key, ord_pub), (mid_p, &mid_key, mid_pub)] {
            let poss =
                h.ks.sign(
                    key,
                    PURPOSE_KEY_POSSESSION,
                    &possession_message(Some(h.vault), person, pub_key, KeyClass::Device),
                )
                .expect("enrol possession");
            let act = h.sign_next(
                &owner_key,
                KIND_KEY_ENROLLED,
                postcard::to_allocvec(&KeyEnrolment {
                    person,
                    key: pub_key,
                    class: KeyClass::Device,
                    possession: Some(poss),
                })
                .expect("encode KeyEnrolment"),
            );
            h.commit_act(&act);
        }

        let holders = [ord_p, d1_p, d2_p].map(Holder::person);
        let root = h.give(
            &owner_key,
            holders[0],
            &[powers::READ, powers::GIVE, branch_power.clone()],
            GrantKind::Ordinary,
        );
        let delegated = [powers::READ, branch_power.clone()];
        let first = h.give(
            &ord_key,
            holders[1],
            &delegated,
            GrantKind::Delegate {
                ends: Moment(10_000),
            },
        );
        // The second hop is sponsored by an ordinary Bound grant, signed by a different person.
        let g_mid = h.sign_next(
            &ord_key,
            act_kinds::GIVE_V2,
            payload(&core_grant::GiveV2 {
                target: core_grant::GrantTarget::Direct(Holder::person(mid_p)),
                powers: [powers::READ, powers::GIVE, branch_power.clone()]
                    .into_iter()
                    .collect(),
                reach: Reach::At(h.w_b),
                regime: core_grant::Regime::Bound {
                    sponsor_basis: root,
                },
                authored_under: root,
                parents: BTreeSet::new(),
                change_set_id: id(&format!("{tag_prefix}-mid-bound")),
                kind: GrantKind::Ordinary,
            }),
        );
        h.commit_act(&g_mid);

        let second = h.give(
            &mid_key,
            holders[2],
            &delegated,
            GrantKind::Delegate {
                ends: Moment(9_000),
            },
        );
        (
            h,
            Delegates {
                holders,
                grants: [first, second],
                desc,
            },
        )
    }

    fn read(&self) -> ReadState {
        self.db.snapshot(self.folded.clone())
    }

    fn give(
        &mut self,
        key: &KeyHandle,
        holder: Holder,
        powers: &[Name],
        kind: GrantKind,
    ) -> GrantId {
        let give = Give::new(
            holder,
            None,
            powers.iter().cloned().collect(),
            Reach::At(self.w_b),
            kind,
        );
        let act = self.sign_next(key, act_kinds::GIVE, payload(&give));
        self.commit_act(&act);
        GrantId::of(&[&act.id().0.to_stored()])
    }

    fn sign_next(&mut self, key: &KeyHandle, kind: Name, body_bytes: Vec<u8>) -> SignedAct {
        let signer = self.ks.public(key).expect("signer pub");
        let seq = self.seq.entry(signer).or_insert(0);
        *seq += 1;
        let mut parents = core_vault::log::heads(&self.db.store.snapshot());
        parents.sort();
        let body = ActBody {
            vault: Some(self.vault),
            kind,
            payload: body_bytes,
            signer,
            seq: *seq,
            parents,
            at: Moment(10 + *seq),
            actor: None,
        };
        SignedAct::sign(body, &self.ks, key).expect("sign act")
    }

    fn fold_only(&self, act: &SignedAct) -> crate::fold::FoldStep {
        let step = crate::fold::fold_one(&self.read(), act).expect("fold_one");
        assert_eq!(
            step.outcome,
            crate::fold::FoldOutcome::Counted,
            "signed act {} must count",
            act.body.kind
        );
        step
    }

    fn commit_step(&mut self, step: crate::fold::FoldStep, tag: &str) {
        let done = self
            .db
            .write
            .apply(Change::from_batch(
                step.batch,
                &Stamp {
                    who: id("gate"),
                    when: Moment(50),
                    basis: id(tag),
                    machine: id("this machine"),
                },
            ))
            .expect("commit step batch");
        self.folded = step.next;
        self.folded.store_seq = done.seq;
    }

    fn commit_act(&mut self, act: &SignedAct) {
        let step = self.fold_only(act);
        self.commit_step(step, &format!("commit-{}", act.id().0));
    }

    fn sign_setting_write(&mut self, write: core_setting::SlotWrite) -> SignedAct {
        let owner_key = self.owner_key;
        let payload_bytes = core_setting::SettingActPayload {
            writes: vec![write],
        }
        .encode();
        self.sign_next(&owner_key, core_setting::ACT_SET, payload_bytes)
    }

    fn next_setting(&mut self, place: SettingPlace, change: Edit) -> crate::fold::FoldStep {
        use core_setting::{SlotId, SlotWrite};
        let slot = SlotId {
            key: MAX_HOPS,
            place,
        };
        let write = match change {
            Edit::Set(value) => SlotWrite::set(
                MAX_HOPS,
                place,
                &Value::Int(value),
                self.folded.setting.heads(&slot),
            ),
            Edit::Pin(value) => SlotWrite::pin_set(
                MAX_HOPS,
                place,
                &Value::Int(value),
                self.folded.setting.pin_heads(&slot),
            ),
            Edit::ClearPin => {
                SlotWrite::pin_clear(MAX_HOPS, place, self.folded.setting.pin_heads(&slot))
            }
        };
        let act = self.sign_setting_write(write);
        self.fold_only(&act)
    }
}

enum Edit {
    Set(i64),
    Pin(i64),
    ClearPin,
}

#[test]
fn max_hops_folded_setting_part_precommit_signed_tighten_override_and_pin() {
    let (mut h, group) = SignedVault::new("mh-precommit");
    let places = [h.w_b, h.parent_place, h.child_place];
    let chains = places.map(|place| parent_chain_of(&h.read(), &place).unwrap());
    let parent = SettingPlace::Project(h.parent_pid.0);
    let child = SettingPlace::Project(h.child_pid.0);
    let mut previous = [8; 3];
    for place in places {
        group.check_read(&h.read(), place, 8);
    }

    // Before applying a batch the store still has the previous limits. The next fold
    // must already govern every path even when it relaxes a stricter ancestor.
    for (target, edit, next) in [
        (SettingPlace::Vault, Edit::Set(0), [0, 0, 0]),
        (SettingPlace::Vault, Edit::Set(1), [1, 1, 1]),
        (parent, Edit::Set(0), [1, 0, 0]),
        (child, Edit::Pin(2), [1, 0, 2]),
        (child, Edit::ClearPin, [1, 0, 0]),
    ] {
        let step = h.next_setting(target, edit);
        for (i, chain) in chains.iter().enumerate() {
            let at = ReadAt {
                chain: chain.clone(),
                ..ReadAt::vault()
            };
            let before =
                value_in_force(&h.db.store.snapshot(), &h.db.tables.keys, &MAX_HOPS, &at).unwrap();
            assert_eq!(before.value, Value::Int(previous[i] as i64));
            group.check_folded(&step.next, &h.db.tables.keys, places[i], chain, next[i]);
        }
        h.commit_step(step, &format!("commit {next:?}"));
        let read = h.read();
        for (place, limit) in places.into_iter().zip(next) {
            group.check_read(&read, place, limit);
        }
        previous = next;
    }
}

#[test]
fn max_hops_folded_setting_part_va12_rooted_ignores_raw_store_rows() {
    use core_setting::{
        KIND_VALUE, RowValue, SlotStanding, ValueRow, pin_value_row_key, value_row_key,
    };
    let (mut h, group) = SignedVault::new("mh-va12");
    let key = MAX_HOPS;
    let step = h.next_setting(SettingPlace::Vault, Edit::Set(0));
    h.commit_step(step, "signed zero");

    // Unsigned rows and pins must not reopen a ceiling in the rooted authority log.
    let mut poison = Batch::new();
    for (place, store_place) in [
        (SettingPlace::Vault, core_vault::log::log_place()),
        (SettingPlace::Project(h.child_pid.0), h.child_place),
    ] {
        let body = ValueRow {
            key: key.clone(),
            place,
            value: RowValue::Set(Value::Int(8)),
            standing: SlotStanding::Settled,
        };
        for row_key in [value_row_key(&key, &place), pin_value_row_key(&key, &place)] {
            poison = poison.put(Draft::of(row_key, KIND_VALUE, store_place, &body));
        }
    }
    let stamp = Stamp {
        who: id("unsigned"),
        when: Moment(99),
        basis: id("raw rows"),
        machine: id("this machine"),
    };
    h.db.write
        .apply(Change::from_batch(poison, &stamp))
        .unwrap();
    let poisoned_snap = h.db.store.snapshot();
    let probe = h.read();
    let cx = crate::folded::FoldContext::of(&probe);
    let rebuilt = Folded::from_log(&poisoned_snap, &cx).unwrap();
    assert!(rebuilt.rooted);
    let read = test_read(poisoned_snap, rebuilt.clone(), &h.db.tables, &h.db.verbs);
    for place in [h.w_b, h.child_place] {
        let at = ReadAt {
            chain: parent_chain_of(&read, &place).unwrap(),
            ..ReadAt::vault()
        };
        assert_eq!(
            value_in_force(&read.snapshot, &read.tables.keys, &key, &at)
                .unwrap()
                .value,
            Value::Int(8)
        );
        group.check_read(&read, place, 0);
    }
    let child_chain = parent_chain_of(&read, &h.child_place).unwrap();
    let mut unrefreshed_rooted = Folded::empty();
    unrefreshed_rooted.people = rebuilt.people.clone();
    unrefreshed_rooted.grant = rebuilt.grant.clone();
    unrefreshed_rooted.setting = rebuilt.setting.clone();
    unrefreshed_rooted.rooted = true;
    let read_unrefreshed = ReadState {
        folded: Arc::new(unrefreshed_rooted),
        ..read
    };
    assert_eq!(
        max_hops_in_force(&read_unrefreshed, &child_chain),
        0,
        "unrefreshed rooted ReadState must still ignore raw poisoned TABLE_VALUE/pin rows"
    );
}
