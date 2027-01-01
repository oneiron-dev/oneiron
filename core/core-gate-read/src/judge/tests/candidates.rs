use super::*;
use core_grant::{EndChoice, Giver, Grant, GrantState, roles};

#[test]
fn powers_at_matches_individual_judgements_at_catalogue_scale() {
    use core_grant::access::{TABLE_LAST_USE, last_use_row};
    use core_grant::fold::DefaultLine;
    use core_grant::{Change as GrantChange, ChangeSet, Limit, LimitKind};

    let a = world("a");
    let b = world("b");
    let mut pack = notes();
    let bot = Holder::person(PersonId::of(&[b"bot"]));
    let verbs: Vec<_> = (0..650)
        .map(|i| {
            let name = Name::parse(&format!("notes.item{i}")).unwrap();
            VerbDecl::read(name, n("notes.query"), n("notes.items"))
        })
        .collect();
    let defaults = verbs
        .iter()
        .take(500)
        .map(|v| DefaultLine {
            holder: bot,
            role: None,
            powers: [v.power.clone()].into(),
            reach: Reach::Vault,
        })
        .collect();
    pack.verbs.extend(verbs);
    let mut p = People::with_defaults(&["ann", "bob"], &["bot"], defaults);
    let ann = p.holder("ann");
    let bob = p.holder("bob");
    let owner = p.grants.standing_of(&ann)[0].id;
    let pack_holder = pack_holder(&pack.name);
    let installed = p.give(pack_holder, &[n("notes.list")], Reach::Vault);
    p.give(bob, &[powers::GIVE, n("notes.show")], Reach::Vault);
    let paused = p.give(bot, &[n("notes.post")], Reach::Vault);
    let upgrade = core_pack::verbs::ACCEPT_UPGRADE;
    let branch = core_grant::act_power_name(upgrade.as_str()).unwrap();
    let explicit = p.give(bot, &[n("notes.list"), branch], Reach::Vault);
    for (by, role, names, kind) in [
        (
            "ann",
            Some(roles::MEMBER),
            BTreeSet::new(),
            GrantKind::Ordinary,
        ),
        (
            "bob",
            None,
            [n("notes.show")].into(),
            GrantKind::Delegate { ends: Moment(200) },
        ),
        (
            "ann",
            None,
            [n("notes.send")].into(),
            GrantKind::Support { ends: Moment(100) },
        ),
        (
            "ann",
            None,
            [n("notes.write"), n("notes.post")].into(),
            GrantKind::Proposal {
                end: EndChoice::Never,
            },
        ),
    ] {
        let give = Give::new(bot, role, names, Reach::Vault, kind);
        p.fold(by, act_kinds::GIVE, payload(&give)).unwrap();
    }
    let limit = ChangeSet {
        change_set_id: id("restrict one world"),
        authored_under: Some(owner),
        change: GrantChange::Block(Limit {
            subject: bot,
            reach: Reach::At(b),
            kind: LimitKind::Restrict {
                removes: [n("notes.list")].into(),
            },
            expires: None,
        }),
    };
    p.fold("ann", limit.kind(), payload(&limit)).unwrap();
    let invite = core_people::invitation::invite(
        &p.people,
        p.person("ann"),
        PersonKind::Human,
        "invited",
        id("this machine"),
        Moment(50),
        500,
        [3; 32],
        false,
    )
    .unwrap();
    let invitation = invite.invitation.clone();
    let rows = invite
        .batch(None, a)
        .unwrap()
        .put(last_use_row(owner, Moment(10), &a))
        .put(last_use_row(paused, Moment(10), &a))
        .put(last_use_row(explicit, Moment(90), &a));
    let mut core = core_declaration();
    core.kinds.extend(core_grant::kinds());
    core.kinds.extend(core_people::kinds());
    core.keys.extend(core_grant::access::setting_keys());
    core.act_powers = vec![core_pack_api::ActPowerDecl::shut(
        upgrade.clone(),
        core_decls::setting::Loss::SecretLeaving,
    )];
    let mut v = vault_with(&core, pack, Some(installed), rows);
    v.activate_notes();
    v.db.pause_after(50);
    let mut read = v.read(&p);
    let prove = |who| {
        let req = request(&p, who, "notes.list", ActInput::default());
        let ProvedActor::Person(proved) =
            prove_actor(&read, &req, &Origin::Host, &challenge()).unwrap()
        else {
            panic!("expected a person")
        };
        proved
    };
    let proved = prove("ann");
    let owner = ProvedActor::Person(Proved {
        owner_grade: true,
        ..proved
    });
    let limited_key = ProvedActor::Person(Proved {
        owner_grade: false,
        ..proved
    });
    let agent = ProvedActor::Person(Proved {
        owner_grade: false,
        ..prove("bot")
    });
    let carried = |second| ProvedActor::Carried {
        outer: CallId(id("outer")),
        first: ann,
        chain: vec![ann, second],
        owner_grade: true,
        sign_in_alone: false,
    };
    let invitee = ProvedActor::Invitee {
        proved: Proved {
            person: invitation.person,
            owner_grade: false,
            ..proved
        },
        invitation: invitation.id,
        kind: invitation.kind,
    };
    let accept = VerbDecl::read(INVITEE_VERBS[0].clone(), n("in"), n("out"));
    let role = VerbDecl::read(powers::START_PROJECT, n("in"), n("out"));
    let verbs: Vec<_> = read
        .tables
        .verbs
        .iter()
        .map(|v| &v.what.decl)
        .chain([&accept, &role])
        .collect();
    assert!(verbs.len() >= 650 && read.folded.grant.standing_of(&bot).len() >= 500);
    assert_eq!(
        pause_after(&read, &ParentChain::alone(a)).unwrap(),
        Value::Int(50)
    );
    assert!(
        read.folded
            .act_power_descriptor(&read.tables, &upgrade)
            .is_some()
    );
    for (actor, place) in [
        (&owner, a),
        (&limited_key, a),
        (&agent, a),
        (&agent, b),
        (&carried(bob), a),
        (&carried(pack_holder), a),
        (&invitee, a),
    ] {
        read.snapshot.note_reads();
        let listed = powers_at(&read, actor, &place);
        let answers: Vec<_> = verbs.iter().map(|verb| listed.gives(verb)).collect();
        let answer = |name: &Name| answers[verbs.iter().position(|v| v.name == *name).unwrap()];
        if actor == &agent {
            assert!(answer(&role.name) && answer(&n("notes.show")) && answer(&n("notes.write")));
            assert!(!answer(&n("notes.send")) && !answer(&n("notes.post")));
            assert_eq!(answer(&n("notes.list")), place == a);
            // The explicit grant is used both by an ordinary verb and by the act-power route.
            let before = core_store::thread_rows_read();
            let act = &read.tables.verbs.declared(&upgrade).unwrap().what.decl;
            assert!(listed.gives(act));
            assert_eq!(core_store::thread_rows_read(), before);
        }
        let tables = read.snapshot.reads_noted().unwrap();
        if actor == &owner {
            assert!(
                !tables.contains(&TABLE_LAST_USE),
                "a human Owner never pauses"
            );
        }
        for (verb, &given) in verbs.iter().zip(&answers) {
            // The ordinary judge has no proof-grade or explicit act-power route.
            let expected = if verb.power == upgrade && actor == &limited_key {
                false
            } else if verb.power == upgrade && actor == &agent {
                true
            } else {
                judge_power(&read, verb, actor, None, &place).is_ok()
            };
            assert_eq!(given, expected, "{} for {actor:?} at {place:?}", verb.name);
        }
    }
}

