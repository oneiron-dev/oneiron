use super::*;
use crate::Change;
use crate::GrantTarget::Conditional;
use crate::circles::starter;

fn membership(subject: Holder, slot: &str) -> Membership {
    Membership { subject, circle: starter(slot), pin: None, expires: None, timed_release: false }
}

fn preview(
    v: &Vault, part: &GrantPart, who: &str, authored_under: Option<GrantId>, change: Change,
) -> Result<Preview, Refusal> {
    let set = ChangeSet { change_set_id: tid("preview-ask"), authored_under, change };
    let table = RoleTable::read(&v.table);
    part.preview(set, v.person(who), Moment(20), &v.people, table.as_ref(), &no_chain())
}

fn policy(v: &mut Vault, edit: impl FnOnce(&mut crate::access::Policy)) {
    let mut settings = v.part.policy().clone();
    edit(&mut settings);
    v.part.resolve_policy(settings);
}

fn change(v: &mut Vault, by: &str, change: Change, at: u64) -> SignedAct {
    let set = ChangeSet {
        authored_under: (by == "ada").then_some(v.owner_grant),
        change_set_id: Id::of(P, &[&v.seq.to_le_bytes(), &at.to_le_bytes()]),
        change,
    };
    v.sign(by, set.kind(), payload(&set), at)
}

fn commit(v: &mut Vault, by: &str, action: Change, at: u64) -> Id {
    let signed = change(v, by, action, at);
    v.fold(&signed).unwrap();
    signed.id().0
}

fn bind(v: &mut Vault, member: Membership, at: u64) -> BindingId {
    BindingId::of(&[&commit(v, "ada", Change::Bind(member), at).to_stored()])
}

fn leave(binding: BindingId) -> Change {
    Change::Leave(EndMembership { binding, keep: BTreeSet::new() })
}

fn block(subject: Holder) -> Change {
    Change::Block(Limit { subject, reach: Reach::Vault, kind: LimitKind::Deny, expires: None })
}

fn clause(env: &mut Vault, by: &str, basis: GrantId, circle: &str, power: Name) -> SignedAct {
    let grant = GiveV2 {
        target: Conditional(starter(circle)),
        powers: [power].into(),
        reach: Reach::Vault,
        authored_under: basis,
        regime: Regime::Bound { sponsor_basis: basis },
        parents: BTreeSet::new(),
        change_set_id: tid(circle),
        kind: GrantKind::Ordinary,
    };
    env.sign(by, act_kinds::GIVE_V2, payload(&grant), 10)
}

fn live(v: &Vault, who: Holder, power: Name, at: u64) -> crate::Verdict {
    judge(&who, &power, &Reach::Vault, &v.part, &v.table, &v.people, &no_chain(), Moment(at))
}

fn yes(v: &Vault, who: Holder, power: Name) -> bool {
    live(v, who, power, 20).is_yes()
}

