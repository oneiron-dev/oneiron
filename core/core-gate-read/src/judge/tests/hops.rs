use super::*;
use core_decls::grant::keys::MAX_HOPS;
use core_setting::SettingPlace;

#[test]
fn judge_hold_scope_of_enforces_vault_and_per_place_max_hops_via_production_reader_at() {
    let mut p = People::new(&["ann", "d1", "d2", "d3", "ord"], &[]);
    let mut db = TestStore::new(&p, &delegation_core(), &[]);
    let w = world("b");
    let parent = ProjectId(id("parent"));
    let child = ProjectId(id("child"));
    let a = project_place(w, parent);
    let b = project_place(w, child);
    db.owner_project(&p, parent, a, &[], 10);
    db.owner_project(&p, child, b, &[parent], 11);

    let broad = p.holder("d2");
    let narrow = p.holder("d3");
    let direct = p.holder("ord");
    p.give(direct, &[powers::READ], Reach::At(b));
    p.give(p.holder("d1"), &[powers::READ, powers::GIVE], Reach::At(w));
    p.delegate("d1", broad, &[powers::READ], Reach::At(w));
    p.delegate("d1", narrow, &[powers::READ], Reach::At(b));

    for (vault, override_at_parent) in [(0, None), (1, None), (1, Some(0)), (1, Some(1))] {
        db.hops(SettingPlace::Vault, vault);
        if let Some(limit) = override_at_parent {
            db.hops(SettingPlace::Project(parent.0), limit);
        }
        let read = db.read(&p);
        assert_eq!(
            read.folded.grant.policy().max_hops,
            core_grant::access::DEFAULT_HOPS as usize
        );
        let in_project = override_at_parent.unwrap_or(vault) >= 1;
        let roles = role_table_in_force(&read, &ParentChain::alone(w)).unwrap();
        let readers = readers_of(&read, &[Named::Person(broad.id)], &roles, &[]);
        assert_eq!(
            readers[0].admits_at_in(Some(&read.snapshot), &w, Moment(10), level::PRIVATE),
            vault >= 1
        );
        assert_eq!(private_at(&read, broad, w), vault >= 1);
        if vault == 0 {
            assert_sight(&read, broad, w, false);
        }
        assert_sight(&read, broad, a, in_project);
        assert_sight(&read, broad, b, in_project);
        assert_sight(&read, narrow, b, in_project);
        assert_sight(&read, direct, b, true);
        let audience = show_to(&read, b, &[broad.id, narrow.id]);
        for who in [broad.id, narrow.id] {
            let reader = audience.readers.iter().find(|r| r.id() == who).unwrap();
            assert_eq!(
                reader.admits_at_in(Some(&read.snapshot), &b, Moment(10), level::PRIVATE),
                in_project
            );
        }
    }
}

#[test]
fn judge_ruling_axis_whole_ancestor_max_hops_excludes_descendants_without_sweeping_siblings() {
    let mut p = People::new(&["ann", "giver", "vault", "world", "root"], &[]);
    let mut db = TestStore::new(&p, &delegation_core(), &[notes()]);
    let w = world("world");
    let v = core_vault::log::log_place();
    let root = db.root(v);
    let world_project = ProjectId(id("world project"));
    db.owner_project(&p, world_project, w, &[], 11);
    let cases = [(w, world_project, "world"), (v, root, "root")].map(|(place, parent, name)| {
        let child = ProjectId(id(&format!("{name} child")));
        let sibling = ProjectId(id(&format!("{name} sibling")));
        let child_place = project_place(place, child);
        let sibling_place = project_place(place, sibling);
        db.owner_project(&p, child, child_place, &[parent], 12);
        db.owner_project(&p, sibling, sibling_place, &[], 13);
        (place, parent, name, child_place, sibling_place)
    });
    db.hops(SettingPlace::Vault, 1);
    for parent in [world_project, root] {
        db.hops(SettingPlace::Project(parent.0), 0);
    }
    let list = n("notes.list");
    p.give(
        p.holder("giver"),
        &[powers::READ, list.clone(), powers::GIVE],
        Reach::Vault,
    );
    for (name, reach) in [
        ("vault", Reach::Vault),
        ("world", Reach::At(w)),
        ("root", Reach::At(v)),
    ] {
        p.delegate(
            "giver",
            p.holder(name),
            &[powers::READ, list.clone()],
            reach,
        );
    }
    let read = db.read(&p);
    let decl = &read.tables.verbs.get(&list).unwrap().decl;
    for (area, parent, name, child, sibling) in cases {
        for delegate in ["vault", name] {
            let holder = p.holder(delegate);
            let actor = sign_in(p.person(delegate));
            assert_sight(&read, holder, area, false);
            for (target, allowed) in [
                (project_place(area, parent), false),
                (child, false),
                (sibling, true),
            ] {
                assert_sight(&read, holder, target, allowed);
                assert_eq!(
                    judge_power(&read, decl, &actor, None, &target).is_ok(),
                    allowed
                );
            }
        }
    }
    assert!(private_at(&read, p.holder("vault"), world("unrelated")));
}

