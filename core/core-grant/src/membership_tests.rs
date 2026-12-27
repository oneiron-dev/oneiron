use super::*;
use crate::Change;
use crate::GrantTarget::Conditional;
use crate::circles::starter;

fn root(env: &Env) -> GrantId {
    GrantId::of(&[&env.log[0].id().0.to_stored(), b"owner"])
}

fn membership(subject: Holder, slot: &str) -> Membership {
    Membership {
        subject,
        circle: starter(slot),
        pin: None,
        expires: None,
        timed_release: false,
    }
}

fn change(env: &mut Env, by: &str, change: Change) -> SignedAct {
    let set = ChangeSet {
        authored_under: (by == "ada").then(|| root(env)),
        change_set_id: Id::of(P, &[&env.seq.to_le_bytes()]),
        change,
    };
    env.sign(by, set.kind(), payload(&set), 10)
}

fn commit(env: &mut Env, by: &str, action: Change) -> Id {
    let signed = change(env, by, action);
    env.fold(&signed).unwrap();
    signed.id().0
}

fn bind(env: &mut Env, member: Membership) -> BindingId {
    BindingId::of(&[&commit(env, "ada", Change::Bind(member)).to_stored()])
}

fn clause(env: &mut Env, by: &str, basis: GrantId, circle: &str, power: Name) -> SignedAct {
    let grant = GiveV2 {
        target: Conditional(starter(circle)),
        powers: [power].into(),
        reach: Reach::Vault,
        authored_under: basis,
        regime: Regime::Bound {
            sponsor_basis: basis,
        },
        parents: BTreeSet::new(),
        change_set_id: tid(circle),
    };
    env.sign(by, act_kinds::GIVE_V2, payload(&grant), 10)
}

fn yes(env: &Env, subject: Holder, power: Name) -> bool {
    judge(
        &subject,
        &power,
        &Reach::Vault,
        &env.part,
        &env.table,
        &env.people,
        &ParentChain::default(),
        Moment(20),
    )
    .is_yes()
}

#[test]
fn p08_concurrent_add_expansion_permutations_converge_without_silent_widening() {
    let mut e = Env::new(&["ada", "ben", "cal"], &[]);
    let basis = root(&e);
    let (ben, cal) = (e.holder("ben"), e.holder("cal"));
    let old = e.part.template(starter("work")).next().unwrap().id;
    let add = change(&mut e, "ada", Change::Bind(membership(ben, "guests")));
    let race = [
        add.clone(),
        clause(&mut e, "ada", basis, "guests", powers::WORK),
        clause(&mut e, "ada", basis, "family", powers::ARCHIVE),
        e.sign(
            "ada",
            act_kinds::TAKE_BACK,
            payload(&TakeBack { grant: old }),
            10,
        ),
    ];
    let initial = e.part.clone();
    let mut expected = None;
    for i in 0..4 {
        for j in 0..4 {
            for k in 0..4 {
                if i == j || j == k || k == i {
                    continue;
                }
                e.part = initial.clone();
                for n in [i, j, k, 6 - i - j - k] {
                    fold_act(
                        &mut e.part,
                        &race[n],
                        &e.people,
                        &e.table,
                        &ParentChain::default(),
                        &e.history,
                    )
                    .unwrap();
                }
                assert!(yes(&e, ben, powers::READ));
                assert!(!yes(&e, ben, powers::WORK));
                assert_eq!(expected.get_or_insert_with(|| e.part.clone()), &e.part);
            }
        }
    }
    e.history.extend(race.iter().map(|a| a.id()));
    let id = BindingId::of(&[&add.id().0.to_stored()]);
    commit(&mut e, "ada", Change::Confirm(id));
    assert!(yes(&e, ben, powers::WORK));
    let mut pinned = membership(cal, "guests");
    pinned.pin = Some(e.part.template(starter("guests")).map(|c| c.id).collect());
    bind(&mut e, pinned);
    let edit = clause(&mut e, "ada", basis, "guests", powers::ARCHIVE);
    e.fold(&edit).unwrap();
    assert!(yes(&e, ben, powers::ARCHIVE));
    assert!(yes(&e, cal, powers::WORK));
    assert!(!yes(&e, cal, powers::ARCHIVE));

    let direct = GiveV2 {
        target: GrantTarget::Direct(ben),
        powers: [powers::WORK, powers::ARCHIVE].into(),
        reach: Reach::Vault,
        regime: Regime::Independent,
        authored_under: basis,
        parents: [edit.id().0].into(),
        change_set_id: tid("direct"),
    };
    let give = e.sign("ada", act_kinds::GIVE_V2, payload(&direct), 11);
    e.fold(&give).unwrap();
    let take = TakeBack {
        grant: GrantId::of(&[&edit.id().0.to_stored()]),
    };
    let revoke = e.sign("ada", act_kinds::TAKE_BACK, payload(&take), 12);
    e.fold(&revoke).unwrap();
    assert!(yes(&e, ben, powers::ARCHIVE));
    commit(
        &mut e,
        "ada",
        Change::Block(Limit {
            subject: ben,
            reach: Reach::Vault,
            kind: LimitKind::Deny,
            expires: None,
        }),
    );
    assert!(!yes(&e, ben, powers::ARCHIVE));
    assert!(!yes(&e, ben, powers::READ));
    assert!(!yes(&e, ben, powers::WORK));
}