#[test]
fn p08_concurrent_add_expansion_permutations_converge_without_silent_widening() {
    let mut e = Vault::new(&["ada", "ben", "cal"]);
    let basis = e.owner_grant;
    let (ben, cal) = (e.holder("ben"), e.holder("cal"));
    let old = e.part.template(starter("work")).next().unwrap().id;
    let add = change(&mut e, "ada", Change::Bind(membership(ben, "guests")), 10);
    let race = [
        add.clone(),
        clause(&mut e, "ada", basis, "guests", powers::WORK),
        clause(&mut e, "ada", basis, "family", powers::ARCHIVE),
        e.sign("ada", act_kinds::TAKE_BACK, payload(&TakeBack { grant: old }), 10),
    ];
    let initial = e.part.clone();
    let mut expected = None;
    for others in crate::tests::ORDERS_3 {
        for slot in 0..4 {
            let mut order = others.to_vec();
            order.insert(slot, 3);
            e.part = initial.clone();
            let next = e.concurrent(order.into_iter().map(|i| &race[i]));
            assert_eq!(expected.get_or_insert_with(|| next.clone()), &next);
            e.part = next;
            assert!(yes(&e, ben, powers::READ));
            assert!(!yes(&e, ben, powers::WORK));
        }
    }
    e.history.extend(race.iter().map(|a| a.id()));
    let id = BindingId::of(&[&add.id().0.to_stored()]);
    commit(&mut e, "ada", Change::Confirm(id), 10);
    assert!(yes(&e, ben, powers::WORK));
    let mut pinned = membership(cal, "guests");
    pinned.pin = Some(e.part.template(starter("guests")).map(|c| c.id).collect());
    bind(&mut e, pinned, 10);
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
    e.submit("ada", act_kinds::GIVE_V2, &direct, 11).unwrap();
    e.submit("ada", act_kinds::TAKE_BACK, &TakeBack { grant: grant_of(&edit) }, 12).unwrap();
    assert!(yes(&e, ben, powers::ARCHIVE));
    commit(&mut e, "ada", block(ben), 10);
    for power in [powers::ARCHIVE, powers::READ, powers::WORK] {
        assert!(!yes(&e, ben, power));
    }
}

#[test]
fn p08_overlapping_rooms_via_bindings_kept_exception_sponsor_loss_fallback_none_hops_cycle() {
    let mut e = Vault::new(&["ada", "ben", "cal", "dee"]);
    let (ben, dee) = (e.holder("ben"), e.holder("dee"));
    let remote = Holder::person(tid("remote"));
    let a = bind(&mut e, membership(remote, "collaborators"), 10);
    let b = bind(&mut e, membership(remote, "inner"), 10);
    bind(&mut e, membership(ben, "guests"), 10);
    assert!(yes(&e, remote, powers::WORK));
    assert!(!yes(&e, ben, powers::WORK));
    let room = tid("room");
    let exception = tid("exception");
    for id in [room, exception] {
        let delta = MaterializedDelta { id, kind: DeltaKind::Room, via: [a, b].into(), kept: false };
        commit(&mut e, "ada", Change::Materialize(delta), 10);
    }
    let now = Moment(20);
    commit(&mut e, "ada", leave(a), 10);
    assert_eq!(e.part.delta(room, now).unwrap().via, [b].into());
    let last = Change::Leave(EndMembership { binding: b, keep: [exception].into() });
    let preview = preview(&e, &e.part, "ada", Some(e.owner_grant), last.clone()).unwrap();
    assert!(preview.impacts.contains(&Impact::Delta { id: room, standing: false, kept: false }));
    assert!(e.part.delta(room, now).unwrap().standing());
    commit(&mut e, "ada", last, 10);
    assert!(!e.part.delta(room, now).unwrap().standing());
    let kept = e.part.delta(exception, now).unwrap();
    assert!(kept.via.is_empty() && kept.kept && kept.standing());

    let grant = e.give("ada", "cal", None, &[powers::GIVE, powers::WORK]).unwrap();
    let give = clause(&mut e, "cal", grant, "guests", powers::WORK);
    e.fold(&give).unwrap();
    assert!(yes(&e, ben, powers::WORK));
    for (max_hops, allowed) in [(0, false), (12, true)] {
        policy(&mut e, |p| p.max_hops = max_hops);
        assert_eq!(yes(&e, ben, powers::WORK), allowed);
    }
    e.submit("ada", act_kinds::TAKE_BACK, &TakeBack { grant }, 15).unwrap();
    assert!(!yes(&e, ben, powers::WORK));
    let fallback = |v: &Vault| {
        crate::judge_unverified(
            remote, &powers::READ, &Reach::Vault, &v.part, RoleTable::read(&v.table).as_ref(),
            &v.people, &no_chain(), now,
        )
        .is_yes()
    };
    let guests = Some(starter("guests"));
    for (unverified, unclassified) in [(guests, guests), (None, guests), (None, None)] {
        policy(&mut e, |p| p.fallback = Fallback { unverified, unclassified });
        assert_eq!(fallback(&e), unverified.is_some());
        assert_eq!(yes(&e, dee, powers::READ), unclassified.is_some());
    }
    let x = GrantId(tid("x"));
    let y = GrantId(tid("y"));
    for (id, parent) in [(x, y), (y, x)] {
        let cycle = Grant::new(
            id, dee, None, set(&[powers::READ]), Reach::Vault, Giver::Person(e.person("ada")),
            Some(parent), GrantKind::Delegate { ends: Moment(100) },
        );
        e.part.insert(cycle, GrantState::Standing, None);
    }
    policy(&mut e, |p| p.max_hops = usize::MAX);
    assert!(!yes(&e, dee, powers::READ));
    // A malformed cycle can be rejected by standing_of before the authority walk.
    let walk = crate::judge::grant_gives(
        &e.part, x, &powers::READ, &Reach::Vault, RoleTable::read(&e.table).as_ref(),
        &e.people, &no_chain(), now, false, 0, None,
    );
    assert!(walk.unwrap().is_none());
}

