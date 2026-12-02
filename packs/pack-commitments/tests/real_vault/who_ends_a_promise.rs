//! Who can end what a promise owes, who states one, and what a keep and a heard result settle: the rules the second
//! reading asked for, each as a test in which the one who must not is refused by a declared word.

use super::*;

/// THE ONE WHO OWES NEVER ENDS WHAT THEY OWE BY THEIR OWN ACTS, in any number of calls: the replace.
#[test]
fn the_one_who_owes_ends_no_open_promise_by_a_replace_nor_by_a_replace_and_then_a_release() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let ben_id: Id = ben.person.into();
    let owner: Id = vault.owner_person().into();
    let due = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, ben_id, due.clone()), Vec::new());
    let replace = |vault: &mut Vault, promise: Id, with: Promise| vault.owner_answer(verbs::REPLACE, &ReplaceArgs { promise, with }, home());
    // A replacement not yet open would end the deadlines and put nothing in force in their place.
    assert_eq!(refused(replace(&mut vault, made.promise, draft("a draft instead", ben_id, due.clone()))).word, words::NOT_OPEN);
    // A replacement owed to the debtor himself, owed by someone else, or weaker ends what Ben is owed.
    let to_himself = promise("owed to myself", owner, due.clone());
    let by_another = Promise { obligor: Party { kind: PartyKind::ThirdParty, entity: someone() }, ..promise("someone else owes it", ben_id, due.clone()) };
    let weaker = Promise { strength: Strength::Intention, ..promise("I may send it", ben_id, due.clone()) };
    for with in [to_himself.clone(), by_another, weaker] {
        assert_eq!(refused(replace(&mut vault, made.promise, with)).word, words::NO_EVIDENCE);
    }
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Open, "what Ben is owed stands");
    // The two calls: a replacement that keeps who owes, to whom and how strongly lands; the debtor's release of
    // IT is refused as a release of the first is.
    let replaced: Replaced = decode(&done(replace(&mut vault, made.promise, promise("send it by courier instead", ben_id, due)), &verbs::REPLACE).0);
    for promise in [made.promise, replaced.new] {
        let release = refused(vault.owner_answer(verbs::RELEASE, &ReleaseArgs { promise, word: None }, home()));
        assert!([words::NO_EVIDENCE, words::NOT_OPEN].contains(&release.word), "{release}");
    }
    assert_eq!(refused(vault.owner_answer(verbs::RELEASE, &ReleaseArgs { promise: replaced.new, word: None }, home())).word, words::NO_EVIDENCE);
    assert_eq!(state_of(&mut vault, replaced.new).state, Stated::Open, "it is still owed");
    // The one it is owed to ends it by a replacement of his own call.
    done(vault.call_as(&ben.key, verbs::REPLACE, &ReplaceArgs { promise: replaced.new, with: to_himself }, home()), &verbs::REPLACE);
    assert_eq!(state_of(&mut vault, replaced.new).state, Stated::Replaced);
    nothing_left_the_store(&mut vault);
}

/// The old `Inert -> Released`, its cases only: not "any caller, any birth".
#[test]
fn a_promise_is_made_not_yet_open_only_as_a_proposal_or_a_signing_draft_and_a_draft_is_released_only_by_its_maker_or_the_one_it_would_be_owed_to() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let cy = vault.let_in("Cy", Some(home()));
    let due = due_in(&vault, 2 * DAY);
    let plain = Promise { stated: Stated::NotYetOpen, ..promise(WORDS, someone(), due.clone()) };
    assert_eq!(refused(vault.owner_answer(verbs::MAKE, &args(plain), home())).word, words::INPUT_UNREADABLE, "neither a proposal nor a signing draft");
    let a_draft = make(&mut vault, draft(WORDS, ben.person.into(), due), Vec::new());
    let release = |promise: Id| ReleaseArgs { promise, word: None };
    // Cy neither made the draft nor would be owed it; Ben, who would be, declines.
    assert_eq!(refused(vault.call_as(&cy.key, verbs::RELEASE, &release(a_draft.promise), home())).word, words::NOT_OPEN);
    done(vault.call_as(&ben.key, verbs::RELEASE, &release(a_draft.promise), home()), &verbs::RELEASE);
    assert_eq!(state_of(&mut vault, a_draft.promise).state, Stated::Released);
}

