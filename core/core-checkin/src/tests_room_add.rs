//! An add of someone else to a room: the two rules Check-in keeps, and the old door's two fixes.

use super::*;

fn add<'a>(adder: &str, kind: PersonKind, full_history: bool, closed_room_owners: Option<&'a [PersonId]>) -> RoomAdd<'a> {
    RoomAdd { adder: person(adder), adder_kind: kind, full_history, closed_room_owners }
}

/// The old fix ROOM-ADD-FULL-HISTORY-AFFECTED-OK: the earlier history is shown to a newcomer an agent
/// adds only with the OK of the people it affects, under every mode, switch and Grant.
#[test]
fn an_agents_add_with_the_earlier_history_asks_the_people_it_affects() {
    assert!(room_add_reaches(&add("agent", PersonKind::Agent, false, None)).is_empty(), "an agent's add from now on");
    assert!(room_add_reaches(&add("member", PersonKind::Human, true, None)).is_empty(), "a person's add is their own judgement");
    let reaches = room_add_reaches(&add("agent", PersonKind::Agent, true, None));
    let a = Act { reaches, ..act(classes::MEMBER_ADD, &[], Undo::Undoable) };
    let agent = actor("agent", PersonKind::Agent, roles::DEPUTY);
    let classes = act_classes();
    let every = Guards { off: GuardedEffect::ALL.into_iter().collect(), granted: GuardedEffect::ALL.into_iter().collect() };
    for mode in [Mode::NeverAsk, Mode::AskWhenUnsure, Mode::AlwaysAsk] {
        let input = DecideIn { act: &a, actor: &agent, power: &yes(), mode: &mode_in(mode), class: classes.iter().find(|c| c.class == a.class), standing: None, model: Some(port::Sureness::Sure), live_owners: 1, veto_window_ms: 0 };
        let d = decide_with_guards(&input, &every);
        assert!(matches!(d, Decision::Ask(p) if p.to == AskTo::Affected && p.mode == Mode::AlwaysAsk && p.silence == Silence::Hold));
    }
}

/// A closed room: any add asks the room's owners, whoever adds; a person who owns the room adds like
/// anyone adds to an open room. The ask has one rung with no wait, so an unanswered ask holds.
#[test]
fn an_add_to_a_closed_room_asks_its_owners_whoever_adds() {
    let owners = [person("room-owner"), person("second-owner")];
    assert_eq!(closed_room_ask(&add("member", PersonKind::Human, false, None), None), None, "an open room");
    assert_eq!(closed_room_ask(&add("room-owner", PersonKind::Human, false, Some(&owners)), None), None);
    let a = act(classes::MEMBER_ADD, &[], Undo::Undoable);
    let facts = BTreeMap::new();
    for (adder, kind) in [("admin", PersonKind::Human), ("member", PersonKind::Human), ("agent", PersonKind::Agent), ("room-owner", PersonKind::Agent)] {
        let plan = closed_room_ask(&add(adder, kind, false, Some(&owners)), None).expect("the room's owners are asked");
        assert_eq!((plan.to, plan.mode, plan.silence, plan.proof.window_ms), (AskTo::Affected, Mode::AlwaysAsk, Silence::Hold, None));
        let values = LadderValues { spawn_parent: None, companion_of: None, seats: None, pays: None, holders: Vec::new(), owners: Vec::new(), affected: owners.to_vec(), candidates: &facts };
        // The asker is the adder itself: an agent that owns the room never answers its own add.
        let by = Asker { kind, ..asker(adder) };
        let l = ladder(plan.to, &values, &a, &by.never_answers(), &ModeRows::default(), &shipped_role_defaults(), &chain_of("p1", None), 1_000);
        let asked: Vec<PersonId> = owners.iter().copied().filter(|o| *o != person(adder)).collect();
        assert_eq!(l.rungs, vec![Rung { kind: RungKind::Affected, people: asked, waits_ms: None }], "{adder}");
    }
}

/// The old fix CHECK-IN-DOOR-GO-AT-ONCE-IGNORES-NAMED-CHECK-IN: an add that goes at once spends no
/// ask. A go belongs to the one held add it was asked for: another add, or the same add changed
/// (the earlier history asked for after all), cannot spend it, and it stays unspent for its own.
#[test]
fn an_add_that_was_not_asked_about_spends_no_ask() {
    let mut v = Vault::new();
    let a = act(classes::MEMBER_ADD, &[], Undo::Undoable);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("agent"), two_rungs(), 0);
    v.apply(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
    // A person's add to an open room goes at once: its decision names no ask, so there is nothing of
    // the named ask for it to spend (passing that ask by is the Gate's door).
    let person_adds = actor("member", PersonKind::Human, roles::MEMBER);
    let at_once = decide_for(&a, &person_adds, &yes(), &mode_in(Mode::NeverAsk), None, 1);
    assert!(matches!(at_once, Decision::Go(GoBasis::NeverAsk { .. })), "{at_once:?}");
    assert_eq!(v.ask(ask).state, AskState::Answered);
    assert_eq!(word(spend(&v.view(), ask, id("another-add"), a.effect, &here(2))), words::OTHER_ACT);
    assert_eq!(word(spend(&v.view(), ask, a.held_act, id("with-the-earlier-history"), &here(2))), words::OTHER_EFFECT);
    assert_eq!(v.ask(ask).state, AskState::Answered, "the go is still there for its own add");
    v.apply(spend(&v.view(), ask, a.held_act, a.effect, &here(3)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::Spent);
}