#[test]
fn p08_retroactive_circle_restriction_does_not_suppress_departed_members() {
    let mut e = Vault::new(&["ada", "ben", "cal", "dee"]);
    let (ben, cal, dee) = (e.holder("ben"), e.holder("cal"), e.holder("dee"));
    let state = |v: &Vault, binding, at| v.part.binding_state(binding, Moment(at)).unwrap();
    let read = |v: &Vault, who, at| live(v, who, powers::READ, at).is_yes();
    for who in [ben, cal] {
        let grant = Give::new(who, None, set(&[powers::READ]), Reach::Vault, GrantKind::Ordinary);
        e.submit("ada", act_kinds::GIVE, &grant, 5).unwrap();
        assert!(read(&e, who, 10));
    }

    let left = bind(&mut e, membership(ben, "guests"), 10);
    commit(&mut e, "ben", leave(left), 15);
    assert_eq!(state(&e, left, 16), BindingState::Ended);
    let expiring = Membership { expires: Some(Moment(25)), ..membership(ben, "guests") };
    let expired = bind(&mut e, expiring, 16);
    assert_eq!(state(&e, expired, 24), BindingState::Active);
    assert_eq!(state(&e, expired, 25), BindingState::Ended);

    let removed = bind(&mut e, membership(dee, "guests"), 16);
    let dee_id = e.person("dee");
    holder_went_out(&mut e.part, dee_id, Some(ActId(tid("dee put out"))));
    assert_eq!(state(&e, removed, 20), BindingState::Ended);
    let active = bind(&mut e, membership(cal, "guests"), 16);
    assert_eq!(state(&e, active, 25), BindingState::Active);

    let mut guests = e.part.circles().find(|c| c.id == starter("guests")).unwrap().clone();
    guests.restrictions.insert(powers::READ);
    commit(&mut e, "ada", Change::Circle(guests), 30);
    for previous in [left, expired, removed] {
        assert_eq!(state(&e, previous, 35), BindingState::Ended);
    }
    assert!(read(&e, ben, 35));
    assert!(!read(&e, cal, 35));

    commit(&mut e, "cal", leave(active), 36);
    assert_eq!(state(&e, active, 37), BindingState::RestrictionsOnly);
    assert!(!read(&e, cal, 37));
    commit(&mut e, "ada", Change::ReleaseRestrictions(active), 40);
    assert_eq!(state(&e, active, 41), BindingState::Ended);
    assert!(read(&e, cal, 41));
}

