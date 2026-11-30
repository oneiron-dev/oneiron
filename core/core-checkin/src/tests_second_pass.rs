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

#[test]
fn an_owners_erase_with_one_owner_is_held_for_his_own_confirm() {
    let olga = actor("olga", PersonKind::Human, roles::OWNER);
    let a = erase();
    let m = mode_in_force(&ModeRows::default(), &shipped_role_defaults(), &a, &olga, &chain_of("p1", None));
    let Decision::Ask(plan) = decide_for(&a, &olga, &yes(), &m, Some(port::Sureness::Sure), 1) else {
        panic!("an Owner's erase is held for his one confirm, not gone")
    };
    assert_eq!((plan.to, plan.proof.answer.clone(), plan.proof.window_ms), (AskTo::OwnProof(person("olga")), Some(hk()), None));
    assert_eq!(plan.silence, Silence::Hold);

    let by = as_human("olga");
    let l = ladder_for(&plan, &a, &by, &["olga"]);
    assert_eq!(l.rungs, vec![Rung { kind: RungKind::Owners, people: vec![person("olga")], waits_ms: None }], "the actor alone, no wait");
    let mut v = Vault::new();
    let ask = v.open(&plan, &a, &by, l, 0);
    let copy = ThisCopy { id: id("copy-a"), joined: true };
    assert!(core_schedule::due(&v.view(), Moment(u64::MAX), &copy).is_empty(), "no wait runs out on his own confirm");
    assert_eq!(notice(&v.view(), ask).map(|n| n.to), Some(vec![person("olga")]));
    // Nobody confirms for him; the model's judgement is no confirm.
    assert_eq!(word(answer(&v.view(), &given(ask, "bob", Reply::ApproveOnce), &live(), &here(1))), words::NOT_ON_RUNG);
    let mut by_model = given(ask, "olga", Reply::ApproveOnce);
    by_model.proof = ProofKind::ModelJudgement;
    assert_eq!(word(answer(&v.view(), &by_model, &live(), &here(1))), words::MODEL_IS_NO_PROOF);
    // His confirm by hand over the exact effect settles it, and the Gate spends it once.
    let confirmed = answer(&v.view(), &given(ask, "olga", Reply::ApproveOnce), &live(), &here(2)).unwrap();
    let s = confirmed.settlement.clone().expect("his confirm settles");
    assert_eq!((s.by, s.proof, s.how), (vec![person("olga")], Some(ProofKind::ConfirmByHand), SettledBy::Answer));
    v.apply(confirmed.batch).unwrap();
    v.apply(spend(&v.view(), ask, a.held_act, a.effect, &here(3)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::Spent);

    // CK-2 is unchanged for every other ask: the asker of a ladder ask never settles it.
    let mut w = Vault::new();
    let mut l = two_rungs();
    l.rungs[0].people.push(person("ag"));
    let other = w.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent), &asker("ag"), l, 0);
    assert_eq!(word(answer(&w.view(), &given(other, "ag", Reply::ApproveOnce), &live(), &here(1))), words::OWN_ASK);

    // An agent Owner confirms with its key: "K replaces H".
    let ai = actor("ai", PersonKind::Agent, roles::OWNER);
    let Decision::Ask(plan) = decide_for(&a, &ai, &yes(), &mode_in(Mode::NeverAsk), None, 1) else { panic!("held") };
    assert_eq!(plan.proof.answer, Some([ProofKind::HolderKey].into_iter().collect()));
    let mut v = Vault::new();
    let ask = v.open(&plan, &a, &asker("ai"), ladder_for(&plan, &a, &asker("ai"), &["ai"]), 0);
    assert_eq!(word(answer(&v.view(), &given(ask, "ai", Reply::ApproveOnce), &live(), &here(1))), words::PROOF_NOT_ACCEPTED);
    assert!(answer(&v.view(), &keyed(ask, "ai"), &live(), &here(1)).unwrap().settlement.is_some());

    // His deny drops his own act; every other C row is held for his one confirm too (card T10).
    let mut v = Vault::new();
    let Decision::Ask(plan) = decide_for(&a, &olga, &yes(), &m, None, 1) else { panic!("held") };
    let ask = v.open(&plan, &a, &by, ladder_for(&plan, &a, &by, &["olga"]), 0);
    v.apply(answer(&v.view(), &given(ask, "olga", Reply::Deny), &live(), &here(1)).unwrap().batch).unwrap();
    assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(2))), words::NOT_A_GO);
    let transfer = act(classes::OWNERSHIP_TRANSFER, &[effects::OWNERSHIP_TRANSFER], Undo::Unstated);
    let Decision::Ask(plan) = decide_for(&transfer, &olga, &yes(), &m, None, 1) else { panic!("his transfer is held for his confirm") };
    assert_eq!((plan.to, plan.proof.window_ms), (AskTo::OwnProof(person("olga")), None));
}