#[test]
fn judge_ruling_facet_narrowed_project_link_max_hops_blocks_other_facets_of_same_project() {
    let mut p = People::new(&["ann", "giver", "vault", "world"], &[]);
    let mut db = TestStore::new(&p, &delegation_core(), &[]);
    let w = world("world");
    let parent = ProjectId(id("parent"));
    let child = ProjectId(id("child"));
    let sibling = ProjectId(id("sibling"));
    let first = Axis::One(id("first"));
    let other = Axis::One(id("other"));
    let facet = |pid, facet| Place {
        facet,
        ..project_place(w, pid)
    };
    db.owner_project(&p, parent, facet(parent, first), &[], 10);
    db.owner_project(&p, child, facet(child, first), &[parent], 11);
    db.owner_project(&p, sibling, facet(sibling, other), &[], 12);
    db.hops(SettingPlace::Vault, 1);
    db.hops(SettingPlace::Project(parent.0), 0);
    p.give(
        p.holder("giver"),
        &[powers::READ, powers::GIVE],
        Reach::Vault,
    );
    for (name, reach) in [("vault", Reach::Vault), ("world", Reach::At(w))] {
        p.delegate("giver", p.holder(name), &[powers::READ], reach);
    }
    let read = db.read(&p);
    for holder in [p.holder("vault"), p.holder("world")] {
        for pid in [parent, child] {
            for axis in [first, other, Axis::Whole] {
                for relationship in [Axis::Whole, Axis::One(id("second relation"))] {
                    assert_sight(
                        &read,
                        holder,
                        Place {
                            relationship,
                            ..facet(pid, axis)
                        },
                        false,
                    );
                }
            }
        }
        assert!(private_at(&read, holder, facet(sibling, other)));
        assert!(private_at(&read, holder, w));
    }
}

