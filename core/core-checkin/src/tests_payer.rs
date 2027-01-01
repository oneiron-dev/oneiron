//! The payer's own answer (Line: "the payer is asked, and nothing is held or spent until it answers").

use super::*;

#[test]
fn the_payers_own_answer_is_a_rung_that_only_the_payer_answers() {
    for payer_holds_the_power in [false, true] {
        for with_grantor in [false, true] {
            let a = act(classes::SPEND_ABOVE_CAP, &[], Undo::OneWay);
            let facts = [
                (person("payer"), Candidate {
                    actor: actor("payer", PersonKind::Human, roles::MEMBER), holds_power: payer_holds_the_power,
                }),
                candidate("grantor", PersonKind::Human, roles::OWNER),
                candidate("owner", PersonKind::Human, roles::OWNER),
            ].into();
            let values = LadderValues {
                companion_of: with_grantor.then(|| person("grantor")),
                pays: Some(person("payer")),
                owners: vec![person("owner")],
                ..ladder_values(&facts)
            };
            let by = asker("agent");
            let l = ladder_for(AskTo::Ladder, &values, &a, &by);
            assert_eq!(l.rungs[0], rung(RungKind::Payer, "payer", None));
            assert!(!l.skipped.contains(&RungKind::Payer), "a payer who lacks the act's power is still asked");

            let mut v = Vault::new();
            let ask = v.open(&strict_plan(), &a, &by, l, 0);
            for other in ["grantor", "owner"] {
                assert_eq!(word(answer(&v.view(), &given(ask, other, Reply::ApproveOnce), &live(), &here(1))), words::NOT_ON_RUNG);
            }
            let owner = given(ask, "owner", Reply::ApproveOnce);
            let attempt = |v: &Vault, at| answer_for(&v.view(), &owner, &live(), true, &here(at));
            assert_eq!(word(attempt(&v, 1)), words::NOT_ON_RUNG);
            assert!(open_asks_for(&v.view(), owner.by, true).is_empty());
            assert!(on_due(&v.view(), ask, &here(u64::MAX / 2)).unwrap().is_empty(), "silence never climbs past the payer");
            assert_eq!(end_of_silence(&v.ask(ask)).end, End::Never(WhyNoEnd::ThePayersOwnAnswer));

            let blocked = AnswererNow { may_answer: false, ..live() };
            let for_another_request = AnswerGiven { effect: id("effect-2"), ..given(ask, "payer", Reply::ApproveOnce) };
            assert_eq!(word(answer(&v.view(), &for_another_request, &blocked, &here(2))), words::OTHER_EFFECT);
            let stop = given(ask, "payer", Reply::StopAsking);
            assert_eq!(word(answer(&v.view(), &stop, &blocked, &here(2))), words::PAYER_PERMITS_ON_THE_LINE);

            let vote = given(ask, "payer", Reply::ApproveOnce);
            let yes = answer(&v.view(), &vote, &blocked, &here(3)).unwrap();
            assert_eq!(answer_for(&v.view(), &vote, &blocked, false, &here(3)).unwrap(), yes);
            assert!(yes.settlement.is_none(), "the payer's yes is for the line; the act still asks its ladder");
            v.apply(yes.batch).unwrap();
            assert_eq!((v.ask(ask).state, v.ask(ask).rung), (AskState::Open, 1));
            assert_eq!(v.settled_markers(), 0);
            assert_eq!(word(answer(&v.view(), &vote, &live(), &here(4))), words::NOT_ON_RUNG);
            assert!(open_asks(&v.view(), person("payer")).is_empty());

            let next = if with_grantor { "grantor" } else { "owner" };
            let done = answer(&v.view(), &given(ask, next, Reply::ApproveOnce), &live(), &here(4)).unwrap();
            assert_eq!(done.settlement.map(|s| s.by), Some(vec![person(next)]));

            let queue = open_asks_for(&v.view(), owner.by, true);
            assert_eq!(queue.len(), 1);
            assert_eq!((queue[0].id, queue[0].reached), (ask, !with_grantor));
            let approved = attempt(&v, 4).unwrap();
            assert!(approved.settlement.is_some());
            v.apply(approved.batch).unwrap();
            let receipt = receipt_of(&v.ask(ask));
            assert_eq!((receipt.reached, receipt.answered_on), (1, vec![RungKind::Owners]));
        }
    }
}

// A line payer without the spend power must not alone settle a spend above the cap.
#[test]
fn a_payer_on_a_later_rung_settles_with_one_yes_only_when_it_could_do_the_act_itself() {
    let a = act(classes::SPEND_ABOVE_CAP, &[], Undo::OneWay);
    let l = rungs(vec![
        rung(RungKind::Payer, "payer", None),
        Rung { kind: RungKind::Holders, people: vec![person("payer"), person("holder")], waits_ms: Some(1_000) },
    ]);
    for may_answer in [true, false] {
        let mut v = Vault::new();
        let ask = v.open(&strict_plan(), &a, &asker("agent"), l.clone(), 0);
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