/// A proposal is declined by a person, as only a person accepts one: an agent's call ends none.
#[test]
fn a_proposal_is_released_by_a_person_and_an_agents_release_of_it_is_refused() {
    let mut vault = vault();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let due = due_in(&vault, 2 * DAY);
    let release = |promise: Id| ReleaseArgs { promise, word: None };
    let proposal: Made = vault.owner(verbs::MAKE, &MakeArgs { extracted: true, ..args(promise("a proposal", someone(), due)) }, home());
    let answer = vault.call_as(&scout.key, verbs::RELEASE, &release(proposal.promise), home());
    assert_eq!(agents_refusal(&mut vault, answer).word, words::NOT_OPEN);
    assert_eq!(state_of(&mut vault, proposal.promise).state, Stated::NotYetOpen);
    let _: Settled = vault.owner(verbs::RELEASE, &release(proposal.promise), home());
    assert_eq!(state_of(&mut vault, proposal.promise).state, Stated::Released);
}

/// Who states a promise is read from the act: the flag `extracted` of the input lifts nothing. And the old rule of
/// a witnessed fulfilment (`commitment_lifecycle.rs`: a proposal "cannot close the live obligation") for a keep.
#[test]
fn what_an_agent_states_another_owes_is_a_proposal_whatever_flag_it_carries_and_an_agents_keep_or_replace_closes_nothing() {
    let mut vault = vault();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let due = due_in(&vault, 2 * DAY);
    // The agent says the Owner owes, the flag down.
    if !matches!(vault.call_as(&scout.key, verbs::MAKE, &args(promise("the Owner will pay the deposit", someone(), due.clone())), home()), CallAnswer::Done { .. }) {
        let refused = vault.confirm_every_open_ask().1;
        assert!(refused.is_empty(), "the agent's statement lands, as a proposal: {refused:?}");
    }
    let stated: Vec<Id> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::PROMISE).filter_map(|(key, _)| Id::from_stored(&key.key)).collect();
    vault.reopen();
    assert_eq!(stated.len(), 1);
    let seen = state_of(&mut vault, stated[0]);
    assert_eq!((seen.state, seen.proposal), (Stated::NotYetOpen, true), "a proposal: not in force");
    assert!(occurrences(&mut vault, stated[0]).is_empty(), "it has no occurrence");
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(due_rows(&mut vault).is_empty(), "and arms no deadline");
    // An open promise of the Owner's: the agent's keep with a row, and its replace, are a witness's guess.
    let later = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), later.clone()), Vec::new());
    let shown = turn(&mut vault, "the lease came back signed");
    let keep = KeepArgs { promise: made.promise, occurrence: made.occurrence.expect("its occurrence"), reference: Some(shown) };
    let answer = vault.call_as(&scout.key, verbs::KEEP, &keep, home());
    assert_eq!(agents_refusal(&mut vault, answer).word, words::NO_EVIDENCE);
    let answer = vault.call_as(&scout.key, verbs::REPLACE, &ReplaceArgs { promise: made.promise, with: promise("the Owner will send it next year", someone(), later) }, home());
    assert_eq!(agents_refusal(&mut vault, answer).word, words::NOT_OPEN);
    let seen = state_of(&mut vault, made.promise);
    assert_eq!((seen.state, occurrences(&mut vault, made.promise)[0].kept), (Stated::Open, false), "the live promise is not closed");
}