#[test]
fn judge_ruling_fallback_pack_on_the_way_and_powers_at_enforce_max_hops() {
    use core_pack::verbs::ACCEPT_UPGRADE;
    let mut core = delegation_core();
    core.act_powers = vec![core_pack_api::ActPowerDecl::shut(
        ACCEPT_UPGRADE,
        core_decls::setting::Loss::SecretLeaving,
    )];
    let mut mail_decl = mail();
    mail_decl.body = core_pack_api::BodyForm::Compiled;
    mail_decl
        .verbs
        .push(VerbDecl::read(n("mail.send"), n("mail.req"), n("mail.res")));
    let notes_decl = notes();
    let mut p = People::new(&["ann", "d1", "d2", "bea"], &[]);
    let mut db = TestStore::new(&p, &core, &[notes_decl.clone(), mail_decl.clone()]);
    let area = world("calls");
    let project = ProjectId(id("project"));
    let place = project_place(area, project);
    db.owner_project(&p, project, place, &[], 10);

    let list = n("notes.list");
    let send = n("mail.send");
    let notes_pack = pack_holder(&n("notes"));
    let mail_pack = pack_holder(&n("mail"));
    let helper = pack_holder(&n("helper"));
    let delegate = p.holder("d2");
    let owner = p.holder("ann");
    p.make_owner(p.person("bea"));
    p.give(
        p.holder("d1"),
        &[
            powers::READ,
            list.clone(),
            send.clone(),
            ACCEPT_UPGRADE,
            powers::GIVE,
        ],
        Reach::Vault,
    );
    // Only the delegated grant can authorize the pack after its installed hash changes.
    let stale = p.give(notes_pack, &[list.clone()], Reach::Vault);
    let current = p.give(mail_pack, &[send.clone()], Reach::Vault);
    for (decl, grant, hash) in [
        (&notes_decl, stale, core_pack_api::ContentHash([0xaa; 32])),
        (&mail_decl, current, mail_decl.content_hash()),
    ] {
        let (_, install) =
            core_pack::install_given(&db.store.snapshot(), decl, false, area).unwrap();
        db.apply(
            core_pack::grant_came_with(install, &decl.name, hash, grant.0),
            decl.name.as_str(),
        );
    }
    for pack in [notes_pack, helper] {
        p.delegate("d1", pack, &[list.clone()], Reach::Vault);
    }
    p.delegate("d1", delegate, &[list.clone(), powers::READ], Reach::Vault);
    p.delegate("d1", p.holder("bea"), &[ACCEPT_UPGRADE], Reach::Vault);

    let table = db.tables.clone();
    let list_verb = &table.verbs.get(&list).unwrap().decl;
    let send_verb = &table.verbs.get(&send).unwrap().decl;
    let accept_verb = &table.verbs.get(&ACCEPT_UPGRADE).unwrap().decl;
    let actors = [
        ProvedActor::Pack(n("notes")),
        ProvedActor::Carried {
            outer: CallId(id("direct fill")),
            first: delegate,
            chain: vec![delegate, mail_pack],
            owner_grade: false,
            sign_in_alone: false,
        },
        ProvedActor::Carried {
            outer: CallId(id("nested fill")),
            first: owner,
            chain: vec![owner, helper, mail_pack],
            owner_grade: true,
            sign_in_alone: false,
        },
    ];
    let calls = |read: &ReadState, target: Place| {
        let fill = |actor: &ProvedActor| {
            let way = crate::types::OnTheWay {
                asked: vec![actor.holder()],
                power: list.clone(),
                reach: Reach::At(target),
            };
            judge_fill_power(read, send_verb, mail_pack, &way, actor, None, &target)
        };
        [
            judge_power(read, list_verb, &actors[0], None, &target),
            fill(&actors[1]),
            fill(&actors[2]),
        ]
    };

    let snapshot = |db: &TestStore| {
        let mut read = db.read(&p);
        Arc::make_mut(&mut read.folded).rooted = true;
        assert_eq!(
            read.folded.grant.policy().max_hops,
            core_grant::access::DEFAULT_HOPS as usize
        );
        read
    };
    db.hops(SettingPlace::Vault, 1);
    let initial = snapshot(&db);
    assert!(
        initial
            .folded
            .act_power_descriptor(&initial.tables, &ACCEPT_UPGRADE)
            .is_some()
    );
    let pending: Vec<_> = calls(&initial, place)
        .into_iter()
        .zip(&actors)
        .zip([
            (n("notes"), list_verb),
            (n("mail"), send_verb),
            (n("mail"), send_verb),
        ])
        .map(|((power, actor), (owner, verb))| {
            let power = power.unwrap();
            let input = input_at(place);
            let audience =
                audience_and_route(&initial, verb, &input, &power.role_table, None, &[]).unwrap();
            Judged {
                call: CallId(id("fill")),
                verb: verb.clone(),
                owner,
                actor: actor.clone(),
                for_whom: actor.holder(),
                input,
                power,
                settings: SettingsInForce::new(),
                readers: Vec::new(),
                audience,
                wait: Waits::Go(GoBasis::Read),
                money: Money::None,
                times: initial.times,
                seq: initial.snapshot.seq(),
            }
        })
        .collect();
    let delegate_actor = sign_in(p.person("d2"));
    let bea = sign_in(p.person("bea"));
    for (limit, outside, inside) in [
        (None, true, true),
        (Some(SettingPlace::Project(project.0)), true, false),
        (Some(SettingPlace::Vault), false, false),
    ] {
        if let Some(at) = limit {
            db.hops(at, 0);
        }
        let read = snapshot(&db);
        for (target, allowed) in [(area, outside), (place, inside)] {
            for (i, power) in calls(&read, target).into_iter().enumerate() {
                assert_eq!(power.is_ok(), allowed, "call {i} at {target:?}");
            }
            assert_eq!(
                judge_power(&read, list_verb, &delegate_actor, None, &target).is_ok(),
                allowed
            );
            assert_eq!(
                powers_at(&read, &delegate_actor, &target).gives(list_verb),
                allowed
            );
            // An Owner role proved below Owner grade must use the delegated act power.
            assert_eq!(powers_at(&read, &bea, &target).gives(accept_verb), allowed);
            let roles =
                role_table_in_force(&read, &parent_chain_of(&read, &target).unwrap()).unwrap();
            let access = evaluate_effective_access_without_implicit_privilege(
                &read,
                &delegate,
                &target,
                &roles,
                std::slice::from_ref(&list),
                BTreeSet::new(),
                &core_scope::audience::AccessContextSignals {
                    transport_identity: "test".into(),
                    transport_claims_resident: false,
                    place: target,
                    consent_present: false,
                    labeled_visitor: false,
                },
            );
            assert_eq!(access.granted_powers.contains(&list), allowed);
        }
        for call in &pending {
            assert_eq!(judge_again(&read, call).is_ok(), inside);
        }
    }
}

