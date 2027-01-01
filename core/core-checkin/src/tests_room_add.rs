use super::*;

fn add<'a>(adder: &str, kind: PersonKind, full_history: bool, closed_room_owners: Option<&'a [PersonId]>) -> RoomAdd<'a> {
    RoomAdd { adder: person(adder), adder_kind: kind, full_history, closed_room_owners }
}

#[test]
fn an_agents_add_with_the_earlier_history_asks_the_people_it_affects() {
    assert!(room_add_reaches(&add("agent", PersonKind::Agent, false, None)).is_empty(), "an agent's add from now on");
    assert!(room_add_reaches(&add("member", PersonKind::Human, true, None)).is_empty(), "a person's add is their own judgement");
    let reaches = room_add_reaches(&add("agent", PersonKind::Agent, true, None));
    let a = Act { reaches, ..act(classes::MEMBER_ADD, &[], Undo::Undoable) };
    let agent = actor("agent", PersonKind::Agent, roles::DEPUTY);
    let classes = act_classes();
    let widening = GuardedEffect::WorldWideningByAgent;
    let every = Guards {
        off: GuardedEffect::ALL.into_iter().collect(),
        granted: GuardedEffect::ALL.into_iter().collect(),
    };
    let mut others = every.clone();
    others.off.remove(&widening);
    others.granted.remove(&widening);
    for mode in [Mode::NeverAsk, Mode::AskWhenUnsure, Mode::AlwaysAsk] {
        let mode = mode_in(mode);
        let power = yes();
        let input = DecideIn {
            model: Some(port::Sureness::Sure),
            ..input(&a, &agent, &power, &mode, &classes)
        };
        let d = decide_with_guards(&input, &others);
        assert!(matches!(d, Decision::Ask(p) if p.to == AskTo::Affected
            && p.mode == Mode::AlwaysAsk && p.silence == Silence::Hold));
        assert_eq!(
            decide_with_guards(&input, &every),
            Decision::Go(GoBasis::GuardGranted(vec![widening]))
        );
    }
}

#[test]
fn an_add_that_was_not_asked_about_spends_no_ask() {
    let mut v = Vault::new();
    let a = act(classes::MEMBER_ADD, &[], Undo::Undoable);
    let ask = v.open(&strict_plan(), &a, &asker("agent"), two_rungs(), 0);
    v.apply(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
    // A person's add to an open room goes at once: its decision names no ask, so there is nothing of
    // the named ask for it to spend (passing that ask by is the Gate's door).
    let person_adds = actor("member", PersonKind::Human, roles::MEMBER);
    let at_once = decide_for(&a, &person_adds, &mode_in(Mode::NeverAsk), None, 1);
    assert!(matches!(at_once, Decision::Go(GoBasis::NeverAsk { .. })), "{at_once:?}");
    assert_eq!(v.ask(ask).state, AskState::Answered);
    assert_eq!(word(spend(&v.view(), ask, id("another-add"), a.effect, &here(2))), words::OTHER_ACT);
    assert_eq!(word(spend(&v.view(), ask, a.held_act, id("with-the-earlier-history"), &here(2))), words::OTHER_EFFECT);
    assert_eq!(v.ask(ask).state, AskState::Answered, "the go is still there for its own add");
    v.apply(spend(&v.view(), ask, a.held_act, a.effect, &here(3)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::Spent);
}
