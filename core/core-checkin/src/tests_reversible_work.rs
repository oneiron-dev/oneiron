//! Row checkin-reversible-work-never-asks: a person the role table has no cell for (an agent let in and given its
//! powers by name, with no role) is asked nothing for ordinary reversible work inside the vault. It is a default: one
//! row makes it ask, and nothing else that person does is loosened by it.

use super::*;

/// An agent let in and given its powers by name: no role.
fn newcomer() -> Actor {
    Actor {
        person: person("newcomer"),
        kind: PersonKind::Agent,
        role: None,
        is_owner: false,
    }
}

fn row(about: Subject, at: Reach, whom: Whom, mode: Mode, author: Author) -> ModeRow {
    ModeRow {
        id: mode_row_id(&about, &at, &whom, &author),
        about,
        at,
        whom,
        mode,
        author,
    }
}

/// The mode in force for `who` under these rows, and the decision: the power held, no model's answer, one Owner.
fn under(rows: &[ModeRow], a: &Act, who: &Actor) -> (ModeInForce, Decision) {
    let rows = ModeRows {
        rows: rows.to_vec(),
        unreadable: 0,
    };
    let mode = mode_in_force(
        &rows,
        &shipped_role_defaults(),
        a,
        who,
        &chain_of("p1", None),
    );
    let decision = decide_for(a, who, &yes(), &mode, None, 1);
    (mode, decision)
}

/// The promise. With no row the work goes, on the plain basis "never ask" and with no row named, whether its verb
/// names a way back, a backup or nothing. The same holds for a role the table does not name and for a human: the
/// default speaks for whoever has no cell, and every role that has one reads the same.
#[test]
fn a_person_with_no_role_and_no_row_does_reversible_work_with_no_ask() {
    let of_no_table = Actor {
        role: Some(Name::new("role.of_no_table")),
        ..newcomer()
    };
    let human = Actor {
        kind: PersonKind::Human,
        ..newcomer()
    };
    for undo in [
        Undo::Undoable,
        Undo::BackupOnly { days: 90 },
        Undo::Unstated,
    ] {
        let work = act(classes::REVERSIBLE_WORK, &[Name::new("notes.kept")], undo);
        for who in [&newcomer(), &of_no_table, &human] {
            let (mode, decision) = under(&[], &work, who);
            assert_eq!(
                (mode.mode, mode.start),
                (Mode::NeverAsk, Start::ReversibleWork),
                "{undo:?} by {who:?}"
            );
            assert_eq!(
                decision,
                Decision::Go(GoBasis::NeverAsk {
                    bypassed_by: vec![]
                }),
                "{undo:?} by {who:?}"
            );
        }
    }
    let table = shipped_role_defaults();
    for role in [
        roles::OWNER,
        roles::DEPUTY,
        roles::ADMIN,
        roles::STEWARD,
        roles::MEMBER,
        roles::DELEGATE,
    ] {
        assert_eq!(
            table.get(&classes::REVERSIBLE_WORK, &role),
            Some(Mode::NeverAsk),
            "{role}: no looser than a role"
        );
    }
}