#[test]
fn an_owners_erase_with_two_owners_waits_for_his_confirm_and_the_veto_window() {
    let olga = actor("olga", PersonKind::Human, roles::OWNER);
    let a = erase();
    let m = mode_in(Mode::NeverAsk);
    let Decision::Ask(plan) = decide_for(&a, &olga, &yes(), &m, None, 2) else { panic!("held") };
    assert_eq!((plan.to, plan.proof.answer.clone(), plan.proof.window_ms), (AskTo::OwnProof(person("olga")), Some(hk()), Some(7 * DAY_MS as u64)));
    // "a person's own statutory request skips it": the window, not the confirm.
    let mut statutory = a.clone();
    statutory.statutory_request = true;
    let Decision::Ask(st) = decide_for(&statutory, &olga, &yes(), &m, None, 2) else { panic!("held") };
    assert_eq!((st.to, st.proof.window_ms), (AskTo::OwnProof(person("olga")), None));

    let by = as_human("olga");
    let mut short = plan.clone();
    short.proof.window_ms = Some(5_000);
    let l = ladder_for(&short, &a, &by, &["olga", "otto"]);
    assert_eq!(l.rungs.iter().map(|r| (r.kind, r.people.clone())).collect::<Vec<_>>(), vec![
        (RungKind::Owners, vec![person("olga")]),
        (RungKind::OtherOwners, vec![person("otto")]),
    ]);

    // His confirm inside the window waits for it; the window's end is then the proof.
    let mut v = Vault::new();
    let ask = v.open(&short, &a, &by, l.clone(), 0);
    assert_eq!(notice(&v.view(), ask).map(|n| n.to), Some(vec![person("olga"), person("otto")]), "the other Owners are told at once");
    assert_eq!(open_asks(&v.view(), person("otto")).iter().map(|o| o.may_object).collect::<Vec<_>>(), vec![true]);
    assert_eq!(open_asks(&v.view(), person("olga")).iter().map(|o| o.may_object).collect::<Vec<_>>(), vec![false]);
    assert_eq!(word(answer(&v.view(), &given(ask, "otto", Reply::ApproveOnce), &live(), &here(1))), words::NOT_ON_RUNG, "otto objects, never answers");
    let early = answer(&v.view(), &given(ask, "olga", Reply::ApproveOnce), &live(), &here(10)).unwrap();
    assert!(early.settlement.is_none(), "the window has not passed");
    v.apply(early.batch).unwrap();
    v.apply(on_due(&v.view(), ask, &here(5_000)).unwrap()).unwrap();
    let passed = v.ask(ask);
    assert_eq!((passed.state, passed.settlement.map(|s| (s.by, s.how))), (AskState::WindowPassed, Some((vec![person("olga")], SettledBy::Window))));

    // Another Owner's objection holds it past the window's end, until it is taken back.
    let mut v = Vault::new();
    let ask = v.open(&short, &a, &by, l.clone(), 0);
    v.apply(answer(&v.view(), &given(ask, "olga", Reply::ApproveOnce), &live(), &here(10)).unwrap().batch).unwrap();
    v.apply(object(&v.view(), ask, person("otto"), true, &here(20)).unwrap()).unwrap();
    v.apply(on_due(&v.view(), ask, &here(5_000)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::HeldByObjection);
    v.apply(end_objection(&v.view(), ask, &ObjectionEnd::TakenBack { by: person("otto") }, &here(6_000)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::WindowPassed);

    // Silence from him: the window passes and the erase still waits for his confirm.
    let mut v = Vault::new();
    let ask = v.open(&short, &a, &by, l, 0);
    v.apply(on_due(&v.view(), ask, &here(5_000)).unwrap()).unwrap();
    let waiting = v.ask(ask);
    assert_eq!((waiting.state, waiting.window_passed, waiting.settlement.is_none()), (AskState::Open, true, true), "the window alone is no proof here");
    let late = answer(&v.view(), &given(ask, "olga", Reply::ApproveOnce), &live(), &here(9_000)).unwrap();
    assert_eq!(late.settlement.map(|s| s.how), Some(SettledBy::Answer));
}

#[test]
fn an_owners_row_that_loosened_erase_for_one_project_opens_it_for_a_deputy_not_for_himself() {
    let olga = person("olga");
    let about = Subject::Effect(effects::ERASE);
    let at = Reach::At(project_place("p1"));
    let author = Author::OwnerLoosening(olga);
    let row = ModeRow { id: mode_row_id(&about, &at, &Whom::Everyone, &author), about, at, whom: Whom::Everyone, mode: Mode::NeverAsk, author };
    let changer = Changer { person: olga, kind: PersonKind::Human, is_owner: true, policy_holder: true, parent_of: Vec::new() };
    let d = shipped_role_defaults();
    assert_eq!(judge_row_change(&RowChange::Put(row.clone()), None, &changer, &d), ChangeVerdict::Lands);
    let rows = ModeRows { rows: vec![row.clone()], unreadable: 0 };
    let chain = chain_of("p1", None);
    let a = erase();

    // The Deputy's erase in that project goes under the row with one Owner, waits out the window with two.
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let m = mode_in_force(&rows, &d, &a, &deputy, &chain);
    assert_eq!(decide_for(&a, &deputy, &yes(), &m, None, 1), Decision::Go(GoBasis::NeverAsk { bypassed_by: vec![row.id] }));
    let Decision::Ask(two) = decide_for(&a, &deputy, &yes(), &m, None, 2) else { panic!("the window") };
    assert_eq!((two.to, two.proof.answer), (AskTo::OtherOwners, None));

    // The Owner's own erase in that project still takes his one confirm: "No standing grant,
    // bypass grant or approve once covers it" (DEC-0006).
    let owner = actor("olga", PersonKind::Human, roles::OWNER);
    let m = mode_in_force(&rows, &d, &a, &owner, &chain);
    for owners in [1, 2] {
        let Decision::Ask(plan) = decide_for(&a, &owner, &yes(), &m, None, owners) else { panic!("held for his confirm") };
        assert_eq!((plan.to, plan.proof.window_ms.is_some()), (AskTo::OwnProof(olga), owners == 2));
    }
}

// ---------------------------------------------------------------------------------------------
// 2. Fewer commits for an ask: the markers cleared in the act's own commit
// ---------------------------------------------------------------------------------------------

#[test]
fn an_act_that_asks_lands_in_three_commits_when_its_markers_clear_with_the_act() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    // 1: the held act's ask (the Gate joins the held row to it); a notice is owed.
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    // 2: the answer; the settlement is owed to the Gate.
    v.apply(answer(&v.view(), &given(ask, "bob", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
    let owed: Vec<(Name, Vec<u8>)> = owed_markers(ask);
    for (work, key) in &owed {
        assert_eq!(v.store.markers(work).iter().filter(|m| &m.key == key).count(), 1, "{work} is owed");
    }
    // 3: the act's own commit: its spend, and the clear of both markers (the Gate's `clear`).
    let mut change = Change::from_batch(spend(&v.view(), ask, a.held_act, a.effect, &here(2)).unwrap(), &Stamp {
        who: id("gate"),
        when: Moment(3),
        basis: id("the act"),
        machine: id("machine-a"),
    });
    for (work, key) in &owed {
        for m in v.store.markers(work).into_iter().filter(|m| &m.key == key) {
            change.ops.push(Op::Clear { work: m.work, key: m.key, token: m.token });
        }
    }
    v.handle.apply(change).expect("the spend and the clears land in one commit");
    assert_eq!(v.ask(ask).state, AskState::Spent);
    assert!(owed.iter().all(|(work, key)| v.store.markers(work).iter().all(|m| &m.key != key)), "nothing is left for a tick");
}

// ---------------------------------------------------------------------------------------------
// 3. The end of silence, for every kind of ask
// ---------------------------------------------------------------------------------------------

fn silence_of(v: &Vault, ask: AskId) -> SilenceEnd {
    end_of_silence(&v.ask(ask))
}

#[test]
fn a_ladder_ask_climbs_then_holds_and_nothing_ends_the_hold_but_a_cutoff() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    let s = silence_of(&v, ask);
    assert_eq!((s.kind, s.climbs, s.at_top, s.end), (AskKind::Ladder, 1, AtTop::Holds, End::Never(WhyNoEnd::HeldAfterTheLadder)));
    assert!(!WhyNoEnd::HeldAfterTheLadder.by_rule(), "marked: checkin-22");
    v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap()).unwrap();
    assert_eq!((v.ask(ask).rung, silence_of(&v, ask).climbs), (1, 0), "the move climbed the one rung it said");
    v.apply(on_due(&v.view(), ask, &here(2_000)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::Held);
    assert_eq!(silence_of(&v, ask).end, End::Never(WhyNoEnd::HeldAfterTheLadder));
    // With the asker's cutoff, that is the end: let go, and the Gate drops the act.
    let mut v = Vault::new();
    let cut = Asker { cutoff: Some(Moment(1_500)), ..asker("ag") };
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &cut, two_rungs(), 0);
    assert_eq!(silence_of(&v, ask).end, End::LetGoAt(Moment(1_500)));
    v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap()).unwrap();
    v.apply(on_due(&v.view(), ask, &here(1_500)).unwrap()).unwrap();
    assert_eq!((v.ask(ask).state, v.ask(ask).closed), (AskState::LetGo, Some(words::LET_GO)));
    assert_eq!(v.settled_markers(), 1, "the Gate is owed the drop");
}

#[test]
fn an_undoable_act_asked_when_unsure_ends_by_going_ahead() {
    let mut v = Vault::new();
    let a = act(classes::DELETE_ITEMS, &[], Undo::Undoable);
    let one = Ladder { rungs: vec![two_rungs().rungs[0].clone()], skipped: Vec::new() };
    let ask = v.open(&ladder_plan(Mode::AskWhenUnsure, Silence::GoAheadWithUndo), &a, &asker("ag"), one, 0);
    let s = silence_of(&v, ask);
    assert_eq!((s.climbs, s.at_top, s.end), (0, AtTop::GoesAheadWithUndo, End::SettlesBySilence));
    v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::GoneAhead);
}

