//! The second pass: an Owner's erase held for his own confirm, the markers an ask owes cleared in
//! the act's commit, the end of silence for every kind of ask, and the Gate's small asks.

use core_schedule::JobDeclRules;
use super::*;
use core_decls::setting::Value;
use core_setting::Direction;
use core_decls::setting::SetBy;
use core_rows::store::Op;

fn owners_values<'a>(owners: &[&str], candidates: &'a BTreeMap<PersonId, Candidate>) -> LadderValues<'a> {
    LadderValues {
        spawn_parent: None,
        companion_of: None,
        seats: None,
        pays: None,
        holders: Vec::new(),
        owners: owners.iter().map(|o| person(o)).collect(),
        affected: Vec::new(),
        candidates,
    }
}

fn ladder_for(plan: &AskPlan, a: &Act, by: &Asker, owners: &[&str]) -> Ladder {
    let none = BTreeMap::new();
    ladder(plan.to, &owners_values(owners, &none), a, &by.never_answers(), &ModeRows::default(), &shipped_role_defaults(), &chain_of("p1", None), 1_000)
}

fn erase() -> Act {
    act(classes::ERASE, &[effects::ERASE], Undo::OneWay)
}

fn as_human(name: &str) -> Asker {
    Asker { kind: PersonKind::Human, ..asker(name) }
}

fn keyed(ask: AskId, by: &str) -> AnswerGiven {
    AnswerGiven { proof: ProofKind::HolderKey, strength: Strength::Key, ..given(ask, by, Reply::ApproveOnce) }
}

// ---------------------------------------------------------------------------------------------
// 1. The Owner's erase: one confirm on his own proof
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// 2. Fewer commits for an ask: the markers cleared in the act's own commit
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// 3. The end of silence, for every kind of ask
// ---------------------------------------------------------------------------------------------

fn silence_of(v: &Vault, ask: AskId) -> SilenceEnd {
    end_of_silence(&v.ask(ask))
}

// ---------------------------------------------------------------------------------------------
// 4. The Gate's small asks
// ---------------------------------------------------------------------------------------------

#[test]
fn the_quorum_and_an_agent_rungs_wait_are_settings() {
    let decls = setting_keys();
    for key in [keys::AGENT_RUNG_WAIT_MS, keys::QUORUM_HOLDERS] {
        assert!(decls.iter().any(|d| d.name == key), "{key} is declared");
    }
    let quorum = decls.iter().find(|d| d.name == keys::QUORUM_HOLDERS).expect("declared");
    assert_eq!(quorum.default, Value::Int(0), "by default no quorum is wanted");
    let agent_wait = decls.iter().find(|d| d.name == keys::AGENT_RUNG_WAIT_MS).expect("declared");
    assert_eq!(
        (&agent_wait.default, agent_wait.absent),
        (&Value::Absent, Some(core_decls::setting::AbsentEnd::Loosest)),
        "agent rung wait starts absent"
    );
    assert_eq!(agent_rung_wait_of(&agent_wait.default), None);
    assert_eq!(agent_rung_wait_of(&Value::Int(50)), Some(50));

    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let candidate = |name: &str, kind: PersonKind, role: Name| (person(name), Candidate { actor: actor(name, kind, role), holds_power: true });
    let candidates: BTreeMap<PersonId, Candidate> =
        [candidate("bot", PersonKind::Agent, roles::OWNER), candidate("parent1", PersonKind::Human, roles::OWNER)].into_iter().collect();
    let mut values = owners_values(&["parent1"], &candidates);
    values.spawn_parent = Some(SpawnParent { agent: person("kid").0, parent: person("bot").0, work: WorkId(id("work")) });
    let no_agent_wait = RungWaits {
        person_ms: 1_000,
        agent_ms: agent_rung_wait_of(&agent_wait.default),
    };
    let free = ladder_with_waits(
        AskTo::Ladder,
        &values,
        &a,
        &BTreeSet::new(),
        &ModeRows::default(),
        &shipped_role_defaults(),
        &chain_of("p1", None),
        no_agent_wait,
    );
    assert_eq!(
        free.rungs
            .iter()
            .map(|r| (r.kind, r.waits_ms))
            .collect::<Vec<_>>(),
        vec![(RungKind::Grantor, None), (RungKind::Owners, Some(1_000))]
    );
    let waits = RungWaits { person_ms: 1_000, agent_ms: Some(50) };
    let l = ladder_with_waits(AskTo::Ladder, &values, &a, &BTreeSet::new(), &ModeRows::default(), &shipped_role_defaults(), &chain_of("p1", None), waits);
    assert_eq!(l.rungs.iter().map(|r| (r.kind, r.waits_ms)).collect::<Vec<_>>(), vec![(RungKind::Grantor, Some(50)), (RungKind::Owners, Some(1_000))]);
    let same = ladder(AskTo::Ladder, &values, &a, &BTreeSet::new(), &ModeRows::default(), &shipped_role_defaults(), &chain_of("p1", None), 1_000);
    assert!(same.rungs.iter().all(|r| r.waits_ms == Some(1_000)), "the old call waits one wait everywhere");
}