#[test]
fn p08_late_bind_unseen_put_out_ends_only_itself_not_other_valid_bindings() {
    use core_people::acts::{
        KIND_PERSON_LET_BACK_IN, KIND_PERSON_PUT_OUT, LetBackIn, PutOut, PutOutHow,
    };
    use core_people::{Handed, Power, Rooting};

    let mut e = Vault::new(&["ada", "ben"]);
    let ben_id = e.person("ben");
    let ben = e.holder("ben");
    let ada_pub = e.ks.public(&e.keys["ada"].1).unwrap();
    let initial_part = e.part.clone();
    let people_before_out = e.people.clone();
    let history_before_out = e.history.clone();

    let b1_act = change(&mut e, "ada", Change::Bind(membership(ben, "guests")), 10);
    let b1 = BindingId::of(&[&b1_act.id().0.to_stored()]);

    let removed = PutOut { person: ben_id, how: PutOutHow::Remove };
    let out = e.sign("ada", KIND_PERSON_PUT_OUT, payload(&removed), 15);
    let back = e.sign("ada", KIND_PERSON_LET_BACK_IN, payload(&LetBackIn { person: ben_id }), 20);
    for (act, at, admitted) in [(&out, 15, false), (&back, 20, true)] {
        let handed = Handed {
            power: Power::Holds,
            signer_is_owner: Some(true),
            let_back_in_opened: admitted,
            ..Handed::new(Rooting::SelfHosted { root: ada_pub }, Moment(at))
        };
        core_people::fold_act(&mut e.people, act, &handed).unwrap();
        assert_eq!(e.people.is_in(&ben_id), admitted);
        assert!(e.people.erased_by(&ben_id).contains(&out.id()));
    }
    let mut history_after_out = history_before_out.clone();
    history_after_out.extend([out.id(), back.id()]);
    let b2_act = change(&mut e, "ada", Change::Bind(membership(ben, "collaborators")), 25);
    let b2 = BindingId::of(&[&b2_act.id().0.to_stored()]);

    // People is projected at arrival. Each signed binding retains its original parents.
    enum Step { Old, Readmit, New }
    use Step::*;
    let mut reference = None;
    for order in [[Old, Readmit, New], [Readmit, New, Old], [Readmit, Old, New]] {
        let mut part = initial_part.clone();
        let mut people = &people_before_out;
        for step in order {
            let (act, history) = match step {
                Old => (&b1_act, &history_before_out),
                New => (&b2_act, &history_after_out),
                Readmit => {
                    holder_went_out(&mut part, ben_id, Some(out.id()));
                    people = &e.people;
                    continue;
                }
            };
            fold_act(&mut part, act, people, &e.table, &no_chain(), history).unwrap();
        }
        assert_eq!(part.binding_state(b1, Moment(30)), Some(BindingState::Ended));
        assert_eq!(part.binding_state(b2, Moment(30)), Some(BindingState::Active));
        assert_eq!(reference.get_or_insert_with(|| part.clone()), &part);
        e.part = part;
        assert!(live(&e, ben, powers::WORK, 30).is_yes());
    }
}

#[test]
fn p08_remote_visitor_conditional_clause_passes_judge_under() {
    let mut e = Vault::new(&["ada", "ben"]);
    let ada_root = e.owner_grant;
    let ben = e.holder("ben");
    let visitor = Holder::person(tid("remote visitor"));
    assert!(!e.people.is_in(&PersonId(visitor.id)));

    let conditional = clause(&mut e, "ada", ada_root, "stranger", powers::READ);
    e.fold(&conditional).unwrap();
    let admitted = grant_of(&conditional);
    let direct = e.give("ada", "ben", None, &[powers::READ]).unwrap();
    let table = RoleTable::read(&e.table);
    let under = |v: &Vault, grant, who| {
        crate::judge_under(
            grant, &who, &powers::READ, &Reach::Vault, &v.part,
            table.as_ref(), &v.people, &no_chain(), Moment(20),
        )
    };
    let stranger = Some(starter("stranger"));
    policy(&mut e, |p| p.fallback = Fallback { unverified: stranger, unclassified: stranger });
    for verdict in [live(&e, visitor, powers::READ, 20), under(&e, admitted, visitor)] {
        assert_eq!(verdict.into_result().unwrap().under[0].basis, Basis::Grant(admitted));
    }

    policy(&mut e, |p| p.fallback.unclassified = None);
    let fallback = crate::judge_unverified(
        visitor, &powers::READ, &Reach::Vault, &e.part,
        table.as_ref(), &e.people, &no_chain(), Moment(20),
    );
    assert!(fallback.is_yes());
    assert!(under(&e, admitted, visitor).is_yes());
    assert_eq!(word_of(under(&e, direct, visitor)), words::NOT_STANDING);
    let ben_id = e.person("ben");
    e.people.put_out(&ben_id);
    assert_eq!(word_of(under(&e, admitted, ben)), words::NOT_STANDING);

    policy(&mut e, |p| p.fallback.unclassified = stranger);
    commit(&mut e, "ada", block(visitor), 10);
    assert!(!yes(&e, visitor, powers::READ));
    assert_eq!(word_of(under(&e, admitted, visitor)), words::MISSING_POWER);
}