#[test]
fn a_ladder_ask_inside_a_window_holds_like_the_ladder_when_nobody_answers() {
    let mut v = Vault::new();
    let mut plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    plan.proof.window_ms = Some(5_000);
    let ask = v.open(&plan, &erase(), &asker("dep"), two_rungs(), 0);
    let s = silence_of(&v, ask);
    assert_eq!((s.kind, s.at_top, s.end), (AskKind::LadderAndWindow, AtTop::Holds, End::Never(WhyNoEnd::HeldAfterTheLadder)));
    v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap()).unwrap();
    v.apply(on_due(&v.view(), ask, &here(2_000)).unwrap()).unwrap();
    v.apply(on_due(&v.view(), ask, &here(5_000)).unwrap()).unwrap();
    assert_eq!((v.ask(ask).state, v.ask(ask).settlement.is_none()), (AskState::Held, true), "the window is not the proof when an answer is wanted");
}

#[test]
fn a_window_alone_ends_by_its_proof_and_an_objection_has_no_end() {
    let mut v = Vault::new();
    let plan = AskPlan { to: AskTo::OtherOwners, proof: ProofWanted { answer: None, quorum: None, window_ms: Some(5_000) }, silence: Silence::Hold, mode: Mode::NeverAsk, bypassed_by: Vec::new() };
    let l = Ladder { rungs: vec![Rung { kind: RungKind::OtherOwners, people: vec![person("otto")], waits_ms: None }], skipped: Vec::new() };
    let ask = v.open(&plan, &erase(), &asker("dep"), l.clone(), 0);
    let s = silence_of(&v, ask);
    assert_eq!((s.kind, s.at_top, s.end), (AskKind::WindowOnly, AtTop::WindowIsTheProof, End::SettlesBySilence));
    v.apply(object(&v.view(), ask, person("otto"), true, &here(1)).unwrap()).unwrap();
    assert_eq!(silence_of(&v, ask).end, End::Never(WhyNoEnd::HeldByObjection));
    v.apply(on_due(&v.view(), ask, &here(5_000)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::HeldByObjection, "silence ends no objection (checkin-25)");
    let mut v = Vault::new();
    let ask = v.open(&plan, &erase(), &asker("dep"), l, 0);
    v.apply(on_due(&v.view(), ask, &here(5_000)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::WindowPassed);
}

#[test]
fn own_data_the_unknown_send_the_widening_and_the_owners_own_proof_have_no_end() {
    let copy = ThisCopy { id: id("copy-a"), joined: true };
    let wait_rows = |v: &Vault| core_schedule::due(&v.view(), Moment(u64::MAX), &copy).len();
    let cases: Vec<(AskPlan, Rung, AskKind, WhyNoEnd)> = vec![
        (
            AskPlan { to: AskTo::OwnData(person("dana")), ..ladder_plan(Mode::AlwaysAsk, Silence::Hold) },
            Rung { kind: RungKind::DataOwner, people: vec![person("dana")], waits_ms: None },
            AskKind::OwnData,
            WhyNoEnd::OwnData,
        ),
        // The Gate's ask about an unknown send: to the Owners, a confirm by hand, no wait.
        (
            ladder_plan(Mode::AlwaysAsk, Silence::Hold),
            Rung { kind: RungKind::Owners, people: vec![person("olga")], waits_ms: None },
            AskKind::LadderWithoutWait,
            WhyNoEnd::AskedOnce,
        ),
        (
            AskPlan { to: AskTo::Affected, ..ladder_plan(Mode::AlwaysAsk, Silence::Hold) },
            Rung { kind: RungKind::Affected, people: vec![person("hal")], waits_ms: None },
            AskKind::Affected,
            WhyNoEnd::AffectedWithoutWait,
        ),
        (
            AskPlan { to: AskTo::OwnProof(person("olga")), ..ladder_plan(Mode::AlwaysAsk, Silence::Hold) },
            Rung { kind: RungKind::Owners, people: vec![person("olga")], waits_ms: None },
            AskKind::OwnProof,
            WhyNoEnd::OwnProofWaits,
        ),
    ];
    for (plan, rung, kind, why) in cases {
        let mut v = Vault::new();
        let ask = v.open(&plan, &act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent), &asker("ag"), Ladder { rungs: vec![rung], skipped: Vec::new() }, 0);
        let s = silence_of(&v, ask);
        assert_eq!((s.kind, s.climbs, s.at_top, s.end), (kind, 0, AtTop::NoWaitRunsOut, End::Never(why)), "{kind:?}");
        assert_eq!(why.by_rule(), matches!(kind, AskKind::OwnData | AskKind::LadderWithoutWait), "{kind:?}: the two exceptions are by rule");
        assert_eq!(wait_rows(&v), 0, "{kind:?}: no wait is armed");
        assert!(on_due(&v.view(), ask, &here(u64::MAX)).unwrap().is_empty(), "{kind:?}: silence never moves it");
        assert_eq!(v.ask(ask).state, AskState::Open);
    }
}

// ---------------------------------------------------------------------------------------------
// 4. The Gate's small asks
// ---------------------------------------------------------------------------------------------

#[test]
fn a_settled_go_is_the_basis_of_a_resumed_act_until_it_is_spent() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    assert_eq!(settled_go(&v.ask(ask)), None, "an ask that waits holds no go");
    v.apply(answer(&v.view(), &given(ask, "bob", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
    let go = settled_go(&v.ask(ask)).expect("a settled go");
    assert_eq!((go.ask, go.how, go.by, go.proof, go.effect), (ask, SettledBy::Answer, vec![person("bob")], Some(ProofKind::ConfirmByHand), a.effect));
    v.apply(spend(&v.view(), ask, a.held_act, a.effect, &here(2)).unwrap()).unwrap();
    assert_eq!(settled_go(&v.ask(ask)), None, "spent once");
    let mut v = Vault::new();
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    v.apply(answer(&v.view(), &given(ask, "bob", Reply::Deny), &live(), &here(1)).unwrap().batch).unwrap();
    assert_eq!(settled_go(&v.ask(ask)), None, "a deny is no go");
}

#[test]
fn the_gate_withdraws_an_ask_whose_held_act_it_dropped_with_its_own_word() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    v.apply(answer(&v.view(), &given(ask, "bob", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
    v.apply(withdraw_by_gate(&v.view(), ask, GateWithdrawReason::HeldActDropped, &here(2)).unwrap()).unwrap();
    assert_eq!((v.ask(ask).state, v.ask(ask).closed), (AskState::Withdrawn, Some(words::WITHDRAWN_HELD_ACT_DROPPED)));
    assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(3))), words::CLOSED, "CK-12");
}

#[test]
fn the_quorum_and_an_agent_rungs_wait_are_settings() {
    assert_eq!((quorum_of(&Value::Int(0)), quorum_of(&Value::Int(1)), quorum_of(&Value::Int(3))), (None, None, Some(3)));
    let decls = setting_keys();
    for key in [keys::AGENT_RUNG_WAIT_MS, keys::QUORUM_HOLDERS] {
        assert!(decls.iter().any(|d| d.name == key), "{key} is declared");
    }
    let quorum = decls.iter().find(|d| d.name == keys::QUORUM_HOLDERS).expect("declared");
    assert_eq!(quorum_of(&quorum.default), None, "by default no quorum is wanted");

    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let candidate = |name: &str, kind: PersonKind, role: Name| (person(name), Candidate { actor: actor(name, kind, role), holds_power: true });
    let candidates: BTreeMap<PersonId, Candidate> =
        [candidate("bot", PersonKind::Agent, roles::OWNER), candidate("pat", PersonKind::Human, roles::OWNER)].into_iter().collect();
    let mut values = owners_values(&["pat"], &candidates);
    values.spawn_parent = Some(SpawnParent { agent: person("kid").0, parent: person("bot").0, work: WorkId(id("work")) });
    let waits = RungWaits { person_ms: 1_000, agent_ms: 50 };
    let l = ladder_with_waits(AskTo::Ladder, &values, &a, &BTreeSet::new(), &ModeRows::default(), &shipped_role_defaults(), &chain_of("p1", None), waits);
    assert_eq!(l.rungs.iter().map(|r| (r.kind, r.waits_ms)).collect::<Vec<_>>(), vec![(RungKind::Grantor, Some(50)), (RungKind::Owners, Some(1_000))]);
    let same = ladder(AskTo::Ladder, &values, &a, &BTreeSet::new(), &ModeRows::default(), &shipped_role_defaults(), &chain_of("p1", None), 1_000);
    assert!(same.rungs.iter().all(|r| r.waits_ms == Some(1_000)), "the old call waits one wait everywhere");
}

// ---------------------------------------------------------------------------------------------
// 5. Jobs may be taken again; 6. a Setting that switches off a security control
// ---------------------------------------------------------------------------------------------

#[test]
fn checkins_jobs_may_be_taken_again() {
    assert!(jobs().iter().all(|j| j.may_be_taken_again && j.check().is_ok()));
    // The due row an ask arms is under the same declaration, and a climb still works as before.
    let mut v = Vault::new();
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent), &asker("ag"), two_rungs(), 0);
    v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).rung, 1);
}