/// One row away: any one row that applies makes the same act ask, whoever wrote it and wherever it stands, and "ask
/// when unsure" asks when no model is sure. A row for someone else, or for another project, changes nothing.
#[test]
fn one_row_makes_the_same_work_ask_again() {
    let (work, who) = (
        act(
            classes::REVERSIBLE_WORK,
            &[Name::new("notes.kept")],
            Undo::Undoable,
        ),
        newcomer(),
    );
    let class = || Subject::Class(classes::REVERSIBLE_WORK);
    let only = Whom::Person(who.person);
    let here = Reach::At(project_place("p1"));
    let holder = Author::PolicyHolder(person("owner1"));
    let one_row = |mode: Mode| {
        [
            row(class(), Reach::Vault, Whom::Everyone, mode, holder),
            row(class(), Reach::Vault, only.clone(), mode, holder),
            row(class(), here.clone(), only.clone(), mode, holder),
            row(
                Subject::Effect(Name::new("notes.kept")),
                Reach::Vault,
                Whom::Everyone,
                mode,
                holder,
            ),
            row(
                class(),
                Reach::Vault,
                only.clone(),
                mode,
                Author::Parent(person("parent1")),
            ),
            row(
                class(),
                Reach::Vault,
                only.clone(),
                mode,
                Author::Itself(who.person),
            ),
        ]
    };
    for mode in [Mode::AlwaysAsk, Mode::AskWhenUnsure] {
        for one in one_row(mode) {
            let (in_force, decision) = under(std::slice::from_ref(&one), &work, &who);
            assert_eq!(in_force.mode, mode, "{one:?}");
            let Decision::Ask(plan) = decision else {
                panic!("the row makes it ask: {one:?}")
            };
            assert_eq!((plan.to, plan.mode), (AskTo::Ladder, mode), "{one:?}");
        }
    }
    for not_his in [
        row(
            class(),
            Reach::Vault,
            Whom::Person(person("someone else")),
            Mode::AlwaysAsk,
            holder,
        ),
        row(
            class(),
            Reach::Vault,
            Whom::Role(roles::MEMBER),
            Mode::AlwaysAsk,
            holder,
        ),
        row(
            class(),
            Reach::At(project_place("p2")),
            only.clone(),
            Mode::AlwaysAsk,
            holder,
        ),
    ] {
        let (mode, decision) = under(std::slice::from_ref(&not_his), &work, &who);
        assert_eq!(mode.start, Start::ReversibleWork, "{not_his:?}");
        assert!(matches!(decision, Decision::Go(_)), "{not_his:?}");
    }
    let unreadable = ModeRows {
        rows: vec![],
        unreadable: 1,
    };
    let chain = chain_of("p1", None);
    assert_eq!(
        mode_in_force(&unreadable, &shipped_role_defaults(), &work, &who, &chain).mode,
        Mode::AlwaysAsk
    );
}

/// What the canon gates stays gated for the same agent with no row: every other class, whatever way back its verb
/// names; reversible work declared one-way; every guarded effect; another person's own data; and any write under a
/// Grant that only proposes.
#[test]
fn everything_else_the_same_agent_does_still_asks() {
    let who = newcomer();
    let others = act_classes()
        .into_iter()
        .map(|c| c.class)
        .filter(|class| *class != classes::REVERSIBLE_WORK);
    let other_classes = others.chain([
        classes::STANDING_GRANT_WORK,
        Name::new("checkin.class.of_no_list"),
    ]);
    let mut asks: Vec<Act> = other_classes
        .map(|class| act(class, &[], Undo::Undoable))
        .collect();
    for class in [
        classes::OUTBOUND_SEND,
        classes::SPEND_ABOVE_CAP,
        classes::ERASE,
        classes::VAULT_DELETE,
    ] {
        assert!(
            asks.iter().any(|a| a.class == class),
            "{class} is among them"
        );
    }
    asks.push(act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent));
    asks.push(act(classes::REVERSIBLE_WORK, &[], Undo::OneWay));
    asks.push(act(classes::REVERSIBLE_WORK, &[], Undo::OneWayOnceSent));
    for a in &asks {
        let (mode, decision) = under(&[], a, &who);
        assert_eq!(
            (mode.mode, mode.start),
            (Mode::AlwaysAsk, Start::NoDefault),
            "{a:?}"
        );
        assert!(matches!(decision, Decision::Ask(_)), "{a:?}");
    }
    for effect in GuardedEffect::ALL {
        let guarded = act(classes::REVERSIBLE_WORK, &[effect.name()], Undo::Undoable);
        let (mode, decision) = under(&[], &guarded, &who);
        assert_eq!(
            (mode.mode, mode.floor),
            (Mode::AlwaysAsk, true),
            "{effect:?}"
        );
        let Decision::Ask(plan) = decision else {
            panic!("a guarded effect asks: {effect:?}")
        };
        let to = if effect == GuardedEffect::WorldWideningByAgent {
            AskTo::Affected
        } else {
            AskTo::Ladder
        };
        assert_eq!(
            (plan.to, plan.mode, plan.silence),
            (to, Mode::AlwaysAsk, Silence::Hold),
            "{effect:?}"
        );
    }

    let work = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    let about = person("someone else");
    let anothers = Act {
        own_data: Some(OwnData {
            about,
            standing_yes: false,
        }),
        ..work.clone()
    };
    let (_, decision) = under(&[], &anothers, &who);
    assert!(
        matches!(decision, Decision::Ask(plan) if plan.to == AskTo::OwnData(about)),
        "that person is asked"
    );

    let (mode, decision) = under(&[], &work, &who);
    let classes = act_classes();
    let input = DecideIn {
        act: &work,
        actor: &who,
        power: &yes(),
        mode: &mode,
        class: classes.iter().find(|c| c.class == work.class),
        standing: None,
        model: None,
        live_owners: 1,
        veto_window_ms: 0,
    };
    let Decision::Ask(plan) = crate::decide::require_proposal_ask(&input, decision) else {
        panic!("a proposal waits for its yes")
    };
    assert_eq!(
        (plan.to, plan.mode, plan.silence),
        (AskTo::Ladder, Mode::AlwaysAsk, Silence::Hold)
    );
}

