//! CK23: the one scrub an erase of a person joins to its batch.

use super::*;

/// Two erased voters of one ask stay two votes, each under a stand-in of its own that is made from
/// the ask and a count; the answers they passed on and the rows written for them alone are gone.
#[test]
fn an_erase_keeps_distinct_votes_distinct_and_leaves_no_row_that_speaks_for_the_person() {
    let mut v = Vault::new();
    let voters = ["voter-1", "voter-2", "voter-3"];
    let plan = AskPlan { proof: ProofWanted { answer: Some(hk()), quorum: Some(3), window_ms: None }, ..ladder_plan(Mode::AlwaysAsk, Silence::Hold) };
    let rungs = vec![Rung { kind: RungKind::Holders, people: voters.iter().map(|n| person(n)).collect(), waits_ms: Some(1_000) }];
    let ask = v.open(&plan, &act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent), &asker("agent"), Ladder { rungs, skipped: Vec::new() }, 0);
    let all_live = AnswererNow { may_answer: true, live_holders: voters.iter().map(|n| person(n)).collect() };
    for name in &voters[..2] {
        let out = answer(&v.view(), &given(ask, name, Reply::ApproveOnce), &all_live, &here(5)).unwrap();
        assert!(out.settlement.is_none(), "two of three is no quorum yet");
        v.apply(out.batch).unwrap();
    }
    let erased_one = person("voter-1");
    v.apply(pass_answer_on(&given(ask, "voter-1", Reply::Deny), id("machine-b"), project_place("p1"))).unwrap();
    let (about, at, whom, author) = (Subject::Class(classes::OUTBOUND_SEND), Reach::At(project_place("p1")), Whom::Person(erased_one), Author::Itself(erased_one));
    let own_row = ModeRow { id: mode_row_id(&about, &at, &whom, &author), about, at, whom, mode: Mode::AlwaysAsk, author };
    v.apply(write_row(&v.view(), &RowChange::Put(own_row), project_place("p1")).unwrap()).unwrap();

    let before = v.ask(ask);
    for name in &voters[..2] {
        v.apply(erase_person(&v.view(), person(name))).unwrap();
    }
    let after = v.ask(ask);
    let stand_ins = [erased_stand_in(ask, 0), erased_stand_in(ask, 1)];
    assert_eq!(after.votes.keys().copied().collect::<BTreeSet<_>>(), stand_ins.into_iter().collect(), "two votes stay two votes");
    assert_eq!(after.votes.values().collect::<Vec<_>>(), before.votes.values().collect::<Vec<_>>());
    assert_eq!(after.rungs[0].people.iter().filter(|p| stand_ins.contains(p)).count(), 2);
    for name in &voters[..2] {
        assert!(!format!("{after:?}").contains(&format!("{:?}", person(name).0)), "the erased person's id is nowhere in the ask");
    }
    assert_eq!((after.state, after.rung, after.rung_ends, after.opened_at, after.proof.clone()), (before.state, before.rung, before.rung_ends, before.opened_at, before.proof));
    assert!(answers_passed_on(&v.view()).is_empty() && read_mode_rows(&v.view()).rows.is_empty());
    assert!(erase_person(&v.view(), erased_one).is_empty(), "a second erase writes nothing");
}

/// A row the erased person wrote about others is a decision that stays: the same row under a stand-in
/// author and the id that follows from it, with the person's id nowhere in it.
#[test]
fn an_erase_keeps_a_row_the_person_wrote_about_others_under_a_stand_in_author() {
    let mut v = Vault::new();
    let (writer, place) = (person("policy-holder"), project_place("p1"));
    let (about, at, whom, author) = (Subject::Class(classes::OUTBOUND_SEND), Reach::At(place), Whom::Role(roles::MEMBER), Author::PolicyHolder(writer));
    let row = ModeRow { id: mode_row_id(&about, &at, &whom, &author), about, at, whom, mode: Mode::AlwaysAsk, author };
    v.apply(write_row(&v.view(), &RowChange::Put(row.clone()), place).unwrap()).unwrap();
    v.apply(erase_person(&v.view(), writer)).unwrap();
    let rows = read_mode_rows(&v.view()).rows;
    assert_eq!(rows.len(), 1, "the decision stays, once");
    let kept = &rows[0];
    assert_eq!((&kept.about, &kept.at, &kept.whom, kept.mode), (&row.about, &row.at, &row.whom, row.mode));
    assert!(matches!(kept.author, Author::PolicyHolder(p) if p != writer));
    assert_eq!(kept.id, mode_row_id(&kept.about, &kept.at, &kept.whom, &kept.author));
    assert!(!format!("{kept:?}").contains(&format!("{:?}", writer.0)), "the erased person's id is nowhere in the row");
    assert!(erase_person(&v.view(), writer).is_empty(), "a second erase writes nothing");
}