#[test]
fn a_setting_that_loosens_a_security_control_reaches_the_guarded_effect() {
    // Card T15: the mark of the key in force says it, not a list handed in.
    let off: BTreeSet<Name> = [effects::SECURITY_CONTROL_OFF].into_iter().collect();
    assert_eq!(setting_change_reaches(SetBy::Risky, Direction::Loosens), off);
    assert_eq!(setting_change_reaches(SetBy::Risky, Direction::CannotCompare), off, "cannot tell is loose");
    assert!(setting_change_reaches(SetBy::Risky, Direction::Tightens).is_empty(), "tightening is free");
    assert!(setting_change_reaches(SetBy::Normal, Direction::Loosens).is_empty(), "a normal key is no security control");

    // The Gate adds what it reaches to the act, and the floor meets it.
    let mut set = act(Name::new("setting.set"), &[], Undo::Undoable);
    set.reaches.extend(setting_change_reaches(SetBy::Risky, Direction::Loosens));
    let admin = actor("ada", PersonKind::Human, roles::ADMIN);
    let m = mode_in_force(&ModeRows::default(), &shipped_role_defaults(), &set, &admin, &chain_of("p1", None));
    assert_eq!((m.mode, m.floor), (Mode::AlwaysAsk, true));
    assert!(matches!(decide_for(&set, &admin, &yes(), &m, Some(port::Sureness::Sure), 1), Decision::Ask(p) if p.to == AskTo::Ladder));
}

