//! The sentences of the brief's section 6, one test each, named as the sentence.

use crate::set_up::*;
use pack_saved_query::forms::Verdict;

#[test]
fn s1_a_hard_filter_over_ten_people_gives_yes_to_the_matching_ones_and_a_second_evaluate_writes_and_judges_nothing() {
    let mut vault = opened();
    let people: Vec<_> = (0..10).map(|n| person(&mut vault, &format!("p{n}"), if n % 2 == 0 { "Berlin" } else { "Lyon" })).collect();
    let query = put_query(&mut vault, IN_BERLIN).query;
    let first = evaluate(&mut vault, query);
    assert_eq!((first.evaluated, first.written, first.kept, first.judged, first.undecided), (10, 10, 0, 0, 0), "{first:?}");
    let kept = verdicts(&mut vault, query);
    let yes: Vec<_> = kept.iter().filter(|v: &&Verdict| v.matched).map(|v| v.entity).collect();
    let mut expected: Vec<_> = people.iter().step_by(2).cloned().collect();
    expected.sort();
    let mut yes_sorted = yes.clone();
    yes_sorted.sort();
    assert_eq!(yes_sorted, expected, "the five people in Berlin, and no one else, have a yes");
    let rows_before = verdict_rows(&mut vault);
    vault.reopen();
    let second = evaluate(&mut vault, query);
    assert_eq!((second.evaluated, second.written, second.kept, second.judged), (10, 0, 10, 0), "the same evidence is not judged twice: {second:?}");
    let rows_after = verdict_rows(&mut vault);
    assert_eq!(rows_before, rows_after, "the second evaluate wrote no verdict row");
}

use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use pack_saved_query::forms::{Cause, PutAnswer, QueryRef, StateAnswer, SweepArgs, Transition, VerdictsArgs};
use pack_saved_query::{kinds, purposes, verbs, words};
use proofs_host::refused;

fn word_of(answer: CallAnswer) -> String {
    refused(answer).word.as_str().to_string()
}

#[test]
fn s2_a_filter_with_top_k_is_refused_with_ranked_operator_and_no_query_is_written() {
    let mut vault = opened();
    for filter in [r#"{"op":"top_k","k":3}"#, r#"{"op":"all","terms":[{"op":"field","name":"city","cmp":"exists"},{"op":"rank"}]}"#] {
        let answer = vault.owner_answer(verbs::PUT, &put_args(None, 0, filter), home());
        assert_eq!(word_of(answer), words::RANKED_OPERATOR.as_str(), "{filter}");
    }
    let queries = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::QUERY).count();
    assert_eq!(queries, 0, "no query was written");
    vault.reopen();
    // The door is open for a filter decidable per entity: the refusal above was for the operator.
    let put = put_query(&mut vault, IN_BERLIN);
    assert_eq!(put.version, 1);
}

// Sentence 3 is NOT PASSED with SQ-N6, and its door is left out: after a person's entity is rewritten, the sweep that
// must write that person's verdict again is refused `memory.not_shown` by Memory's `put_table_row`, in some runs at the
// first rewrite and in every run at the second (CORE-CHANGE-REQUESTS.md has the steps). An answer that changes from
// run to run cannot be asserted. The change's id is asserted in sentence 4's door.

/// The claim, edge_exists and task_owner terms cannot be read by a pack yet (SQ-N1, SQ-N2): each fails closed, so the
/// entity is undecided, no verdict is written and none is used.
fn fails_closed(filter_text: &str) {
    let mut vault = opened();
    person(&mut vault, "p0", "Berlin");
    person(&mut vault, "p1", "Lyon");
    let query = put_query(&mut vault, filter_text).query;
    let answer = evaluate(&mut vault, query);
    assert_eq!((answer.evaluated, answer.undecided, answer.written), (2, 2, 0), "{filter_text}: {answer:?}");
    assert!(verdicts(&mut vault, query).is_empty());
}