#[test]
fn p08_overlapping_rooms_via_bindings_kept_exception_sponsor_loss_fallback_none_hops_cycle() {
    let mut e = Env::new(&["ada", "ben", "cal", "dee"], &[]);
    let (ben, cal, dee) = (e.holder("ben"), e.holder("cal"), e.holder("dee"));
    let remote = Holder::person(tid("remote"));
    let a = bind(&mut e, membership(remote, "collaborators"));
    let b = bind(&mut e, membership(remote, "inner"));
    bind(&mut e, membership(ben, "guests"));
    assert!(yes(&e, remote, powers::WORK));
    assert!(!yes(&e, ben, powers::WORK));
    let room = tid("room");
    let exception = tid("exception");
    for id in [room, exception] {
        commit(
            &mut e,
            "ada",
            Change::Materialize(MaterializedDelta {
                id,
                kind: DeltaKind::Room,
                via: [a, b].into(),
                kept: false,
            }),
        );
    }
    let now = Moment(20);
    commit(
        &mut e,
        "ada",
        Change::Leave(EndMembership {
            binding: a,
            keep: BTreeSet::new(),
        }),
    );
    assert_eq!(e.part.delta(room, now).unwrap().via, [b].into());
    let last = Change::Leave(EndMembership {
        binding: b,
        keep: [exception].into(),
    });
    let set = ChangeSet {
        change_set_id: tid("last"),
        authored_under: Some(root(&e)),
        change: last.clone(),
    };
    let preview = e
        .part
        .preview(
            set,
            e.person("ada"),
            now,
            &e.people,
            RoleTable::read(&e.table).as_ref(),
            &ParentChain::default(),
        )
        .unwrap();
    assert!(preview.impacts.contains(&Impact::Delta {
        id: room,
        standing: false,
        kept: false
    }));
    assert!(e.part.delta(room, now).unwrap().standing());
    commit(&mut e, "ada", last);
    assert!(!e.part.delta(room, now).unwrap().standing());
    let kept = e.part.delta(exception, now).unwrap();
    assert!(kept.via.is_empty() && kept.kept && kept.standing());

    let grant = Give::new(
        cal,
        None,
        [powers::GIVE, powers::WORK].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let sponsor = e.sign("ada", act_kinds::GIVE, payload(&grant), 10);
    e.fold(&sponsor).unwrap();
    let grant = GrantId::of(&[&sponsor.id().0.to_stored()]);
    let give = clause(&mut e, "cal", grant, "guests", powers::WORK);
    e.fold(&give).unwrap();
    assert!(yes(&e, ben, powers::WORK));
    e.part.policy.max_hops = 0;
    assert!(!yes(&e, ben, powers::WORK));
    e.part.policy.max_hops = 12;
    assert!(yes(&e, ben, powers::WORK));
    let loss = e.sign(
        "ada",
        act_kinds::TAKE_BACK,
        payload(&TakeBack { grant }),
        15,
    );
    e.fold(&loss).unwrap();
    assert!(!yes(&e, ben, powers::WORK));
    let fallback = |e: &Env| {
        crate::judge_unverified(
            remote,
            &powers::READ,
            &Reach::Vault,
            &e.part,
            RoleTable::read(&e.table).as_ref(),
            &e.people,
            &ParentChain::default(),
            now,
        )
        .is_yes()
    };
    let guests = Some(starter("guests"));
    e.part.policy.fallback = Fallback {
        unverified: guests,
        unclassified: guests,
    };
    assert!(fallback(&e) && yes(&e, dee, powers::READ));
    e.part.policy.fallback.unverified = None;
    assert!(!fallback(&e) && yes(&e, dee, powers::READ));
    e.part.policy.fallback.unclassified = None;
    assert!(!yes(&e, dee, powers::READ));
    let x = GrantId(tid("x"));
    let y = GrantId(tid("y"));
    for (id, parent) in [(x, y), (y, x)] {
        let cycle = Grant::new(
            id,
            dee,
            None,
            [powers::READ].into(),
            Reach::Vault,
            Giver::Person(e.person("ada")),
            Some(parent),
            GrantKind::Delegate { ends: Moment(100) },
        );
        e.part.insert(cycle, GrantState::Standing, None);
    }
    e.part.policy.max_hops = usize::MAX;
    assert!(!yes(&e, dee, powers::READ));
    assert!(
        crate::judge::grant_gives(
            &e.part,
            x,
            &powers::READ,
            &Reach::Vault,
            RoleTable::read(&e.table).as_ref(),
            &e.people,
            &ParentChain::default(),
            now,
            false,
            0,
            None
        )
        .unwrap()
        .is_none()
    );
}