#[test]
fn owner_grade_is_required_only_for_the_direct_act_power_route() {
    use core_pack::verbs::ACCEPT_UPGRADE;
    let mut core = core_declaration();
    core.act_powers = vec![core_pack_api::ActPowerDecl::shut(
        ACCEPT_UPGRADE,
        core_decls::setting::Loss::SecretLeaving,
    )];
    let mut p = People::new(&["ann", "bea"], &[]);
    let bea = p.holder("bea");
    p.make_owner(p.person("bea"));
    let v = vault();
    let mut read = v.read(&p);
    let tables = Arc::new(put_together(&core, &[notes(), mail()]).unwrap());
    read.tables = tables.clone();
    Arc::make_mut(&mut read.folded).rooted = true;
    assert!(
        read.folded
            .act_power_descriptor(&tables, &ACCEPT_UPGRADE)
            .is_some()
    );
    let accept = &tables.verbs.get(&ACCEPT_UPGRADE).unwrap().decl;
    let list = &tables.verbs.get(&n("notes.list")).unwrap().decl;
    let place = world("a");
    let prove = |name| {
        let req = request(&p, name, "notes.list", ActInput::default());
        let ProvedActor::Person(proved) = judged(&read, &req).unwrap().actor else {
            panic!("person proof expected");
        };
        proved
    };
    let limited = prove("bea");
    for proved in [prove("ann"), limited] {
        for owner_grade in [true, false] {
            let actor = ProvedActor::Person(Proved {
                owner_grade,
                ..proved
            });
            let listed = powers_at(&read, &actor, &place);
            assert_eq!(listed.gives(accept), owner_grade);
            assert!(listed.gives(list));
        }
    }
    let branch = core_pack_api::act_power_name(ACCEPT_UPGRADE.as_str()).unwrap();
    p.give(bea, &[branch], Reach::At(place));
    Arc::make_mut(&mut read.folded).grant = p.grants.clone().into();
    let actor = ProvedActor::Person(Proved {
        owner_grade: false,
        ..limited
    });
    assert!(powers_at(&read, &actor, &place).gives(accept));
}