use core_decls::grant::roles;
use core_grant::{Giver, Grant, GrantState};

/// Fold the direct give and first delegation. Load a second delegation through
/// Grant's row format so the fixture can also represent authorities above a tightened cap.
fn delegation_chain(
    db: &TestStore,
    p: &mut People,
    area: Place,
    powers: &[Name],
    role: Option<Name>,
) -> [GrantId; 3] {
    let reach = Reach::At(area);
    let mut direct = powers.to_vec();
    direct.push(powers::GIVE);
    if role.is_some() {
        direct.push(powers::ASSIGN_ROLE);
    }
    let root = p.issue(
        "ann",
        p.holder("ord"),
        &direct,
        reach,
        GrantKind::Ordinary,
        role.clone(),
    );
    let first = p.issue(
        "ord",
        p.holder("d1"),
        powers,
        reach,
        GrantKind::Delegate {
            ends: Moment(10_000),
        },
        role.clone(),
    );
    let second = GrantId::of(&[b"second hop"]);
    let grant = Grant::new(
        second,
        p.holder("d2"),
        role,
        powers.iter().cloned().collect(),
        reach,
        Giver::Person(p.person("d1")),
        Some(first),
        GrantKind::Delegate {
            ends: Moment(9_000),
        },
    );
    let rows = p
        .grants
        .all()
        .map(|(g, state)| (g.clone(), state))
        .chain([(grant, GrantState::Standing)]);
    let updated = grant_part(&db.tables, rows);
    p.grants = updated;
    [root, first, second]
}