/// The keep's reference is judged by its KIND: a due record, an evidence and another promise are records in
/// Memory's table, and prove nothing about a promise kept.
#[test]
fn a_keep_that_names_a_due_record_an_evidence_or_another_promise_is_refused() {
    let mut vault = vault();
    let due = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), due.clone()), Vec::new());
    let other = make(&mut vault, promise("another promise", someone(), due), Vec::new());
    vault.tick_after(DAY + 1_000);
    let shown = turn(&mut vault, "the other one was done");
    let _: Settled = vault.owner(verbs::KEEP, &KeepArgs { promise: other.promise, occurrence: other.occurrence.expect("its occurrence"), reference: Some(shown) }, home());
    let own: Vec<(Name, RowKey)> = vault.stored_rows().into_iter().filter(|(_, row)| [kinds::PROMISE, kinds::DUE, kinds::EVIDENCE].contains(&row.kind)).map(|(key, row)| (row.kind, key)).collect();
    vault.reopen();
    let kinds_seen: BTreeSet<&str> = own.iter().map(|(kind, _)| kind.as_str()).collect();
    assert_eq!(kinds_seen.len(), 3, "a promise, a due record and an evidence are stored: {kinds_seen:?}");
    let occurrence = made.occurrence.expect("its occurrence");
    for (kind, key) in own {
        let refusal = refused(vault.owner_answer(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence, reference: Some(key) }, home()));
        assert_eq!(refusal.word, words::NO_EVIDENCE, "a row of the kind {kind}");
    }
    assert!(!occurrences(&mut vault, made.promise)[0].kept);
}

/// A heard result settles the occurrence that is OPEN when it is heard, never one that lapsed.
#[test]
fn a_tasks_result_keeps_the_occurrence_that_is_open_and_never_one_that_lapsed() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let task = a_task(&mut vault, "a task", Some(&ben));
    let schedule = Schedule::Interval { period_ms: 2 * DAY, anchor: Moment(vault.now() + 2 * DAY) };
    let made: Made = vault.done_by(Some(ben.key), verbs::MAKE, &MakeArgs { task: Some(task), ..args(whose_result_keeps::owed_by(PartyKind::ThirdParty, ben.person.into(), promise(WORDS, someone(), schedule))) }, home());
    let first = made.occurrence.expect("a first occurrence");
    vault.tick_after(2 * DAY + 1_000);
    vault.tick_after(DAY);
    vault.ticks(8);
    finish(&mut vault, Some(&ben), task);
    vault.tick_after(1_000);
    vault.ticks(8);
    let seen = occurrences(&mut vault, made.promise);
    let of = |lapsed: bool| seen.iter().filter(|o| o.phases.contains(&Phase::Lapsed) == lapsed).map(|o| (o.occurrence == first, o.kept)).collect::<Vec<_>>();
    assert_eq!(of(true), vec![(true, false)], "the first lapsed and stays lapsed: {seen:?}");
    assert_eq!(of(false), vec![(false, true)], "the one open at the result is kept: {seen:?}");
}

/// C-8, met by the core's "an erase is always told" (VOL-HEARD-ERASE): a keep and the erase of the row it rested on
/// fall between two ticks, so the pack was never told of the evidence; it is told of its erase all the same, and
/// the occurrence is open again with its deadlines armed.
#[test]
fn a_keep_and_the_erase_of_the_row_it_rested_on_between_two_ticks_leave_the_occurrence_open_and_it_comes_due_and_lapses() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), schedule), Vec::new());
    let occurrence = made.occurrence.expect("its occurrence");
    let shown = turn(&mut vault, "the lease came back signed");
    let _: Settled = vault.owner(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence, reference: Some(shown.clone()) }, home());
    vault.erase_confirmed(&shown, home());
    ticks_allowing_the_cores_feed_gap(&mut vault);
    assert_eq!((state_of(&mut vault, made.promise).state, occurrences(&mut vault, made.promise)[0].kept), (Stated::Open, false), "no evidence stands");
    vault.tick_after(3 * DAY);
    ticks_allowing_the_cores_feed_gap(&mut vault);
    assert_eq!(phases_of(&due_rows(&mut vault), occurrence), vec![Phase::ComingDue, Phase::Due, Phase::Lapsed], "open again, it comes due and lapses");
}
