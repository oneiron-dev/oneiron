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

// A line payer without the spend power must not alone settle a spend above the cap.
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
    for may_answer in [true, false] {
        let mut v = Vault::new();
        let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("agent"), l.clone(), 0);
        let now_values = AnswererNow { may_answer, live_holders: BTreeSet::new() };
        let yes = answer(&v.view(), &given(ask, "payer", Reply::ApproveOnce), &now_values, &here(1)).unwrap();
        v.apply(yes.batch).unwrap();
        let row = v.ask(ask);
        if may_answer {
            assert_eq!(row.settlement.map(|s| (s.reply, s.by)), Some((Reply::ApproveOnce, vec![person("payer")])));
        } else {
            assert_eq!((row.state, row.rung, row.settlement), (AskState::Open, 1, None));
            assert_eq!(v.settled_markers(), 0);
        }
    }
}