fn check_role(read: &ReadState, person: PersonId, place: Place, steward: bool) {
    let result = eval_act_power_candidate(
        read,
        &send_descriptor(),
        person,
        &Reach::At(place),
        &ParentChain::alone(place),
        false,
    );
    assert_eq!(
        result,
        (true, steward.then_some(roles::STEWARD)),
        "{person:?} at {place:?}"
    );
}

fn delegate_steward(p: &mut People, via: &str, to: PersonId) -> (GrantId, GrantId) {
    let parent = p.issue(
        p.owner,
        p.holder(via),
        &[powers::ASSIGN_ROLE, powers::GIVE],
        Reach::Vault,
        GrantKind::Ordinary,
        Some(roles::STEWARD),
    );
    let child = p.issue(
        via,
        Holder::person(to),
        &[],
        Reach::Vault,
        GrantKind::Delegate { ends: Moment(1000) },
        Some(roles::STEWARD),
    );
    (parent, child)
}

#[test]
fn an_explicit_act_power_survives_loss_of_a_delegated_role() {
    let a = project_place(world("a"), ProjectId(id("a")));
    let b = project_place(world("a"), ProjectId(id("b")));
    let branch = send_descriptor().branch_power().clone();
    let setup = || {
        let mut p = People::new(&["ann", "parent", "child"], &[]);
        let child = p.person("child");
        p.give(
            Holder::person(child),
            std::slice::from_ref(&branch),
            Reach::Vault,
        );
        let (parent, _) = delegate_steward(&mut p, "parent", child);
        (p, parent, child)
    };
    let (mut p, parent, child) = setup();
    let db = TestStore::new(&p, &room_declaration(), &[notes(), mail()]);
    let base = db.read_at(&p, 100);
    check_role(&base, child, a, true);
    let mut out = base.clone();
    Arc::make_mut(&mut out.folded)
        .people
        .put_out(&p.person("parent"));
    check_role(&out, child, a, false);
    p.take_back("ann", parent);
    check_role(&db.read_at(&p, 100), child, a, false);
    for removed in [
        powers::ASSIGN_ROLE,
        powers::ANSWER,
        powers::WORK,
        branch.clone(),
    ] {
        let (mut p, parent, child) = setup();
        p.narrow(parent, a, removed);
        let read = db.read_at(&p, 100);
        check_role(&read, child, a, false);
        check_role(&read, child, b, true);
    }
}