fn claim_setting_core() -> Declaration {
    use core_decls::setting::Sync;
    let mut core = delegation_core();
    core.keys.push(
        KeyDecl::new(
            setting_proposal::MEMORY_SOURCE_LEVELS,
            Value::Map(BTreeMap::new()),
            Value::Map(BTreeMap::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .sync(Sync::Install),
    );
    core.effects.push(core_pack_api::EffectDecl {
        name: n("setting.change"),
        guarded: false,
    });
    core.verbs.push(VerbDecl::write(
        setting_proposal::SETTING_SET,
        n("setting.slot_value"),
        n("setting.done"),
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[n("setting.change")],
    ));
    core
}

fn setting_request(place: Place) -> InputRead {
    let args = postcard::to_allocvec(&core_decls::setting::SlotValue {
        key: setting_proposal::MEMORY_SOURCE_LEVELS,
        place: SettingPlace::Vault,
        value: Value::Map(BTreeMap::new()),
    })
    .unwrap();
    InputRead {
        args,
        ..input_at(place)
    }
}

fn two_projects(db: &mut TestStore, p: &People, area: Place) -> [(ProjectId, Place); 2] {
    ["project", "sibling"].map(|name| {
        let pid = ProjectId(id(name));
        let place = project_place(area, pid);
        db.project(p, pid, place, seats(&[db.owner], &[]), 10);
        (pid, place)
    })
}

#[test]
fn live_delegation_limit_controls_ordinary_and_setting_answers_and_both_ladders() {
    use core_checkin::{Author, ModeRow, ModeRowId, Subject, Whom};
    let area = world("b");
    let mut work = VerbDecl::write(
        n("notes.write"),
        n("notes.text"),
        n("notes.done"),
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: n("notes.write"),
        },
        &[n("notes.keep")],
    );
    work.power = powers::WORK;
    for expected_role in [None, Some(roles::STEWARD)] {
        let setting = expected_role.is_some();
        let mut p = if setting {
            People::new(&["ann", "ord", "d1", "d2", "asker"], &[])
        } else {
            People::new(&["ann", "ord", "d1", "d2"], &["asker"])
        };
        let mut db = TestStore::new(&p, &claim_setting_core(), &[]);
        let [(pid, project), (_, sibling)] = two_projects(&mut db, &p, area);
        let row = ModeRow {
            id: ModeRowId::of(&[b"never ask"]),
            about: Subject::Class(classes::REVERSIBLE_WORK),
            at: Reach::Vault,
            whom: Whom::Everyone,
            mode: Mode::NeverAsk,
            author: Author::PolicyHolder(db.owner),
        };
        db.apply(
            core_checkin::write_row(
                &db.store.snapshot(),
                &core_checkin::RowChange::Put(row),
                area,
            )
            .unwrap(),
            "mode",
        );
        let asker = p.holder("asker");
        let verb = if setting {
            p.give(asker, &[powers::READ], Reach::At(area));
            db.tables
                .verbs
                .get(&setting_proposal::SETTING_SET)
                .unwrap()
                .decl
                .clone()
        } else {
            p.issue(
                "ann",
                asker,
                &[powers::WORK],
                Reach::At(area),
                GrantKind::Proposal {
                    end: core_grant::EndChoice::Never,
                },
                None,
            );
            work.clone()
        };
        delegation_chain(
            &db,
            &mut p,
            area,
            std::slice::from_ref(&verb.power),
            expected_role.clone(),
        );
        let actor = sign_in(p.person("asker"));
        // Deliberately stale fold: only the live snapshot has the changed ceiling.
        let mut initial = Folded::empty();
        initial.people = p.people.clone().into();
        initial.grant = p.grants.clone().into();
        initial.refresh_role_table(&db.store.snapshot(), &db.tables.keys);
        assert_eq!(
            initial.grant.policy().max_hops,
            core_grant::access::DEFAULT_HOPS as usize
        );

        for (target, limit, inside, outside) in [
            (SettingPlace::Vault, 2, 2, 2),
            (SettingPlace::Vault, 1, 1, 1),
            (SettingPlace::Project(pid.0), 0, 0, 1),
            (SettingPlace::Vault, 0, 0, 0),
            (SettingPlace::Vault, 2, 0, 2),
            (SettingPlace::Project(pid.0), 2, 2, 2),
        ] {
            db.hops(target, limit);
            let read = db.snapshot(initial.clone());
            for (place, ceiling) in [(project, inside), (sibling, outside)] {
                let input = if setting {
                    setting_request(place)
                } else {
                    input_at(place)
                };
                let power = judge_power_of_call(&read, &verb, &actor, None, &input).unwrap();
                assert_eq!(power.is_setting_proposal(), setting);
                let facts = wait_facts(
                    &read,
                    CallId(id("proposal")),
                    &verb,
                    &input.args,
                    &actor,
                    &power,
                );
                let Waits::Ask { ladder, .. } = does_it_wait(&read, &facts, &power, None).unwrap()
                else {
                    panic!("a proposal must ask even under NeverAsk")
                };
                let on_ladder: BTreeSet<_> = ladder
                    .rungs
                    .iter()
                    .flat_map(|r| r.people.iter().copied())
                    .collect();
                let reach = Reach::At(place);
                let key = &verb.power;
                let chain = &power.chain;
                let holders =
                    holders_of_ordinary_answer_power_live(&read, key, &reach, chain, false);
                for (depth, name) in ["ord", "d1", "d2"].into_iter().enumerate() {
                    let person = p.person(name);
                    let allowed = depth <= ceiling;
                    let direct =
                        ordinary_answer_power_live(&read, person, key, &reach, chain, false);
                    let candidate = eval_ordinary_answer_candidate(
                        &read,
                        person,
                        key,
                        &reach,
                        chain,
                        &Value::Absent,
                        false,
                    );
                    assert_eq!(
                        direct.is_some(),
                        allowed,
                        "{name} direct {key} at {place:?}, limit {ceiling}"
                    );
                    assert_eq!(holders.contains(&person), allowed, "{name} answering {key}");
                    assert_eq!(candidate.0, allowed, "{name} as candidate for {key}");
                    assert_eq!(
                        on_ladder.contains(&person),
                        allowed,
                        "{name} on ladder for {key} at {place:?}, limit {ceiling}"
                    );
                    if setting {
                        let role = setting_proposal::answerer_role(&read, person, &place);
                        assert_eq!(role, allowed.then_some(roles::STEWARD));
                    }
                }
            }
        }
    }
}

#[test]
fn live_delegate_parents_control_proposal_standing() {
    let mut p = People::new(&["ann", "ord", "d1", "d2"], &[]);
    let area = world("b");
    let mut db = TestStore::new(&p, &claim_setting_core(), &[]);
    let [(pid, project), (_, sibling)] = two_projects(&mut db, &p, area);
    delegation_chain(&db, &mut p, area, &[powers::READ], None);
    for (target, limit, inside, outside) in [
        (SettingPlace::Vault, 0, 0, 0),
        (SettingPlace::Vault, 1, 1, 1),
        (SettingPlace::Project(pid.0), 0, 0, 1),
        (SettingPlace::Vault, 2, 0, 2),
    ] {
        db.hops(target, limit);
        let mut read = db.read(&p);
        read.times = Times {
            authority: Moment(50),
            recording: Moment(50),
        };
        let set = &read
            .tables
            .verbs
            .get(&setting_proposal::SETTING_SET)
            .unwrap()
            .decl;
        for (place, hops) in [(project, inside), (sibling, outside)] {
            for (depth, name) in ["ord", "d1", "d2"].into_iter().enumerate() {
                let actor = sign_in(p.person(name));
                let result = judge_power_of_call(&read, set, &actor, None, &setting_request(place));
                if depth <= hops {
                    assert!(result.unwrap().is_setting_proposal());
                } else {
                    assert_eq!(word_of(result), core_grant::words::MISSING_POWER);
                }
            }
        }
    }
}

#[test]
fn a_paused_agent_ten_delegates_back_still_blocks_and_a_cycle_never_grants_standing() {
    use core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    let p = People::new(&["ann", "chain", "cyclic"], &["agent"]);
    let mut db = TestStore::new(&p, &claim_setting_core(), &[]);
    let root = GrantId::of(&[b"agent"]);
    let mut grants = vec![Grant::new(
        root,
        p.holder("agent"),
        None,
        [powers::READ, powers::GIVE].into(),
        Reach::Vault,
        Giver::Person(db.owner),
        None,
        GrantKind::Ordinary,
    )];
    let mut link = |id, parent, holder: &str, powers: &[Name]| {
        grants.push(Grant::new(
            id,
            p.holder(holder),
            None,
            powers.iter().cloned().collect(),
            Reach::Vault,
            Giver::Person(p.person(holder)),
            Some(parent),
            GrantKind::Delegate {
                ends: Moment(10_000),
            },
        ));
    };
    let mut deep = root;
    for hop in 1u32..=10 {
        let next = GrantId::of(&[b"hop", &hop.to_le_bytes()]);
        link(next, deep, "chain", &[powers::READ, powers::GIVE]);
        deep = next;
    }
    let a = GrantId::of(&[b"cycle-a"]);
    let b = GrantId::of(&[b"cycle-b"]);
    for (id, parent) in [(a, b), (b, a)] {
        link(id, parent, "cyclic", &[powers::READ]);
    }
    let part = grant_part(
        &db.tables,
        grants.into_iter().map(|g| (g, GrantState::Standing)),
    );
    let area = world("b");
    db.apply(
        Batch::new().put(core_grant::access::last_use_row(root, Moment(10), &area)),
        "last use",
    );
    db.hops(SettingPlace::Vault, 20);
    db.set(
        AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
        SettingPlace::Vault,
        Value::Int(50),
    );
    let mut read = db.read_as(&p.people, &part);
    read.times.authority = Moment(50);
    for (id, holder) in [(deep, "chain"), (a, "cyclic"), (b, "cyclic")] {
        let allowed = Allowed {
            under: vec![core_grant::Under {
                holder: p.holder(holder),
                basis: core_grant::Basis::Grant(id),
            }],
            line_maxima: BTreeMap::new(),
        };
        for now in [40, 59, 60, 200] {
            read.times.recording = Moment(now);
            let result = not_paused(&read, &allowed, &ParentChain::default());
            let paused = id == deep && now >= 60;
            if paused {
                assert_eq!(word_of(result), core_grant::words::PAUSED);
            } else {
                result.unwrap();
            }
            assert_eq!(
                allowed_not_paused(&read, &allowed, &Value::Int(50)),
                !paused
            );
        }
    }
    let set = &read
        .tables
        .verbs
        .get(&setting_proposal::SETTING_SET)
        .unwrap()
        .decl;
    let actor = sign_in(p.person("cyclic"));
    let result = judge_power_of_call(&read, set, &actor, None, &setting_request(area));
    assert_eq!(word_of(result), core_grant::words::MISSING_POWER);
}

/// The holder at index n needs n delegation hops. Check each API against
/// that independent expectation, including the two multi-holder paths.
struct Delegates {
    holders: [Holder; 3],
    grants: [GrantId; 2],
    desc: core_grant::ActPowerDescriptor,
}

impl Delegates {
    fn check_folded(
        &self,
        folded: &Folded,
        keys: &core_setting::KeyTable,
        place: Place,
        chain: &ParentChain,
        limit: usize,
    ) {
        assert_eq!(folded.max_hops_in_force(keys, chain), limit);
        assert_eq!(
            grant_with_max_hops_folded(folded, keys, chain)
                .policy()
                .max_hops,
            limit
        );
        let reach = Reach::At(place);
        let auth = at().authority;
        let power = &powers::READ;
        let role = folded.role_table();
        for (depth, h) in self.holders.iter().enumerate() {
            let expected = depth <= limit;
            let pair = [self.holders[0], *h];
            let verdicts = [
                judge_with_max_hops_folded(
                    folded,
                    keys,
                    h,
                    power,
                    &reach,
                    folded.role_value(),
                    chain,
                    auth,
                ),
                judge_with_table_max_hops_folded(folded, keys, h, power, &reach, role, chain, auth),
                judge_all_with_table_max_hops_folded(
                    folded, keys, &pair, power, &reach, role, chain, auth,
                ),
                judge_all_with_table_max_hops_folded(
                    folded,
                    keys,
                    &[*h, self.holders[0]],
                    power,
                    &reach,
                    role,
                    chain,
                    auth,
                ),
            ];
            for v in verdicts {
                assert_eq!(
                    v.is_yes(),
                    expected,
                    "folded {depth} hops at {place:?}: {v:?}"
                );
            }
            let query = self.act(*h, &reach, chain);
            assert_eq!(
                judge_act_power_with_max_hops_folded(folded, keys, chain, &query).is_allowed(),
                expected
            );
        }
    }

    fn check_read(&self, read: &ReadState, place: Place, limit: usize) {
        let chain = &parent_chain_of(read, &place).unwrap();
        self.check_folded(&read.folded, &read.tables.keys, place, chain, limit);
        assert_eq!(max_hops_in_force(read, chain), limit);
        assert_eq!(grant_with_max_hops(read, chain).policy().max_hops, limit);
        let reach = Reach::At(place);
        let power = &powers::READ;
        let role = read.folded.role_table();
        for (depth, h) in self.holders.iter().enumerate() {
            let expected = depth <= limit;
            let pair = [self.holders[0], *h];
            let verdicts = [
                judge_with_max_hops(read, h, power, &reach, read.folded.role_value(), chain),
                judge_with_table_max_hops(read, h, power, &reach, role, chain),
                judge_all_with_table_max_hops(read, &pair, power, &reach, role, chain),
                judge_all_with_table_max_hops(
                    read,
                    &[*h, self.holders[0]],
                    power,
                    &reach,
                    role,
                    chain,
                ),
            ];
            for v in verdicts {
                assert_eq!(
                    v.is_yes(),
                    expected,
                    "live {depth} hops at {place:?}: {v:?}"
                );
            }
            let query = self.act(*h, &reach, chain);
            assert_eq!(
                judge_act_power_with_max_hops(read, chain, &query).is_allowed(),
                expected
            );
            if depth > 0 {
                let grant = self.grants[depth - 1];
                assert_eq!(
                    judge_under_with_max_hops(read, grant, h, power, &reach, role, chain).is_yes(),
                    expected
                );
            }
        }
    }

    fn act<'a>(
        &'a self,
        holder: Holder,
        reach: &'a Reach,
        chain: &'a ParentChain,
    ) -> core_grant::ActPowerQuery<'a> {
        core_grant::ActPowerQuery {
            descriptor: &self.desc,
            holder,
            reach,
            chain,
            route: core_grant::ActPowerRoute::Direct {
                direct_owner_eligible: false,
                machine_reach: core_grant::AgentReach::Acts,
                run_grants: None,
            },
            context: core_grant::ActPowerContext::Live {
                authority_now: at().authority,
                recording_now: at().recording,
                pause_after: &Value::Absent,
                last_use_of: &|_| None,
            },
            role_presets: None,
        }
    }
}

