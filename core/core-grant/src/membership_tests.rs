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
        kind: GrantKind::Ordinary,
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
        kind: GrantKind::Ordinary,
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

#[test]
fn p08_retroactive_circle_restriction_does_not_suppress_departed_members() {
    let mut e = Env::new(&["ada", "ben", "cal", "dee"], &[]);
    let (ben, cal, dee) = (e.holder("ben"), e.holder("cal"), e.holder("dee"));
    let ada_root = root(&e);
    let submit_at = |e: &mut Env, by: &str, action: Change, at: u64| -> Id {
        let set = ChangeSet {
            authored_under: (by == "ada").then_some(ada_root),
            change_set_id: Id::of(P, &[&e.seq.to_le_bytes(), &at.to_le_bytes()]),
            change: action,
        };
        let signed = e.sign(by, set.kind(), payload(&set), at);
        e.fold(&signed).unwrap();
        signed.id().0
    };
    let can_read = |e: &Env, who: Holder, at: u64| {
        judge(
            &who,
            &powers::READ,
            &Reach::Vault,
            &e.part,
            &e.table,
            &e.people,
            &ParentChain::default(),
            Moment(at),
        )
        .is_yes()
    };

    // Give Ben and Carol independent direct READ grants outside any circle.
    for who in [ben, cal] {
        let g = Give::new(
            who,
            None,
            [powers::READ].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let act = e.sign("ada", act_kinds::GIVE, payload(&g), 5);
        e.fold(&act).unwrap();
    }
    assert!(can_read(&e, ben, 10));
    assert!(can_read(&e, cal, 10));

    // Ben joins non-restrictive `guests` and leaves cleanly at t=15.
    let b_leave =
        BindingId::of(&[
            &submit_at(&mut e, "ada", Change::Bind(membership(ben, "guests")), 10).to_stored(),
        ]);
    submit_at(
        &mut e,
        "ben",
        Change::Leave(EndMembership {
            binding: b_leave,
            keep: BTreeSet::new(),
        }),
        15,
    );
    assert_eq!(
        e.part.binding_state(b_leave, Moment(16)),
        Some(BindingState::Ended)
    );

    // Ben also has a timed binding that expires cleanly at t=25 (before restriction at t=30).
    let mut expiring = membership(ben, "guests");
    expiring.expires = Some(Moment(25));
    expiring.timed_release = false;
    let b_expire =
        BindingId::of(&[&submit_at(&mut e, "ada", Change::Bind(expiring), 16).to_stored()]);
    assert_eq!(
        e.part.binding_state(b_expire, Moment(24)),
        Some(BindingState::Active)
    );
    assert_eq!(
        e.part.binding_state(b_expire, Moment(25)),
        Some(BindingState::Ended)
    );

    // Dee joins non-restrictive `guests` and is put out before the restriction.
    let b_dee =
        BindingId::of(&[
            &submit_at(&mut e, "ada", Change::Bind(membership(dee, "guests")), 16).to_stored(),
        ]);
    let out_act = ActId(tid("dee put out"));
    let dee_id = e.person("dee");
    holder_went_out(&mut e.part, dee_id, Some(out_act));
    assert_eq!(
        e.part.binding_state(b_dee, Moment(20)),
        Some(BindingState::Ended)
    );

    // Carol is still an active member of `guests` when the restriction is added at t=30.
    let b_cal =
        BindingId::of(&[
            &submit_at(&mut e, "ada", Change::Bind(membership(cal, "guests")), 16).to_stored(),
        ]);
    assert_eq!(
        e.part.binding_state(b_cal, Moment(25)),
        Some(BindingState::Active)
    );

    // At t=30, Owner adds READ restriction to `guests`.
    let mut guests = e
        .part
        .circles()
        .find(|c| c.id == starter("guests"))
        .unwrap()
        .clone();
    guests.restrictions.insert(powers::READ);
    submit_at(&mut e, "ada", Change::Circle(guests), 30);

    // Ben's departed/expired bindings and Dee's put-out binding remain Ended; Ben's direct READ still works.
    assert_eq!(
        e.part.binding_state(b_leave, Moment(35)),
        Some(BindingState::Ended)
    );
    assert_eq!(
        e.part.binding_state(b_expire, Moment(35)),
        Some(BindingState::Ended)
    );
    assert_eq!(
        e.part.binding_state(b_dee, Moment(35)),
        Some(BindingState::Ended)
    );
    assert!(
        can_read(&e, ben, 35),
        "departed member must keep independent direct READ"
    );

    // Carol was active when the restriction arrived; leaving afterward without Owner release retains restrictions.
    assert!(!can_read(&e, cal, 35));
    submit_at(
        &mut e,
        "cal",
        Change::Leave(EndMembership {
            binding: b_cal,
            keep: BTreeSet::new(),
        }),
        36,
    );
    assert_eq!(
        e.part.binding_state(b_cal, Moment(37)),
        Some(BindingState::RestrictionsOnly)
    );
    assert!(
        !can_read(&e, cal, 37),
        "Carol's READ stays suppressed until Owner release"
    );

    // Owner releases Carol's restrictions -> Ended and direct READ restored.
    submit_at(&mut e, "ada", Change::ReleaseRestrictions(b_cal), 40);
    assert_eq!(
        e.part.binding_state(b_cal, Moment(41)),
        Some(BindingState::Ended)
    );
    assert!(can_read(&e, cal, 41));
}

#[test]
fn p08_late_bind_unseen_put_out_ends_only_itself_not_other_valid_bindings() {
    use core_people::acts::{
        KIND_PERSON_LET_BACK_IN, KIND_PERSON_PUT_OUT, LetBackIn, PutOut, PutOutHow,
    };
    use core_people::{Handed, Power, Rooting};

    let mut e = Env::new(&["ada", "ben"], &[]);
    let ben_id = e.person("ben");
    let ben = e.holder("ben");
    let ada_root = root(&e);
    let ada_pub = e.ks.public(&e.keys["ada"].1).unwrap();
    let initial_part = e.part.clone();
    let people_before_out = e.people.clone();
    let history_before_out = e.history.clone();

    // B1: signed BEFORE Ben is put out (does not know the put-out act).
    let b1_set = ChangeSet {
        authored_under: Some(ada_root),
        change_set_id: tid("b1"),
        change: Change::Bind(membership(ben, "guests")),
    };
    let b1_act = e.sign("ada", b1_set.kind(), payload(&b1_set), 10);
    let b1 = BindingId::of(&[&b1_act.id().0.to_stored()]);

    // Put Ben out, then let Ben back in via People's fold so `erased_by(&ben_id)` records `out_act`.
    let out_act = e.sign(
        "ada",
        KIND_PERSON_PUT_OUT,
        payload(&PutOut {
            person: ben_id,
            how: PutOutHow::Remove,
        }),
        15,
    );
    let handed_out = Handed {
        power: Power::Holds,
        signer_is_owner: Some(true),
        ..Handed::new(Rooting::SelfHosted { root: ada_pub }, Moment(15))
    };
    core_people::fold_act(&mut e.people, &out_act, &handed_out).unwrap();
    assert!(!e.people.is_in(&ben_id));
    assert!(e.people.erased_by(&ben_id).contains(&out_act.id()));

    let in_act = e.sign(
        "ada",
        KIND_PERSON_LET_BACK_IN,
        payload(&LetBackIn { person: ben_id }),
        20,
    );
    let handed_in = Handed {
        power: Power::Holds,
        signer_is_owner: Some(true),
        let_back_in_opened: true,
        ..Handed::new(Rooting::SelfHosted { root: ada_pub }, Moment(20))
    };
    core_people::fold_act(&mut e.people, &in_act, &handed_in).unwrap();
    assert!(e.people.is_in(&ben_id));
    assert!(e.people.erased_by(&ben_id).contains(&out_act.id()));

    // B2: signed AFTER Ben was put out and re-admitted (knows `out_act`).
    let mut history_after_out = history_before_out.clone();
    history_after_out.insert(out_act.id());
    history_after_out.insert(in_act.id());
    let b2_set = ChangeSet {
        authored_under: Some(ada_root),
        change_set_id: tid("b2"),
        change: Change::Bind(membership(ben, "collaborators")),
    };
    let b2_act = e.sign("ada", b2_set.kind(), payload(&b2_set), 25);
    let b2 = BindingId::of(&[&b2_act.id().0.to_stored()]);

    // Order 1 (normal): B1 -> put-out -> B2
    let mut p1 = initial_part.clone();
    fold_act(
        &mut p1,
        &b1_act,
        &people_before_out,
        &e.table,
        &ParentChain::default(),
        &history_before_out,
    )
    .unwrap();
    holder_went_out(&mut p1, ben_id, Some(out_act.id()));
    fold_act(
        &mut p1,
        &b2_act,
        &e.people,
        &e.table,
        &ParentChain::default(),
        &history_after_out,
    )
    .unwrap();

    // Order 2 (late B1 after B2): put-out -> B2 -> late B1
    let mut p2 = initial_part.clone();
    holder_went_out(&mut p2, ben_id, Some(out_act.id()));
    fold_act(
        &mut p2,
        &b2_act,
        &e.people,
        &e.table,
        &ParentChain::default(),
        &history_after_out,
    )
    .unwrap();
    fold_act(
        &mut p2,
        &b1_act,
        &e.people,
        &e.table,
        &ParentChain::default(),
        &history_before_out,
    )
    .unwrap();

    // Order 3 (late B1 after put-out, before B2): put-out -> late B1 -> B2
    let mut p3 = initial_part.clone();
    holder_went_out(&mut p3, ben_id, Some(out_act.id()));
    fold_act(
        &mut p3,
        &b1_act,
        &e.people,
        &e.table,
        &ParentChain::default(),
        &history_before_out,
    )
    .unwrap();
    fold_act(
        &mut p3,
        &b2_act,
        &e.people,
        &e.table,
        &ParentChain::default(),
        &history_after_out,
    )
    .unwrap();

    for (label, part) in [
        ("normal", &p1),
        ("late-b1-after-b2", &p2),
        ("late-b1-before-b2", &p3),
    ] {
        assert_eq!(
            part.binding_state(b1, Moment(30)),
            Some(BindingState::Ended),
            "{label}: B1 must end"
        );
        assert_eq!(
            part.binding_state(b2, Moment(30)),
            Some(BindingState::Active),
            "{label}: B2 must remain active"
        );
        assert!(
            judge(
                &ben,
                &powers::WORK,
                &Reach::Vault,
                part,
                &e.table,
                &e.people,
                &ParentChain::default(),
                Moment(30),
            )
            .is_yes(),
            "{label}: Ben must still hold collaborators WORK via B2"
        );
    }
    assert_eq!(p1, p2, "late B1 after B2 must converge with normal order");
    assert_eq!(p1, p3, "late B1 before B2 must converge with normal order");
}

#[test]
fn p08_remote_visitor_conditional_clause_passes_judge_under() {
    let mut e = Env::new(&["ada", "ben"], &[]);
    let ada_root = root(&e);
    let ben = e.holder("ben");
    let visitor = Holder::person(tid("remote visitor"));
    assert!(!e.people.is_in(&PersonId(visitor.id)));

    // Grant READ to the `stranger` circle via a conditional clause.
    let c_act = clause(&mut e, "ada", ada_root, "stranger", powers::READ);
    e.fold(&c_act).unwrap();
    let clause_id = GrantId::of(&[&c_act.id().0.to_stored()]);

    // Also create a direct non-clause Grant (to Ben) to test non-clause refusal.
    let direct_act = e.sign(
        "ada",
        act_kinds::GIVE,
        payload(&Give::new(
            ben,
            None,
            [powers::READ].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        )),
        10,
    );
    e.fold(&direct_act).unwrap();
    let direct_id = GrantId::of(&[&direct_act.id().0.to_stored()]);

    let stranger = Some(starter("stranger"));
    let table = RoleTable::read(&e.table);
    let now = Moment(20);

    // Fallback admits both unverified and unclassified remote visitors via `stranger`.
    e.part.policy.fallback = Fallback {
        unverified: stranger,
        unclassified: stranger,
    };
    let live = judge(
        &visitor,
        &powers::READ,
        &Reach::Vault,
        &e.part,
        &e.table,
        &e.people,
        &ParentChain::default(),
        now,
    );
    assert!(
        live.is_yes(),
        "live judge must admit remote visitor via fallback"
    );
    assert_eq!(
        live.into_result().unwrap().under[0].basis,
        crate::judge::Basis::Grant(clause_id)
    );
    let under = crate::judge_under(
        clause_id,
        &visitor,
        &powers::READ,
        &Reach::Vault,
        &e.part,
        table.as_ref(),
        &e.people,
        &ParentChain::default(),
        now,
    );
    assert!(
        under.is_yes(),
        "judge_under must pass for admitted conditional clause"
    );
    assert_eq!(
        under.into_result().unwrap().under[0].basis,
        crate::judge::Basis::Grant(clause_id)
    );

    // Even when only `unverified` is set (and `unclassified` is None), unverified visitor passes `judge_under`.
    e.part.policy.fallback = Fallback {
        unverified: stranger,
        unclassified: None,
    };
    assert!(
        crate::judge_unverified(
            visitor,
            &powers::READ,
            &Reach::Vault,
            &e.part,
            table.as_ref(),
            &e.people,
            &ParentChain::default(),
            now,
        )
        .is_yes()
    );
    assert!(
        crate::judge_under(
            clause_id,
            &visitor,
            &powers::READ,
            &Reach::Vault,
            &e.part,
            table.as_ref(),
            &e.people,
            &ParentChain::default(),
            now,
        )
        .is_yes(),
        "judge_under must consult unverified fallback when !people.is_in"
    );

    // Non-clause direct Grant must still fail `judge_under` with NOT_STANDING.
    let err = crate::judge_under(
        direct_id,
        &visitor,
        &powers::READ,
        &Reach::Vault,
        &e.part,
        table.as_ref(),
        &e.people,
        &ParentChain::default(),
        now,
    )
    .into_result()
    .unwrap_err();
    assert_eq!(err.word, words::NOT_STANDING);

    // A put-out former vault member must also fail `judge_under` with NOT_STANDING (not fallback).
    let ben_id = e.person("ben");
    e.people.put_out(&ben_id);
    let err_out = crate::judge_under(
        clause_id,
        &ben,
        &powers::READ,
        &Reach::Vault,
        &e.part,
        table.as_ref(),
        &e.people,
        &ParentChain::default(),
        now,
    )
    .into_result()
    .unwrap_err();
    assert_eq!(err_out.word, words::NOT_STANDING);

    // Suppression blocks both live judge and judge_under for the remote visitor.
    e.part.policy.fallback = Fallback {
        unverified: stranger,
        unclassified: stranger,
    };
    commit(
        &mut e,
        "ada",
        Change::Block(Limit {
            subject: visitor,
            reach: Reach::Vault,
            kind: LimitKind::Deny,
            expires: None,
        }),
    );
    assert!(
        !judge(
            &visitor,
            &powers::READ,
            &Reach::Vault,
            &e.part,
            &e.table,
            &e.people,
            &ParentChain::default(),
            now,
        )
        .is_yes()
    );
    assert!(
        !crate::judge_under(
            clause_id,
            &visitor,
            &powers::READ,
            &Reach::Vault,
            &e.part,
            table.as_ref(),
            &e.people,
            &ParentChain::default(),
            now,
        )
        .is_yes(),
        "suppressed remote visitor must be blocked in judge_under"
    );
}

#[test]
fn grant_preview_hides_circles_and_active_or_expired_bindings_from_non_managers() {
    let mut e = Env::new(&["ada", "ben", "cal", "dee"], &[]);
    let (ben, cal, dee) = (e.holder("ben"), e.holder("cal"), e.holder("dee"));
    let other_reach = Reach::At(Place::whole_world(tid("other-world")));
    let hidden_reach = Reach::At(Place::whole_world(tid("hidden-world")));

    // Give ben ASSIGN_ROLE only at an unrelated world, and dee ASSIGN_ROLE at hidden_reach.
    let ben_give = Give::new(
        ben,
        None,
        [powers::ASSIGN_ROLE].into(),
        other_reach,
        GrantKind::Ordinary,
    );
    let ben_act = e.sign("ada", act_kinds::GIVE, payload(&ben_give), 10);
    e.fold(&ben_act).unwrap();
    let ben_grant = GrantId::of(&[&ben_act.id().0.to_stored()]);

    let dee_give = Give::new(
        dee,
        None,
        [powers::ASSIGN_ROLE].into(),
        hidden_reach,
        GrantKind::Ordinary,
    );
    let dee_act = e.sign("ada", act_kinds::GIVE, payload(&dee_give), 10);
    e.fold(&dee_act).unwrap();
    let dee_grant = GrantId::of(&[&dee_act.id().0.to_stored()]);

    // Snapshot before creating the hidden circle and its active/expired bindings.
    let empty = e.part.clone();

    let hidden_circle = CircleRef(tid("hidden-circle"));
    commit(
        &mut e,
        "ada",
        Change::Circle(Circle {
            id: hidden_circle,
            label: "hidden".into(),
            reach: hidden_reach,
            membership_envelope: BTreeSet::new(),
            restrictions: BTreeSet::new(),
            obligations: BTreeSet::new(),
        }),
    );
    let active_binding = bind(
        &mut e,
        Membership {
            subject: cal,
            circle: hidden_circle,
            pin: None,
            expires: None,
            timed_release: false,
        },
    );
    let expired_binding = bind(
        &mut e,
        Membership {
            subject: cal,
            circle: hidden_circle,
            pin: None,
            expires: Some(Moment(15)),
            timed_release: false,
        },
    );
    let unknown_circle = CircleRef(tid("no-such-circle"));
    let unknown_binding = BindingId::of(&[b"no-such-binding"]);
    let now = Moment(20);
    let table = RoleTable::read(&e.table);

    let preview = |part: &GrantPart, by: PersonId, basis: Option<GrantId>, change: Change| {
        part.preview(
            ChangeSet {
                change_set_id: tid("preview-ask"),
                authored_under: basis,
                change,
            },
            by,
            now,
            &e.people,
            table.as_ref(),
            &ParentChain::default(),
        )
    };
    let leave = |binding: BindingId| {
        Change::Leave(EndMembership {
            binding,
            keep: BTreeSet::new(),
        })
    };
    let expected_refusal = Refusal::new(
        words::GIVER_LACKS_POWER,
        "binding needs membership authority here",
    );
    let expected_bytes = postcard::to_allocvec(&expected_refusal).unwrap();

    for basis in [None, Some(ben_grant)] {
        let queries = [
            Change::Bind(Membership {
                subject: cal,
                circle: hidden_circle,
                pin: None,
                expires: None,
                timed_release: false,
            }),
            Change::Bind(Membership {
                subject: cal,
                circle: unknown_circle,
                pin: None,
                expires: None,
                timed_release: false,
            }),
            Change::Confirm(active_binding),
            Change::Confirm(unknown_binding),
            leave(active_binding),
            leave(expired_binding),
            leave(unknown_binding),
        ];
        for query in queries {
            let empty_err = preview(&empty, e.person("ben"), basis, query.clone())
                .expect_err("unauthorized preview on empty state must fail");
            let populated_err = preview(&e.part, e.person("ben"), basis, query)
                .expect_err("unauthorized preview on populated state must fail");
            assert_eq!(empty_err, expected_refusal);
            assert_eq!(populated_err, expected_refusal);
            assert_eq!(postcard::to_allocvec(&empty_err).unwrap(), expected_bytes);
            assert_eq!(
                postcard::to_allocvec(&populated_err).unwrap(),
                expected_bytes
            );
        }
    }

    // Subject may preview leaving their own binding (active or expired) without a Grant basis.
    for own in [active_binding, expired_binding] {
        let seen = preview(&e.part, e.person("cal"), None, leave(own))
            .expect("subject may preview leaving their own binding");
        assert!(seen.impacts.contains(&Impact::Positive {
            subject: cal,
            circle: hidden_circle,
            added: false,
        }));
    }

    // Circle manager and Owner may preview/end an expired binding.
    let manager_seen = preview(
        &e.part,
        e.person("dee"),
        Some(dee_grant),
        leave(expired_binding),
    )
    .expect("circle manager may preview ending an expired binding");
    assert!(manager_seen.impacts.contains(&Impact::Positive {
        subject: cal,
        circle: hidden_circle,
        added: false,
    }));

    let owner_seen = preview(
        &e.part,
        e.person("ada"),
        Some(root(&e)),
        leave(expired_binding),
    )
    .expect("Owner may preview ending an expired binding");
    assert!(owner_seen.impacts.contains(&Impact::Positive {
        subject: cal,
        circle: hidden_circle,
        added: false,
    }));
    let end_set = ChangeSet {
        authored_under: Some(root(&e)),
        change_set_id: tid("owner-end-expired"),
        change: leave(expired_binding),
    };
    let end_act = e.sign("ada", end_set.kind(), payload(&end_set), 20);
    e.fold(&end_act).expect("Owner may end an expired binding");
    assert_eq!(
        e.part.binding_state(expired_binding, now),
        Some(BindingState::Ended)
    );
}
