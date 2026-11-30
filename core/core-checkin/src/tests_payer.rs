//! The payer's own answer (Line: "the payer is asked, and nothing is held or spent until it answers").

use super::*;

fn member(name: &str, holds_power: bool) -> (PersonId, Candidate) {
    (person(name), Candidate { actor: actor(name, PersonKind::Human, roles::MEMBER), holds_power })
}
fn an_owner(name: &str) -> (PersonId, Candidate) {
    (person(name), Candidate { actor: actor(name, PersonKind::Human, roles::OWNER), holds_power: true })
}
fn cannot_do_it_itself() -> AnswererNow {
    AnswererNow { may_answer: false, live_holders: BTreeSet::new() }
}

/// One property, over every mix of "the payer holds the act's power" and "a Grantor stands on the
/// ladder": the payer's rung is first and the payer alone is on it; nobody answers before the payer;
/// silence never climbs past the payer; the payer's yes counts only for the exact pending request;
/// and after it the act still asks the rest of its ladder.
#[test]
fn the_payers_own_answer_is_a_rung_that_only_the_payer_answers() {
    for payer_holds_the_power in [false, true] {
        for with_grantor in [false, true] {
            let a = act(classes::SPEND_ABOVE_CAP, &[], Undo::OneWay);
            let facts: BTreeMap<PersonId, Candidate> =
                [member("payer", payer_holds_the_power), an_owner("grantor"), an_owner("owner")].into_iter().collect();
            let values = LadderValues {
                spawn_parent: None,
                companion_of: with_grantor.then(|| person("grantor")),
                seats: None,
                pays: Some(person("payer")),
                holders: Vec::new(),
                owners: vec![person("owner")],
                affected: Vec::new(),
                candidates: &facts,
            };
            let by = asker("agent");
            let l = ladder(AskTo::Ladder, &values, &a, &by.never_answers(), &ModeRows::default(), &shipped_role_defaults(), &chain_of("p1", None), 1_000);
            assert_eq!(l.rungs[0], Rung { kind: RungKind::Payer, people: vec![person("payer")], waits_ms: None });
            assert!(!l.skipped.contains(&RungKind::Payer), "a payer who lacks the act's power is still asked");

            let mut v = Vault::new();
            let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &by, l, 0);
            for other in ["grantor", "owner"] {
                assert_eq!(word(answer(&v.view(), &given(ask, other, Reply::ApproveOnce), &live(), &here(1))), words::NOT_ON_RUNG);
            }
            assert!(on_due(&v.view(), ask, &here(u64::MAX / 2)).unwrap().is_empty(), "silence never climbs past the payer");
            assert_eq!(end_of_silence(&v.ask(ask)).end, End::Never(WhyNoEnd::ThePayersOwnAnswer));

            let for_another_request = AnswerGiven { effect: id("effect-2"), ..given(ask, "payer", Reply::ApproveOnce) };
            assert_eq!(word(answer(&v.view(), &for_another_request, &cannot_do_it_itself(), &here(2))), words::OTHER_EFFECT);
            assert_eq!(word(answer(&v.view(), &given(ask, "payer", Reply::StopAsking), &cannot_do_it_itself(), &here(2))), words::PAYER_PERMITS_ON_THE_LINE);

            let yes = answer(&v.view(), &given(ask, "payer", Reply::ApproveOnce), &cannot_do_it_itself(), &here(3)).unwrap();
            assert!(yes.settlement.is_none(), "the payer's yes is for the line; the act still asks its ladder");
            v.apply(yes.batch).unwrap();
            assert_eq!((v.ask(ask).state, v.ask(ask).rung), (AskState::Open, 1));
            assert_eq!(v.settled_markers(), 0);
            // The payer's yes landed once: for the act the payer is on no reached rung, whatever it could do itself.
            assert_eq!(word(answer(&v.view(), &given(ask, "payer", Reply::ApproveOnce), &live(), &here(4))), words::NOT_ON_RUNG);
            assert!(open_asks(&v.view(), person("payer")).is_empty());

            let next = if with_grantor { "grantor" } else { "owner" };
            let done = answer(&v.view(), &given(ask, next, Reply::ApproveOnce), &live(), &here(4)).unwrap();
            assert_eq!(done.settlement.map(|s| s.by), Some(vec![person(next)]));
        }
    }
}