#[test]
fn grant_preview_hides_circles_and_active_or_expired_bindings_from_non_managers() {
    let mut e = Vault::new(&["ada", "ben", "cal", "dee"]);
    let cal = e.holder("cal");
    let hidden_reach = Reach::At(Place::whole_world(tid("hidden-world")));
    let manager = |v: &mut Vault, name, reach| {
        let give = v.give_act(
            "ada", v.holder(name), None, &[powers::ASSIGN_ROLE], reach, GrantKind::Ordinary,
        );
        v.fold(&give).unwrap();
        grant_of(&give)
    };
    let ben_grant = manager(&mut e, "ben", Reach::At(Place::whole_world(tid("other-world"))));
    let dee_grant = manager(&mut e, "dee", hidden_reach);
    let empty = e.part.clone();
    let hidden_circle = CircleRef(tid("hidden-circle"));
    let hidden = Circle {
        id: hidden_circle, label: "hidden".into(), reach: hidden_reach,
        membership_envelope: BTreeSet::new(),
        restrictions: BTreeSet::new(),
        obligations: BTreeSet::new(),
    };
    commit(&mut e, "ada", Change::Circle(hidden), 10);
    let member = |circle, expires| Membership {
        subject: cal, circle, pin: None, expires, timed_release: false,
    };
    let active = bind(&mut e, member(hidden_circle, None), 10);
    let expired = bind(&mut e, member(hidden_circle, Some(Moment(15))), 10);
    let unknown_circle = CircleRef(tid("no-such-circle"));
    let unknown_binding = BindingId::of(&[b"no-such-binding"]);
    let now = Moment(20);
    let expected_refusal = Refusal::new(
        words::GIVER_LACKS_POWER,
        "binding needs membership authority here",
    );
    let expected_bytes = postcard::to_allocvec(&expected_refusal).unwrap();

    for basis in [None, Some(ben_grant)] {
        for query in [
            Change::Bind(member(hidden_circle, None)),
            Change::Bind(member(unknown_circle, None)),
            Change::Confirm(active),
            Change::Confirm(unknown_binding),
            leave(active),
            leave(expired),
            leave(unknown_binding),
        ] {
            for snapshot in [&empty, &e.part] {
                let error = preview(&e, snapshot, "ben", basis, query.clone()).unwrap_err();
                assert_eq!(error, expected_refusal);
                assert_eq!(postcard::to_allocvec(&error).unwrap(), expected_bytes);
            }
        }
    }

    for (name, basis, binding) in [
        ("cal", None, active),
        ("cal", None, expired),
        ("dee", Some(dee_grant), expired),
        ("ada", Some(e.owner_grant), expired),
    ] {
        let seen = preview(&e, &e.part, name, basis, leave(binding)).unwrap();
        assert!(seen.impacts.contains(&Impact::Positive {
            subject: cal, circle: hidden_circle, added: false,
        }));
    }
    commit(&mut e, "ada", leave(expired), 20);
    assert_eq!(e.part.binding_state(expired, now), Some(BindingState::Ended));
}