#[test]
fn judge_ruling_max_hops_chokepoint_folded_pin_and_fail_closed_parity() {
    use core_decls::setting::ChangeSigner;
    let mut p = People::new(&["ann", "ord", "d1", "d2"], &[]);
    let area = world("b");
    let mut db = TestStore::new(&p, &delegation_core(), &[notes()]);
    let parent = ProjectId(id("parent"));
    let child = ProjectId(id("child"));
    let parent_place = project_place(area, parent);
    let child_place = project_place(area, child);
    let owner = db.owner;
    db.project(&p, parent, parent_place, seats(&[owner], &[]), 10);
    db.project(&p, child, child_place, seats(&[owner], &[parent]), 11);
    let desc = send_descriptor();
    let [_, first, second] = delegation_chain(
        &db,
        &mut p,
        area,
        &[powers::READ, desc.branch_power().clone()],
        None,
    );
    let group = Delegates {
        holders: ["ord", "d1", "d2"].map(|name| p.holder(name)),
        grants: [first, second],
        desc,
    };
    let mut empty = Folded::empty();
    empty.grant = p.grants.clone().into();
    let chain = ParentChain::alone(child_place);
    assert_eq!(
        empty.max_hops_in_force(&db.tables.keys, &chain),
        core_grant::access::DEFAULT_HOPS as usize
    );

    let fresh = |db: &TestStore| {
        let mut read = db.read(&p);
        Arc::make_mut(&mut read.folded).refresh_role_table(&read.snapshot, &db.tables.keys);
        read
    };
    let at_parent = SettingPlace::Project(parent.0);
    let at_child = SettingPlace::Project(child.0);
    db.hops(SettingPlace::Vault, 1);
    let read = fresh(&db);
    for place in [parent_place, child_place] {
        group.check_read(&read, place, 1);
    }
    db.hops(at_parent, 0);
    let read = fresh(&db);
    for place in [parent_place, child_place] {
        group.check_read(&read, place, 0);
    }
    let keys = db.tables.clone();
    let pin = core_setting::pin_as(
        &db.store.snapshot(),
        &keys.keys,
        &MAX_HOPS,
        at_child,
        Value::Int(2),
        ChangeSigner::Owner,
        None,
    )
    .unwrap();
    db.apply(pin, "pin");
    let read = fresh(&db);
    group.check_read(&read, parent_place, 0);
    group.check_read(&read, child_place, 2);

    let clear = core_setting::clear_pin_as(
        &db.store.snapshot(),
        &keys.keys,
        &MAX_HOPS,
        at_child,
        ChangeSigner::Owner,
        None,
    )
    .unwrap();
    db.apply(clear, "clear pin");
    for place in [at_parent, SettingPlace::Vault] {
        let change = core_setting::clear_as(
            &db.store.snapshot(),
            &keys.keys,
            &MAX_HOPS,
            place,
            ChangeSigner::Owner,
            None,
        )
        .unwrap();
        db.apply(change, "clear");
    }
    let key = core_setting::default_row_key(&MAX_HOPS);
    db.apply(Batch::new().delete(key.clone()), "lost default");
    group.check_read(&fresh(&db), child_place, 0);
    let corrupt = Draft {
        key,
        kind: core_setting::KIND_DEFAULT,
        place: core_vault::log::log_place(),
        body: b"corrupt-default-bytes".to_vec(),
        readers: None,
    };
    db.apply(Batch::new().put(corrupt), "unreadable default");
    let mut read = fresh(&db);
    group.check_read(&read, child_place, 0);
    let undeclared = core_setting::KeyTable::empty();
    Arc::make_mut(&mut read.folded).refresh_role_table(&read.snapshot, &undeclared);
    assert_eq!(
        read.folded.max_hops_in_force(&undeclared, &chain),
        read.folded.grant.policy().max_hops
    );
}

mod signed;