#[test]
fn a_claim_term_fails_closed_until_sq_n1() {
    fails_closed(r#"{"op":"not","term":{"op":"claim","predicate":"blocked","cmp":"exists"}}"#);
}

#[test]
fn an_edge_exists_term_fails_closed_until_sq_n2() {
    fails_closed(r#"{"op":"not","term":{"op":"edge_exists","edge_kind":"works_at","target":null}}"#);
}

#[test]
fn a_task_owner_term_fails_closed_until_sq_n2() {
    let owner = "01".repeat(33);
    fails_closed(&format!(r#"{{"op":"not","term":{{"op":"task_owner","owner":"{owner}"}}}}"#));
}

#[test]
fn s4_a_new_version_works_every_verdict_out_again_with_the_cause_definition_and_a_stale_sweep_is_refused() {
    let mut vault = opened();
    let people: Vec<_> = (0..4).map(|n| person(&mut vault, &format!("p{n}"), if n < 2 { "Berlin" } else { "Lyon" })).collect();
    let first_person = people[0];
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 2);
    let in_lyon = r#"{"op":"field","name":"city","cmp":"eq","value":"Lyon"}"#;
    let v2: PutAnswer = owner(&mut vault, verbs::PUT, &put_args(Some(query), 1, in_lyon));
    assert_eq!((v2.query, v2.version), (query, 2), "a new version of the same query");
    // A put that names the version before is stale; so is a sweep that read it.
    assert_eq!(word_of(vault.owner_answer(verbs::PUT, &put_args(Some(query), 1, IN_BERLIN), home())), words::STALE_VERSION.as_str());
    assert_eq!(word_of(vault.owner_answer(verbs::SWEEP, &SweepArgs { query, version: 1, after: None }, home())), words::STALE_VERSION.as_str());
    let redone = sweep(&mut vault, query);
    assert_eq!((redone.written, redone.kept, redone.entered, redone.left), (4, 0, 2, 2), "every verdict is worked out again: {redone:?}");
    let latest: Vec<_> = changes(&mut vault, query).into_iter().filter(|c| c.version == 2).collect();
    assert_eq!(latest.len(), 4);
    assert!(latest.iter().all(|c| c.cause == Cause::Definition), "{latest:?}");
    // The id that makes a repeat one row: the fingerprint of the query, the entity and the epoch; the turns of one
    // person are epochs 1 and 2, never epoch 1 again.
    for change in changes(&mut vault, query) {
        assert_eq!(change.id, Id::of(purposes::CHANGE, &[&query.to_stored(), &change.entity.to_stored(), &change.epoch.to_be_bytes()]));
        assert_eq!((change.epoch, change.transition), if change.version == 1 { (1, Transition::Entered) } else { (change.epoch, change.transition) });
    }
    let p0_epochs: Vec<_> = changes(&mut vault, query).into_iter().filter(|c| c.entity == first_person).map(|c| (c.epoch, c.transition)).collect();
    assert_eq!(p0_epochs, vec![(1, Transition::Entered), (2, Transition::Left)]);
}

#[test]
fn s7_a_second_reader_who_may_not_see_a_persons_evidence_sees_no_verdict_for_that_person_and_the_owner_sees_his_own() {
    use core_pack_api::rows::scope::level;
    let mut vault = opened();
    let open = person_at_level(&mut vault, "open", "Berlin", home(), level::PRIVATE);
    // A sealed row is read by the Owner alone, whatever its kind declares.
    let hidden = person_at_level(&mut vault, "hidden", "Berlin", home(), level::SEALED);
    let bea = vault.let_in("bea", Some(home()));
    let query = put_query(&mut vault, IN_BERLIN).query;
    evaluate(&mut vault, query);
    let owners: Vec<Id> = verdicts(&mut vault, query).into_iter().map(|v| v.entity).collect();
    assert!(owners.contains(&open) && owners.contains(&hidden), "the owner sees his own verdicts, both people: {owners:?}");
    let hers: Vec<Id> = match vault.call_as(&bea.key, verbs::VERDICTS, &VerdictsArgs { query, after: None, limit: 0 }, home()) {
        CallAnswer::Done { output, .. } => proofs_host::decode::<Vec<pack_saved_query::forms::Verdict>>(&output).into_iter().map(|v| v.entity).collect(),
        other => panic!("bea reads the verdicts of a query she may read: {other:?}"),
    };
    assert!(hers.contains(&open), "the door is open: bea sees a verdict on evidence she may read");
    assert!(!hers.contains(&hidden), "bea sees no verdict for a person whose evidence she may not read");
}

#[test]
fn s8_an_erase_of_one_evidence_row_takes_its_verdict_and_an_archive_takes_verdicts_changes_and_sweep() {
    let mut vault = opened();
    let people: Vec<_> = (0..3).map(|n| person(&mut vault, &format!("p{n}"), "Berlin")).collect();
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 3);
    let gone = people[0].to_stored();
    let pack_tables = |vault: &mut proofs_host::Vault| -> Vec<String> { vault.tables_holding(&gone).into_iter().filter(|t| t.starts_with("savedquery.")).collect() };
    let before = pack_tables(&mut vault);
    assert!(before.iter().any(|t| t.starts_with("savedquery.verdict")) && before.iter().any(|t| t.starts_with("savedquery.change")), "first, the rows that name the person are there: {before:?}");
    vault.reopen();
    vault.erase(&entity_key(people[0]), home());
    assert_eq!(pack_tables(&mut vault), Vec::<String>::new(), "the erase took the person's verdict and changes");
    vault.reopen();
    assert_eq!(verdicts(&mut vault, query).len(), 2);
    // Archive: one way; its verdicts, changes and sweep go.
    let archived: StateAnswer = owner(&mut vault, verbs::ARCHIVE, &QueryRef { query });
    assert_eq!(archived.state, pack_saved_query::forms::QueryState::Archived);
    let left = vault.stored_rows().into_iter().filter(|(key, _)| (key.table == kinds::VERDICT || key.table == kinds::CHANGE) && key.key.starts_with(&query.to_stored())).count();
    assert_eq!(left, 0, "no verdict and no change of the archived query is left");
    vault.reopen();
    let fired = vault.tick_after(3_600_000);
    assert!(!format!("{fired:?}").contains(verbs::SWEEP.as_str()), "the sweep was taken off: {fired:?}");
}

#[test]
fn a_watch_on_one_row_says_it_changed_once_the_row_is_written_again_and_a_clear_takes_it_out() {
    let mut vault = opened();
    let p0 = person(&mut vault, "p0", "Lyon");
    let row = entity_key(p0);
    let set: pack_saved_query::forms::Watch = owner(&mut vault, verbs::WATCH_SET, &pack_saved_query::forms::WatchArgs { row: row.clone() });
    let again: pack_saved_query::forms::Watch = owner(&mut vault, verbs::WATCH_SET, &pack_saved_query::forms::WatchArgs { row: row.clone() });
    assert_eq!(set, again, "one watch for each watcher and row");
    let list = |vault: &mut proofs_host::Vault| -> Vec<pack_saved_query::forms::Watch> { owner(vault, verbs::WATCH_LIST, &QueryRef { query: p0 }) };
    assert_eq!(list(&mut vault).iter().map(|w| w.changed).collect::<Vec<_>>(), vec![false]);
    vault.tick_after(1_000);
    person(&mut vault, "p0", "Berlin");
    assert_eq!(list(&mut vault).iter().map(|w| w.changed).collect::<Vec<_>>(), vec![true], "the row was written since");
    let _: pack_saved_query::forms::Watch = owner(&mut vault, verbs::WATCH_CLEAR, &pack_saved_query::forms::WatchArgs { row });
    assert!(list(&mut vault).is_empty());
}

#[test]
fn a_pause_stops_evaluation_and_a_resume_undoes_it_and_read_and_health_answer_the_query_as_it_stands() {
    use pack_saved_query::forms::{Health, QueryState, QueryView};
    let mut vault = opened();
    person(&mut vault, "p0", "Berlin");
    let query = put_query(&mut vault, IN_BERLIN).query;
    let paused: StateAnswer = owner(&mut vault, verbs::PAUSE, &QueryRef { query });
    assert_eq!(paused.state, QueryState::Paused);
    let answer = vault.owner_answer(verbs::EVALUATE, &pack_saved_query::forms::EvaluateArgs { query, version: 0, entity: None, after: None }, home());
    assert_eq!(word_of(answer), words::NOT_ACTIVE.as_str(), "a paused query is not evaluated");
    let resumed: StateAnswer = owner(&mut vault, verbs::RESUME, &QueryRef { query });
    assert_eq!((resumed.state, resumed.version), (QueryState::Active, 1), "the resume undoes the pause, the version stands");
    assert_eq!(sweep(&mut vault, query).entered, 1);
    let read: QueryView = owner(&mut vault, verbs::READ, &QueryRef { query });
    assert_eq!((read.query, read.filter.as_str(), read.state), (query, IN_BERLIN, QueryState::Active));
    let health: Health = owner(&mut vault, verbs::HEALTH, &QueryRef { query });
    assert_eq!((health.verdicts, health.members, health.changes), (1, 1, 1));
}