// ---------------------------------------------------------------------------------------------
// Card T10: the nine guards as risky Settings; card T15: a guard met by what a change does
// ---------------------------------------------------------------------------------------------

fn decide_guarded(act: &Act, actor: &Actor, owners: usize, guards: &Guards) -> Decision {
    let classes = act_classes();
    let class = classes.iter().find(|c| c.class == act.class);
    let (m, yes) = (mode_in(Mode::NeverAsk), yes());
    let input = DecideIn { act, actor, power: &yes, mode: &m, class, standing: None, model: None, live_owners: owners, veto_window_ms: 7 * DAY_MS as u64 };
    decide_with_guards(&input, guards)
}

/// T10's door: a guard the Owner switched off lets his own act go with a receipt; the veto window of
/// two or more Owners is a Setting of its own, which the switch never skips.
#[test]
fn a_guard_switched_off_lets_the_owners_own_act_go_but_never_skips_the_veto_window() {
    let olga = actor("olga", PersonKind::Human, roles::OWNER);
    let transfer = act(classes::OWNERSHIP_TRANSFER, &[effects::OWNERSHIP_TRANSFER], Undo::Unstated);
    let on = Guards::default();
    assert!(matches!(decide_guarded(&transfer, &olga, 1, &on), Decision::Ask(p) if p.to == AskTo::OwnProof(person("olga"))));
    let off = |g: GuardedEffect| Guards { off: [g].into_iter().collect(), granted: BTreeSet::new() };
    assert_eq!(decide_guarded(&transfer, &olga, 1, &off(GuardedEffect::OwnershipTransfer)), Decision::Go(GoBasis::GuardOff(vec![GuardedEffect::OwnershipTransfer])));
    // Another guard switched off does not reach this act.
    assert!(matches!(decide_guarded(&transfer, &olga, 1, &off(GuardedEffect::Erase)), Decision::Ask(_)));
    let Decision::Ask(plan) = decide_guarded(&erase(), &olga, 2, &off(GuardedEffect::Erase)) else { panic!("the window still runs") };
    assert_eq!((plan.to, plan.proof.answer, plan.proof.window_ms), (AskTo::OtherOwners, None, Some(7 * DAY_MS as u64)));
}