/// A payer who also stands on a later rung of the ladder: the payer's one yes settles the whole ask
/// when, live, the payer could do the act itself; otherwise it only moves the ask past the payer's
/// rung, and the rest of the ladder is still asked.
#[test]
fn a_payer_on_a_later_rung_settles_with_one_yes_only_when_it_could_do_the_act_itself() {
    let a = act(classes::SPEND_ABOVE_CAP, &[], Undo::OneWay);
    let l = Ladder {
        rungs: vec![
            Rung { kind: RungKind::Payer, people: vec![person("payer")], waits_ms: None },
            Rung { kind: RungKind::Holders, people: vec![person("payer"), person("holder")], waits_ms: Some(1_000) },
        ],
        skipped: Vec::new(),
    };
    for could_do_it_itself in [true, false] {
        let mut v = Vault::new();
        let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("agent"), l.clone(), 0);
        let now_values = AnswererNow { may_answer: could_do_it_itself, live_holders: BTreeSet::new() };
        let yes = answer(&v.view(), &given(ask, "payer", Reply::ApproveOnce), &now_values, &here(1)).unwrap();
        v.apply(yes.batch).unwrap();
        let row = v.ask(ask);
        if could_do_it_itself {
            assert_eq!(row.settlement.map(|s| (s.reply, s.by)), Some((Reply::ApproveOnce, vec![person("payer")])));
            assert_eq!(v.settled_markers(), 1);
        } else {
            assert_eq!((row.state, row.rung, row.settlement), (AskState::Open, 1, None));
            assert_eq!(v.settled_markers(), 0);
            let done = answer(&v.view(), &given(ask, "holder", Reply::ApproveOnce), &live(), &here(2)).unwrap();
            assert_eq!(done.settlement.map(|s| s.by), Some(vec![person("holder")]));
        }
    }
}

/// The payer's no ends the ask, and the payer alone is asked when the act itself would go
/// ([`ask_the_payer`]): then the payer's yes settles it, whether or not the payer could do the act.
#[test]
fn the_payer_alone_settles_an_act_that_would_go_and_a_payers_no_ends_any_ask() {
    let a = act(classes::SPEND_ABOVE_CAP, &[], Undo::OneWay);
    let facts = BTreeMap::new();
    let values = LadderValues { spawn_parent: None, companion_of: None, seats: None, pays: None, holders: Vec::new(), owners: vec![person("owner")], affected: Vec::new(), candidates: &facts };
    let plan = ask_the_payer(person("payer"), None);
    let by = asker("agent");
    let l = ladder(plan.to, &values, &a, &by.never_answers(), &ModeRows::default(), &shipped_role_defaults(), &chain_of("p1", None), 1_000);
    assert_eq!(l.rungs, vec![Rung { kind: RungKind::Payer, people: vec![person("payer")], waits_ms: None }]);
    for (reply, state) in [(Reply::ApproveOnce, AskState::Answered), (Reply::Deny, AskState::Answered)] {
        let mut v = Vault::new();
        let ask = v.open(&plan, &a, &by, l.clone(), 0);
        assert_eq!(kind_of(&v.ask(ask)), AskKind::Payer);
        assert_eq!(word(answer(&v.view(), &given(ask, "owner", Reply::ApproveOnce), &live(), &here(1))), words::NOT_ON_RUNG);
        let out = answer(&v.view(), &given(ask, "payer", reply), &cannot_do_it_itself(), &here(2)).unwrap();
        assert_eq!(out.settlement.as_ref().map(|s| (s.reply, s.by.clone())), Some((reply, vec![person("payer")])));
        v.apply(out.batch).unwrap();
        assert_eq!(v.ask(ask).state, state);
    }
}