// ---------------------------------------------------------------------------------------------
// 5. Jobs may be taken again; 6. a Setting that switches off a security control
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Card T10: the nine guards as risky Settings; card T15: a guard met by what a change does
// ---------------------------------------------------------------------------------------------

fn decide_guarded(act: &Act, actor: &Actor, owners: usize, guards: &Guards) -> Decision {
    decide_under(act, actor, &yes(), &mode_in(Mode::NeverAsk), None, owners, guards)
}

// Guards against a guard-off erase skipping the other owners' veto window.
#[test]
fn a_guard_switched_off_never_skips_the_veto_window_for_an_erase() {
    let owner1 = actor("owner1", PersonKind::Human, roles::OWNER);
    let off = Guards { off: [GuardedEffect::Erase].into_iter().collect(), granted: BTreeSet::new() };
    assert_eq!(decide_guarded(&erase(), &owner1, 1, &off), Decision::Go(GoBasis::GuardOff(vec![GuardedEffect::Erase])));
    let Decision::Ask(plan) = decide_guarded(&erase(), &owner1, 2, &off) else { panic!("the veto window still runs") };
    assert_eq!((plan.to, plan.proof.answer, plan.proof.window_ms), (AskTo::OtherOwners, None, Some(7 * DAY_MS as u64)));
}

// Guards against a risky change that cannot be compared landing with no ask.
#[test]
fn a_risky_setting_change_that_cannot_be_compared_reaches_the_guarded_effect() {
    let off: BTreeSet<Name> = [effects::SECURITY_CONTROL_OFF].into_iter().collect();
    assert_eq!(setting_change_reaches(SetBy::Risky, Direction::CannotCompare), off);
    assert_eq!(setting_change_reaches(SetBy::Risky, Direction::Loosens), off);
    assert!(setting_change_reaches(SetBy::Risky, Direction::Tightens).is_empty(), "tightening is free");
    assert!(setting_change_reaches(SetBy::Normal, Direction::CannotCompare).is_empty(), "a normal key is no security control");
}

/// checkin-20, card T15: a mode row meets the guard by what it does: an Owner's loosening of a guarded
/// effect switches a security control off; a tightening of the same effect reaches nothing.
#[test]
fn a_mode_row_reaches_the_guard_only_when_it_loosens_a_guarded_effect() {
    let owner1 = person("owner1");
    let row = |author: Author, mode: Mode| {
        let (about, at, whom) = (Subject::Effect(effects::ERASE), Reach::At(project_place("p1")), Whom::Role(roles::DEPUTY));
        ModeRow { id: mode_row_id(&about, &at, &whom, &author), about, at, whom, mode, author }
    };
    let off: BTreeSet<Name> = [effects::SECURITY_CONTROL_OFF].into_iter().collect();
    assert_eq!(row_change_reaches(&RowChange::Put(row(Author::OwnerLoosening(owner1), Mode::NeverAsk)), None), off);
    assert!(row_change_reaches(&RowChange::Put(row(Author::PolicyHolder(owner1), Mode::AlwaysAsk)), None).is_empty(), "a tightening is free");
    assert!(row_change_reaches(&RowChange::Clear(row(Author::OwnerLoosening(owner1), Mode::NeverAsk).id), None).is_empty());
}