/// The default speaks for a person's OWN work and for no one else. A machine, or a pack outside its own standing Grant,
/// is handed to Check-in in the same form as an agent with no role, and the Gate asks this composition for it: the
/// same work asks, until a row of the Owner's lets it go.
#[test]
fn a_machine_or_a_pack_still_asks_for_the_same_work_until_a_row_lets_it() {
    let (work, machine) = (
        act(classes::REVERSIBLE_WORK, &[], Undo::Undoable),
        newcomer(),
    );
    let (defaults, chain) = (shipped_role_defaults(), chain_of("p1", None));
    let mode =
        mode_in_force_by_row_or_role(&ModeRows::default(), &defaults, &work, &machine, &chain);
    assert_eq!(
        (mode.mode, mode.start.clone()),
        (Mode::AlwaysAsk, Start::NoDefault)
    );
    assert!(matches!(
        decide_for(&work, &machine, &yes(), &mode, None, 1),
        Decision::Ask(_)
    ));
    let (about, by) = (
        Subject::Class(classes::REVERSIBLE_WORK),
        Author::PolicyHolder(person("owner1")),
    );
    let never = row(about, Reach::Vault, Whom::Everyone, Mode::NeverAsk, by);
    let rows = ModeRows {
        rows: vec![never.clone()],
        unreadable: 0,
    };
    let mode = mode_in_force_by_row_or_role(&rows, &defaults, &work, &machine, &chain);
    let went = decide_for(&work, &machine, &yes(), &mode, None, 1);
    assert_eq!(went, Decision::Go(GoBasis::NeverAskByRow(vec![never.id])));
}

/// Nor does the default make anyone an answerer of another's ask. An agent with the power, no role and no row is on no
/// rung, as before: were it on one, the ask would wait there a whole rung before the Owner is shown it. A row or a
/// role that lets the agent do the act with no ask puts it on the rung of the holders, before the Owner's.
#[test]
fn a_person_with_no_role_and_no_row_answers_no_ask_of_another() {
    let work = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    let owner = person("owner1");
    let (about, by) = (
        Subject::Class(classes::REVERSIBLE_WORK),
        Author::PolicyHolder(owner),
    );
    let never = row(
        about,
        Reach::Vault,
        Whom::Person(newcomer().person),
        Mode::NeverAsk,
        by,
    );
    let with_row = ModeRows {
        rows: vec![never],
        unreadable: 0,
    };
    let member = Actor {
        role: Some(roles::MEMBER),
        ..newcomer()
    };
    let rungs = |holder: Actor, rows: &ModeRows| {
        let holds = Candidate {
            actor: holder.clone(),
            holds_power: true,
        };
        let owners = Candidate {
            actor: Actor {
                person: owner,
                is_owner: true,
                ..newcomer()
            },
            holds_power: true,
        };
        let candidates = BTreeMap::from([(holder.person, holds), (owner, owners)]);
        let values = LadderValues {
            spawn_parent: None,
            companion_of: None,
            seats: None,
            pays: None,
            holders: vec![holder.person],
            owners: vec![owner],
            affected: Vec::new(),
            candidates: &candidates,
        };
        let never = asker("another agent").never_answers();
        let (d, chain) = (shipped_role_defaults(), chain_of("p1", None));
        let l = ladder(
            AskTo::Ladder,
            &values,
            &work,
            &never,
            rows,
            &d,
            &chain,
            1_000,
        );
        l.rungs
            .into_iter()
            .map(|r| (r.kind, r.people))
            .collect::<Vec<_>>()
    };
    let (holders, owners) = (
        (RungKind::Holders, vec![newcomer().person]),
        (RungKind::Owners, vec![owner]),
    );
    assert_eq!(
        rungs(newcomer(), &ModeRows::default()),
        [owners.clone()],
        "the Owner is asked at once"
    );
    assert_eq!(
        rungs(newcomer(), &with_row),
        [holders.clone(), owners.clone()]
    );
    assert_eq!(rungs(member, &ModeRows::default()), [holders, owners]);
}