/// T10's door: a Grant of the Owner's that names a guard lets another actor act with no ask; a guard
/// it does not name still goes to the Owner as an ask.
#[test]
fn a_grant_of_the_owners_that_names_a_guard_covers_another_actor() {
    let dep = actor("dep", PersonKind::Human, roles::DEPUTY);
    let transfer = act(classes::OWNERSHIP_TRANSFER, &[effects::OWNERSHIP_TRANSFER], Undo::Unstated);
    let granted = |g: GuardedEffect| Guards { off: BTreeSet::new(), granted: [g].into_iter().collect() };
    assert_eq!(decide_guarded(&transfer, &dep, 1, &granted(GuardedEffect::OwnershipTransfer)), Decision::Go(GoBasis::GuardGranted(vec![GuardedEffect::OwnershipTransfer])));
    assert!(matches!(decide_guarded(&transfer, &dep, 1, &granted(GuardedEffect::Erase)), Decision::Ask(p) if p.to == AskTo::Ladder));
    // The switch is the Owner's own: it covers no other actor.
    let off = Guards { off: [GuardedEffect::OwnershipTransfer].into_iter().collect(), granted: BTreeSet::new() };
    assert!(matches!(decide_guarded(&transfer, &dep, 1, &off), Decision::Ask(_)));
}

/// T10: each guard is a risky Setting, on by default, read off only from a `false` in force.
#[test]
fn each_guard_is_a_risky_setting_that_asks_by_default() {
    let decls = setting_keys();
    let switches: Vec<_> = GuardedEffect::ALL.into_iter().filter_map(GuardedEffect::switch_key).collect();
    assert_eq!(switches.len(), 8, "an agent's widening asks the people it affects; no Owner's switch speaks for them");
    for key in &switches {
        let decl = decls.iter().find(|d| &d.name == key).expect("declared");
        assert_eq!((decl.set_by, decl.default.clone()), (SetBy::Risky, Value::Bool(true)));
    }
    let erase_key = GuardedEffect::Erase.switch_key().unwrap();
    let read = |v: Option<Value>| guards_off(&|k: &Name| if k == &erase_key { v.clone() } else { None });
    assert_eq!(read(Some(Value::Bool(false))), [GuardedEffect::Erase].into_iter().collect());
    assert!(read(Some(Value::Int(0))).is_empty(), "an unreadable value reads as on");
    assert!(read(None).is_empty());
}