#[test]
fn an_agent_pause_removes_only_the_role_it_supplied_directly_or_through_a_delegate() {
    let mut p = People::new(&["ann", "child"], &["agent", "parent"]);
    let area = project_place(world("a"), ProjectId(id("a")));
    let mut db = TestStore::new(&p, &room_declaration(), &[notes(), mail()]);
    db.pause_after(50);
    let branch = send_descriptor().branch_power().clone();
    let agent = p.holder("agent");
    let child = p.person("child");
    let explicit = p.give(agent, std::slice::from_ref(&branch), Reach::Vault);
    p.give(Holder::person(child), &[branch], Reach::Vault);
    let direct = p.issue(
        "ann",
        agent,
        &[],
        Reach::Vault,
        GrantKind::Ordinary,
        Some(roles::STEWARD),
    );
    let (parent, delegate) = delegate_steward(&mut p, "parent", child);
    let vault = core_vault::log::log_place();
    db.last_use(explicit, vault, 90);
    db.last_use(direct, vault, 10);
    db.last_use(parent, vault, 10);
    let chain = ParentChain::alone(area);
    let allowed = |holder, basis| Allowed {
        under: vec![core_grant::Under { holder, basis }],
        line_maxima: BTreeMap::new(),
    };
    let delegated = allowed(Holder::person(child), core_grant::Basis::Grant(delegate));
    for now in [55, 59, 60, 100] {
        let read = db.read_at(&p, now);
        for person in [p.person("agent"), child] {
            check_role(&read, person, area, now < 60);
        }
        let result = not_paused(&read, &delegated, &chain);
        if now < 60 {
            result.unwrap();
        } else {
            assert_eq!(result.unwrap_err().word, core_grant::words::PAUSED);
        }
    }
    let owner = p.holder("ann");
    let grant = p
        .grants
        .standing_of(&owner)
        .into_iter()
        .find(|g| g.role == Some(roles::OWNER))
        .unwrap()
        .id;
    let read = db.read_at(&p, 100);
    reads::take();
    not_paused(
        &read,
        &allowed(owner, core_grant::Basis::Owner(grant)),
        &chain,
    )
    .unwrap();
    assert_eq!(
        reads::take()[reads::PAUSE],
        0,
        "a human owner never checks a pause setting"
    );
}

#[test]
fn role_fallback_checks_each_parent_reach_end_and_depth() {
    let mut p = People::new(&["ann", "parent"], &[]);
    let ann = p.person("ann");
    let parent = p.person("parent");
    let db = TestStore::new(&p, &room_declaration(), &[notes(), mail()]);
    let a = project_place(world("a"), ProjectId(id("a")));
    let b = project_place(world("a"), ProjectId(id("b")));
    let root = Grant::new(
        GrantId(id("root")),
        Holder::person(parent),
        Some(roles::STEWARD),
        [powers::ASSIGN_ROLE].into(),
        Reach::Vault,
        Giver::Person(ann),
        None,
        GrantKind::Ordinary,
    );
    let mut previous = (parent, root.id);
    let mut links = Vec::new();
    let mut people = Vec::new();
    for depth in 1..=9u8 {
        let person = PersonId::of(&[b"hop", &[depth]]);
        p.people.admit(person, PersonKind::Human);
        people.push(person);
        let holder = Holder::person(person);
        links.push(Grant::new(
            GrantId(Id::of(P, &[b"explicit", &[depth]])),
            holder,
            None,
            [send_descriptor().branch_power().clone()].into(),
            Reach::Vault,
            Giver::Person(ann),
            None,
            GrantKind::Ordinary,
        ));
        let gid = GrantId(Id::of(P, &[b"steward", &[depth]]));
        links.push(Grant::new(
            gid,
            holder,
            Some(roles::STEWARD),
            BTreeSet::new(),
            Reach::Vault,
            Giver::Person(previous.0),
            Some(previous.1),
            GrantKind::Delegate { ends: Moment(1000) },
        ));
        previous = (person, gid);
    }
    let mut restricted = root.clone();
    restricted.powers.insert(powers::GIVE);
    restricted.reach = Reach::At(b);
    let mut ending = root.clone();
    ending.powers.insert(powers::GIVE);
    ending.kind = GrantKind::OrdinaryEnding {
        end: EndChoice::At(Moment(500)),
    };
    for (grant, place, when, stands) in [
        (&root, a, 100, true),
        (&restricted, a, 100, false),
        (&restricted, b, 100, true),
        (&ending, a, 100, true),
        (&ending, a, 499, true),
        (&ending, a, 500, false),
        (&ending, a, 600, false),
    ] {
        let grants = std::iter::once(grant).chain(&links).cloned();
        p.grants = grant_part(&db.tables, grants.map(|g| (g, GrantState::Standing)));
        let read = db.read_at(&p, when);
        for (index, person) in people.iter().enumerate() {
            check_role(&read, *person, place, stands && index < 8);
        }
    }
}