/// checkin-20, card T15: a mode row meets the guard by what it does: an Owner's loosening of a guarded
/// effect switches a security control off; a tightening of the same effect reaches nothing.
#[test]
fn a_mode_row_reaches_the_guard_only_when_it_loosens_a_guarded_effect() {
    let olga = person("olga");
    let row = |author: Author, mode: Mode| {
        let (about, at, whom) = (Subject::Effect(effects::ERASE), Reach::At(project_place("p1")), Whom::Role(roles::DEPUTY));
        ModeRow { id: mode_row_id(&about, &at, &whom, &author), about, at, whom, mode, author }
    };
    let off: BTreeSet<Name> = [effects::SECURITY_CONTROL_OFF].into_iter().collect();
    assert_eq!(row_change_reaches(&RowChange::Put(row(Author::OwnerLoosening(olga), Mode::NeverAsk))), off);
    assert!(row_change_reaches(&RowChange::Put(row(Author::PolicyHolder(olga), Mode::AlwaysAsk))).is_empty(), "a tightening is free");
    assert!(row_change_reaches(&RowChange::Clear(row(Author::OwnerLoosening(olga), Mode::NeverAsk).id)).is_empty());
}

/// The payer join (Line's `line.payer_must_be_asked`): the payer's rung takes the payer Line proved
/// to ask, before any hold exists; the caller's own line or a payer's permission asks no payer.
#[test]
fn the_payers_rung_asks_the_payer_line_names() {
    use core_line::PayerVerdict;
    let a = act(classes::SPEND_ABOVE_CAP, &[], Undo::OneWay);
    let pam = person("pam");
    assert_eq!(payer_to_ask(&PayerVerdict::AskPayer { payer: pam.0 }), Some(pam));
    assert_eq!(payer_to_ask(&PayerVerdict::OwnLine { maximum: None }), None);
    assert_eq!(payer_to_ask(&PayerVerdict::Granted { maximum: Some(5) }), None);
    // The Gate judges the payer as every person it names (checkin-16): here one who could pay without asking.
    let facts: BTreeMap<PersonId, Candidate> = [(pam, Candidate { actor: actor("pam", PersonKind::Human, roles::OWNER), holds_power: true })].into_iter().collect();
    let values = LadderValues { pays: payer_to_ask(&PayerVerdict::AskPayer { payer: pam.0 }), ..owners_values(&["olga"], &facts) };
    let l = ladder(AskTo::Ladder, &values, &a, &asker("ag").never_answers(), &ModeRows::default(), &shipped_role_defaults(), &chain_of("p1", None), 1_000);
    assert_eq!(l.rungs.first().map(|r| (r.kind, r.people.clone())), Some((RungKind::Payer, vec![pam])));
}

/// CK23: an erase removes the erased person's id from every ask, and keeps the decision, its times
/// and the escalation facts.
#[test]
fn an_erase_removes_the_persons_id_from_asks_and_keeps_the_decisions_and_times() {
    let mut v = Vault::new();
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent), &asker("ag"), two_rungs(), 0);
    let first = person("bob");
    let name = format!("{:?}", first.0);
    v.apply(answer(&v.view(), &given(ask, "bob", Reply::ApproveOnce), &live(), &here(7)).unwrap().batch).unwrap();
    let before = v.ask(ask);
    assert!(before.settlement.is_some(), "the first rung settled it");
    v.apply(erase_person(&v.view(), first)).unwrap();
    let after = v.ask(ask);
    assert!(!format!("{after:?}").contains(&name), "the erased person's id is nowhere in the ask");
    let (s0, s1) = (before.settlement.unwrap(), after.settlement.clone().unwrap());
    assert_eq!((s1.reply, s1.proof, s1.how, s1.at, s1.by), (s0.reply, s0.proof, s0.how, s0.at, vec![erased()]));
    assert_eq!((after.state, after.opened_at, after.rung, after.rungs.len()), (before.state, before.opened_at, before.rung, before.rungs.len()));
    assert_eq!(after.rungs.iter().map(|r| (r.kind, r.waits_ms)).collect::<Vec<_>>(), before.rungs.iter().map(|r| (r.kind, r.waits_ms)).collect::<Vec<_>>());
    // Nothing else moves, and a second erase writes nothing.
    assert!(erase_person(&v.view(), first).is_empty());
}

/// CK15: a retried open of the same act opens no second ask, whatever the retry.
#[test]
fn a_retried_open_of_the_same_act_opens_no_second_ask() {
    let mut v = Vault::new();
    let (plan, a, by) = (ladder_plan(Mode::AlwaysAsk, Silence::Hold), act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent), asker("ag"));
    v.open(&plan, &a, &by, two_rungs(), 0);
    for now in [0, 1, 50] {
        assert_eq!(word(open(&v.view(), &plan, &a, &by, two_rungs(), &here(now))), words::ASK_EXISTS);
    }
    assert_eq!(v.view().scan(&TABLE_ASK, &[]).len(), 1);
}

/// CK17: the caller's cutoff is checked at admission: an ask whose cutoff has come is let go at once,
/// asks nobody and arms nothing.
#[test]
fn an_ask_whose_cutoff_has_come_at_admission_is_let_go_and_asks_nobody() {
    let mut v = Vault::new();
    let late = Asker { cutoff: Some(Moment(5)), ..asker("ag") };
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let (row, batch) = open(&v.view(), &ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &late, two_rungs(), &here(10)).unwrap();
    v.apply(batch).unwrap();
    assert_eq!((row.state, row.closed), (AskState::LetGo, Some(words::LET_GO)));
    assert_eq!(v.ask(row.id).state, AskState::LetGo);
    assert_eq!((v.store.markers(&WORK_NOTICE).len(), v.settled_markers()), (0, 1), "nobody is told; the Gate learns it closed");
    let copy = ThisCopy { id: id("copy-a"), joined: true };
    assert!(core_schedule::due(&v.view(), Moment(u64::MAX), &copy).is_empty(), "nothing is armed");
    // A cutoff still to come opens as before.
    let soon = Asker { cutoff: Some(Moment(50)), ..asker("ag") };
    let other = Act { held_act: id("held-2"), ..act(classes::LEGAL_SEND, &[], Undo::OneWayOnceSent) };
    let (row, _) = open(&v.view(), &ladder_plan(Mode::AlwaysAsk, Silence::Hold), &other, &soon, two_rungs(), &here(10)).unwrap();
    assert_eq!(row.state, AskState::Open);
}

/// CK21: the list of open asks holds every waiting ask the person was reached on, from one view, and
/// no closed one.
#[test]
fn the_list_of_open_asks_holds_every_waiting_ask_and_no_closed_one() {
    let mut v = Vault::new();
    let plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    let held = |n: &str| Act { held_act: id(n), ..act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent) };
    let asks: Vec<AskId> = ["h1", "h2", "h3"].iter().map(|n| v.open(&plan, &held(n), &asker("ag"), two_rungs(), 0)).collect();
    v.apply(answer(&v.view(), &given(asks[1], "bob", Reply::Deny), &live(), &here(1)).unwrap().batch).unwrap();
    v.apply(withdraw(&v.view(), asks[2], WithdrawReason::RunCancelled, &here(2)).unwrap()).unwrap();
    let listed: Vec<AskId> = open_asks(&v.view(), person("bob")).into_iter().map(|a| a.id).collect();
    assert_eq!(listed, vec![asks[0]], "the settled and the withdrawn asks are not listed");
    assert!(open_asks(&v.view(), person("olga")).is_empty(), "a rung not reached lists nothing");
}

/// CK26: the model's question keeps every named input of the act (its class, the actor's role, each
/// effect it reaches) and the full set of labels it may answer with.
#[test]
fn the_models_question_keeps_every_named_input() {
    let a = act(classes::OUTBOUND_SEND, &[effects::SECRETS_OUT_IN_BULK, Name::new("mail.sent")], Undo::OneWayOnceSent);
    let dep = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let q = port::sureness_question(&a, &dep);
    assert_eq!(q.about, a.effect);
    for name in [classes::OUTBOUND_SEND, roles::DEPUTY, effects::SECRETS_OUT_IN_BULK, Name::new("mail.sent")] {
        assert!(q.context.contains(&name), "{name} is in the question");
    }
    assert_eq!(q.labels, vec![port::labels::GO, port::labels::ASK]);
}

/// CK19 and CK24: the receipt's facts of an ask are what was observed (the rungs, the climb, the reply
/// and proof, the rung of the answerer), with no person's id; an ask held with no answer has no reply.
#[test]
fn an_asks_receipt_records_what_was_observed_by_role_and_no_persons_id() {
    let mut v = Vault::new();
    let plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    let mut ladder = two_rungs();
    ladder.skipped = vec![RungKind::Lead];
    let ask = v.open(&plan, &act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent), &asker("ag"), ladder, 0);
    let held = receipt_of(&v.ask(ask));
    assert_eq!((held.reply, held.proof, held.how, held.answered_on.clone()), (None, None, None, Vec::new()), "nothing is invented");
    v.apply(answer(&v.view(), &given(ask, "carol", Reply::ApproveOnce), &live(), &here(3)).unwrap().batch).unwrap();
    let r = receipt_of(&v.ask(ask));
    assert_eq!((r.rungs.clone(), r.skipped.clone(), r.reached), (vec![RungKind::Holders, RungKind::Owners], vec![RungKind::Lead], 0));
    assert_eq!((r.reply, r.proof, r.how, r.answered_on.clone(), r.settled_at), (Some(Reply::ApproveOnce), Some(ProofKind::ConfirmByHand), Some(SettledBy::Answer), vec![RungKind::Holders], Some(Moment(3))));
    let text = format!("{r:?}");
    for who in ["ag", "bob", "carol", "olga"] {
        assert!(!text.contains(&format!("{:?}", person(who).0)), "no id of {who} in the receipt");
    }
}
