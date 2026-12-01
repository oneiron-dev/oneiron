//! The sentences of the brief's section 6, one test each, named as the sentence.

use crate::set_up::*;
use pack_saved_query::forms::Verdict;

#[test]
fn s1_a_hard_filter_over_ten_people_gives_yes_to_the_matching_ones_and_a_second_evaluate_writes_and_judges_nothing() {
    let mut vault = opened();
    let people: Vec<_> = (0..10).map(|n| person(&mut vault, &format!("p{n}"), if n % 2 == 0 { "Berlin" } else { "Lyon" })).collect();
    let query = put_query(&mut vault, IN_BERLIN).query;
    let first = evaluate(&mut vault, query);
    assert_eq!((first.evaluated, first.written, first.kept, first.undecided), (10, 10, 0, 0), "{first:?}");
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
    assert_eq!((second.evaluated, second.written, second.kept, second.undecided), (10, 0, 10, 0), "the same evidence is not worked out twice: {second:?}");
    let rows_after = verdict_rows(&mut vault);
    assert_eq!(rows_before, rows_after, "the second evaluate wrote no verdict row");
}

use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use pack_saved_query::forms::{Cause, ChangesArgs, PAGE_ROWS_CEILING, PutAnswer, QueryRef, QueryState, StateAnswer, StateArgs, SweepArgs, Transition, VerdictsArgs};
use pack_saved_query::{kinds, verbs, words};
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

/// A verdict is keyed by the query, the entity and the evidence, so changed evidence is a NEW row (the pair's older
/// verdict goes in the same commit) and no row is written again in place. The person's evidence changes twice.
#[test]
fn s3_one_persons_evidence_changes_and_the_next_sweep_writes_one_new_verdict_and_one_entered_with_a_new_epoch_once_by_its_id() {
    let mut vault = opened();
    let people: Vec<_> = (0..4).map(|n| person(&mut vault, &format!("p{n}"), if n < 2 { "Berlin" } else { "Lyon" })).collect();
    let moved = people[0];
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 2);
    person(&mut vault, "p0", "Lyon");
    let away = sweep(&mut vault, query);
    assert_eq!((away.written, away.kept, away.entered, away.left), (1, 3, 0, 1), "one new verdict, one left: {away:?}");
    person(&mut vault, "p0", "Berlin");
    let back = sweep(&mut vault, query);
    assert_eq!((back.written, back.kept, back.entered, back.left), (1, 3, 1, 0), "one new verdict, one entered: {back:?}");
    let of_moved = |vault: &mut proofs_host::Vault| -> Vec<_> { changes(vault, query).into_iter().filter(|c| c.entity == moved).collect() };
    let turns = of_moved(&mut vault);
    assert_eq!(entries(&turns), (2, 1, 1), "the re-entry is a new epoch, the left carries the epoch it ends, and no id is twice");
    assert!(turns.iter().all(|c| c.cause == Cause::Data), "{turns:?}");
    // The same change a second time is the same row: a sweep over the same evidence writes nothing.
    let again = sweep(&mut vault, query);
    assert_eq!((again.written, again.kept, again.entered, again.left), (0, 4, 0, 0), "{again:?}");
    assert_eq!(of_moved(&mut vault), turns);
    // One verdict stands for the pair: the older ones went in the commits that wrote the new ones.
    let stored: Vec<_> = verdict_rows(&mut vault).into_iter().filter(|(key, _)| key.key[33..].starts_with(&moved.to_stored())).collect();
    assert_eq!(stored.len(), 1, "one stored verdict for the pair");
    assert!(stored[0].1.read_in_form::<Verdict>().expect("a verdict").matched);
}

/// The part of sentence 6 that needs no G12: a person who entered and was moved out of the query's place, and is
/// still shown to the query's owner, is reported "left" with the cause "scope", and the kept verdict goes.
#[test]
fn s6_part_a_person_who_entered_and_is_moved_out_of_the_querys_place_leaves_with_the_cause_scope() {
    let mut vault = opened();
    let moved = person_at(&mut vault, "p0", "Berlin", nook());
    let stays = person_at(&mut vault, "p1", "Berlin", nook());
    let put: PutAnswer = owner_at(&mut vault, verbs::PUT, &put_args(None, 0, IN_BERLIN), nook());
    let query = put.query;
    let first: pack_saved_query::forms::EvaluateAnswer = owner_at(&mut vault, verbs::SWEEP, &SweepArgs { query, version: 0, after: None }, nook());
    assert_eq!((first.evaluated, first.entered), (2, 2), "{first:?}");
    // The person moves to the whole world: outside the query's nook, still the owner's to read.
    assert_eq!(person_at(&mut vault, "p0", "Berlin", home()), moved);
    let second = sweep(&mut vault, query);
    assert_eq!((second.evaluated, second.kept, second.written, second.left, second.entered), (1, 1, 0, 1, 0), "{second:?}");
    let turns: Vec<_> = changes(&mut vault, query).into_iter().map(|c| (c.entity, c.transition, c.cause)).collect();
    assert!(turns.contains(&(moved, Transition::Left, Cause::Scope)), "left, with the cause scope: {turns:?}");
    assert_eq!(turns.iter().filter(|turn| turn.0 == stays).count(), 1, "the person who stayed has the one change: {turns:?}");
    let kept: Vec<Id> = verdicts(&mut vault, query).into_iter().map(|v| v.entity).collect();
    assert_eq!(kept, vec![stays], "no verdict is kept for a person outside the query's place");
    // Once: the next sweep reports nothing.
    let third = sweep(&mut vault, query);
    assert_eq!((third.left, third.entered, third.written), (0, 0, 0), "{third:?}");
}

/// The outside-scope check follows the sweep's cursor: with a page of two rows of the entity table, the pages
/// together report the one person who was moved out, once, and no one else.
#[test]
fn s6_part_the_outside_scope_check_follows_the_sweeps_cursor_over_pages_and_reports_one_left_once() {
    use core_pack_api::decls::setting::Value;
    let mut vault = opened();
    proofs_host::done(vault.set(None, pack_saved_query::keys::SWEEP_PAGE_ROWS, Value::Int(2)), &core_gate::core_body::part_a::setting::SET);
    let people: Vec<Id> = (0..5).map(|n| person_at(&mut vault, &format!("p{n}"), "Berlin", nook())).collect();
    let put: PutAnswer = owner_at(&mut vault, verbs::PUT, &put_args(None, 0, IN_BERLIN), nook());
    let query = put.query;
    // Every page of one sweep, from cursor to cursor: (entered, left, evaluated, pages).
    let all_pages = |vault: &mut proofs_host::Vault| -> (u32, u32, u32, u32) {
        let (mut sums, mut after, mut pages) = ((0, 0, 0), None, 0);
        loop {
            let page: pack_saved_query::forms::EvaluateAnswer = owner(vault, verbs::SWEEP, &SweepArgs { query, version: 0, after });
            sums = (sums.0 + page.entered, sums.1 + page.left, sums.2 + page.evaluated);
            pages += 1;
            after = page.next;
            if after.is_none() {
                return (sums.0, sums.1, sums.2, pages);
            }
            assert!(pages < 16, "the cursor moves on");
        }
    };
    let first = all_pages(&mut vault);
    assert_eq!((first.0, first.1, first.2), (5, 0, 5), "every person entered once over the pages: {first:?}");
    assert!(first.3 >= 3, "the sweep went over several pages: {first:?}");
    person_at(&mut vault, "p3", "Berlin", home());
    let second = all_pages(&mut vault);
    assert_eq!((second.0, second.1, second.2), (0, 1, 4), "one left, over all pages: {second:?}");
    let left: Vec<_> = changes(&mut vault, query).into_iter().filter(|c| c.transition == Transition::Left).map(|c| (c.entity, c.cause)).collect();
    assert_eq!(left, vec![(people[3], Cause::Scope)]);
    let third = all_pages(&mut vault);
    assert_eq!((third.0, third.1), (0, 0), "once: {third:?}");
}

/// A rewrite of a query keeps the row's own place: only the first put takes the call's place.
#[test]
fn a_pause_and_a_new_version_sent_from_a_wider_place_leave_the_stored_querys_place_as_it_was() {
    let mut vault = opened();
    let put: PutAnswer = owner_at(&mut vault, verbs::PUT, &put_args(None, 0, IN_BERLIN), nook());
    let place_of = |vault: &mut proofs_host::Vault| -> core_pack_api::rows::scope::Place {
        let rows = vault.stored_rows();
        vault.reopen();
        rows.into_iter().find(|(key, _)| *key == entity_key(put.query)).expect("the query's row").1.place
    };
    assert_eq!(place_of(&mut vault), nook(), "the first put takes the call's place");
    let paused: StateAnswer = owner(&mut vault, verbs::PAUSE, &StateArgs { query: put.query, seen_version: 1 });
    assert_eq!(paused.state, QueryState::Paused, "the door is open: the pause from the whole world is taken");
    assert_eq!(place_of(&mut vault), nook(), "a pause from a wider place does not move the query");
    let _: StateAnswer = owner(&mut vault, verbs::RESUME, &StateArgs { query: put.query, seen_version: 1 });
    let v2: PutAnswer = owner(&mut vault, verbs::PUT, &put_args(Some(put.query), 1, IN_BERLIN));
    assert_eq!(v2.version, 2);
    assert_eq!(place_of(&mut vault), nook(), "a new version from a wider place does not move the query");
}

/// Old `require_expected_version` (old `S/lifecycle.rs`): a pause, a resume and an archive name the version the owner
/// saw; another one is refused as stale, as a put is. An archive is a new version.
#[test]
fn a_pause_a_resume_and_an_archive_that_saw_another_version_are_refused_as_stale_and_an_archive_is_a_new_version() {
    let mut vault = opened();
    let query = put_query(&mut vault, IN_BERLIN).query;
    let v2: PutAnswer = owner(&mut vault, verbs::PUT, &put_args(Some(query), 1, IN_BERLIN));
    assert_eq!(v2.version, 2);
    for verb in [verbs::PAUSE, verbs::RESUME, verbs::ARCHIVE] {
        for stale in [1, 3] {
            let answer = vault.owner_answer(verb.clone(), &StateArgs { query, seen_version: stale }, home());
            assert_eq!(word_of(answer), words::STALE_VERSION.as_str(), "{verb} that saw version {stale}");
        }
    }
    let read: pack_saved_query::forms::QueryView = owner(&mut vault, verbs::READ, &QueryRef { query });
    assert_eq!((read.state, read.version), (QueryState::Active, 2), "a stale call changed nothing");
    let archived: StateAnswer = owner(&mut vault, verbs::ARCHIVE, &StateArgs { query, seen_version: 2 });
    assert_eq!((archived.state, archived.version), (QueryState::Archived, 3), "the archive is a new version");
}

/// The reads go from a cursor, and a limit over the ceiling in code is refused by its name.
#[test]
fn verdicts_and_changes_are_read_in_pages_from_a_cursor_and_a_limit_over_the_ceiling_is_refused() {
    let mut vault = opened();
    for n in 0..5 {
        person(&mut vault, &format!("p{n}"), "Berlin");
    }
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 5);
    let all: Vec<Id> = verdicts(&mut vault, query).into_iter().map(|v| v.entity).collect();
    assert_eq!(all.len(), 5);
    let (mut paged, mut after) = (Vec::new(), None);
    for expected in [2, 2, 1] {
        let page: Vec<Verdict> = owner(&mut vault, verbs::VERDICTS, &VerdictsArgs { query, after, limit: 2 });
        assert_eq!(page.len(), expected);
        after = page.last().map(|v| (v.entity, v.evidence));
        paged.extend(page.into_iter().map(|v| v.entity));
    }
    assert_eq!(paged, all, "the pages are the whole, in order, each row once");
    let first: Vec<pack_saved_query::forms::Change> = owner(&mut vault, verbs::CHANGES, &ChangesArgs { query, entity: None, after: None, limit: 3 });
    let last = first.last().map(|c| (c.entity, c.epoch, c.id));
    let rest: Vec<pack_saved_query::forms::Change> = owner(&mut vault, verbs::CHANGES, &ChangesArgs { query, entity: None, after: last, limit: 0 });
    assert_eq!((first.len(), rest.len()), (3, 2));
    assert_eq!(first.into_iter().chain(rest).collect::<Vec<_>>(), changes(&mut vault, query));
    let over = PAGE_ROWS_CEILING as u32 + 1;
    let refusal = refused(vault.owner_answer(verbs::VERDICTS, &VerdictsArgs { query, after: None, limit: over }, home()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    assert!(refusal.why.contains("PAGE_ROWS_CEILING"), "the refusal names the ceiling: {refusal:?}");
    assert_eq!(word_of(vault.owner_answer(verbs::CHANGES, &ChangesArgs { query, entity: None, after: None, limit: over }, home())), words::INPUT_UNREADABLE.as_str());
}

/// The old text bound of 512 bytes is the Setting `savedquery.filter.text_max_bytes`: a put over it is refused, and
/// the Setting lets it through.
#[test]
fn a_filter_text_over_its_setting_is_refused_and_the_setting_lets_it_through() {
    use core_pack_api::decls::setting::Value;
    let mut vault = opened();
    let long = format!(r#"{{"op":"field","name":"city","cmp":"eq","value":"{}"}}"#, "b".repeat(600));
    let refusal = refused(vault.owner_answer(verbs::PUT, &put_args(None, 0, &long), home()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    assert!(refusal.why.contains(pack_saved_query::keys::FILTER_TEXT_MAX_BYTES.as_str()), "the refusal names the Setting: {refusal:?}");
    proofs_host::done(vault.set(None, pack_saved_query::keys::FILTER_TEXT_MAX_BYTES, Value::Int(1024)), &core_gate::core_body::part_a::setting::SET);
    assert_eq!(put_query(&mut vault, &long).version, 1);
}

/// Sentence 1 for evidence that is a claim, stated with the core's own verb.
#[test]
fn s1_for_a_claim_the_people_whose_claim_matches_have_a_yes_and_a_second_evaluate_writes_nothing() {
    let (mut vault, people, _, query) = people_with_tiers();
    let first = evaluate(&mut vault, query);
    assert_eq!((first.evaluated, first.written, first.kept, first.undecided), (4, 4, 0, 0), "{first:?}");
    let yes: Vec<Id> = verdicts(&mut vault, query).into_iter().filter(|v| v.matched).map(|v| v.entity).collect();
    assert_eq!(yes.len(), 2);
    assert!(yes.contains(&people[0]) && yes.contains(&people[1]), "the two people whose tier is gold: {yes:?}");
    let second = evaluate(&mut vault, query);
    assert_eq!((second.written, second.kept), (0, 4), "the same evidence is not worked out twice: {second:?}");
}

/// Sentence 3 for a claim: the claim is replaced with the core's own verb.
#[test]
fn s3_for_a_claim_a_replaced_claim_is_one_new_verdict_and_one_entered_once_by_its_id() {
    let (mut vault, people, claims, query) = people_with_tiers();
    assert_eq!(sweep(&mut vault, query).entered, 2);
    replace_tier(&mut vault, &claims[2], people[2], "gold");
    let next = sweep(&mut vault, query);
    assert_eq!((next.written, next.kept, next.entered, next.left), (1, 3, 1, 0), "{next:?}");
    let turn = changes(&mut vault, query).into_iter().find(|c| c.entity == people[2]).expect("a change for the person");
    assert_eq!((turn.transition, turn.cause), (Transition::Entered, Cause::Data));
    assert_eq!(turn.id, turn.epoch, "an entered is keyed by the epoch it opens");
    let again = sweep(&mut vault, query);
    assert_eq!((again.written, again.entered, again.left), (0, 0, 0), "{again:?}");
}

/// Sentence 8 for a claim: the claim is the evidence row that is erased; the person stays.
#[test]
fn s8_for_a_claim_an_erased_claim_takes_the_verdict_worked_out_from_it_at_the_tick_that_lands_the_erase() {
    let (mut vault, people, claims, query) = people_with_tiers();
    assert_eq!(sweep(&mut vault, query).entered, 2);
    let names = |key: &core_pack_api::rows::store::RowKey, id: Id| key.key.windows(33).any(|part| part == id.to_stored());
    let stored: usize = verdict_rows(&mut vault).into_iter().filter(|(key, _)| names(key, people[0])).count();
    assert_eq!(stored, 1, "first, the person's verdict is stored");
    vault.reopen();
    vault.erase_confirmed(&claims[0], home());
    let mut ticks = 0;
    loop {
        vault.ticks(1);
        ticks += 1;
        let rows = vault.stored_rows();
        vault.reopen();
        if rows.iter().all(|(key, _)| *key != claims[0]) {
            let left = rows.iter().filter(|(key, _)| key.table == kinds::VERDICT && names(key, people[0])).count();
            assert_eq!(left, 0, "the tick that landed the erase (tick {ticks}) took the verdict worked out from the claim");
            break;
        }
        assert!(ticks < 8, "the erase landed within its ticks");
    }
    // The change that said "the claim matched" named the claim as a source and went with it: the person is still
    // there, the next sweep works the verdict out again from what is left ("no"), and has no "entered" to end.
    assert!(changes(&mut vault, query).iter().all(|c| c.entity != people[0]), "no change of the erased claim is left");
    let after = sweep(&mut vault, query);
    assert_eq!((after.written, after.left, after.entered), (1, 0, 0), "{after:?}");
}

/// A kept verdict names the rows it was worked out from, so a claim replaced by a claim of the SAME value is new
/// evidence: a new verdict that names the new row, and the old verdict goes. Erase the new claim: its verdict goes.
#[test]
fn s8_a_claim_replaced_by_one_of_the_same_value_is_a_new_verdict_and_an_erase_of_the_new_claim_takes_it() {
    let (mut vault, people, claims, query) = people_with_tiers();
    assert_eq!(sweep(&mut vault, query).entered, 2);
    let replaced = replace_tier(&mut vault, &claims[0], people[0], "gold");
    let next = sweep(&mut vault, query);
    assert_eq!((next.written, next.kept, next.entered, next.left), (1, 3, 0, 0), "one new verdict, no turn: {next:?}");
    let names = |key: &core_pack_api::rows::store::RowKey, id: Id| key.key.windows(33).any(|part| part == id.to_stored());
    assert_eq!(verdict_rows(&mut vault).into_iter().filter(|(key, _)| names(key, people[0])).count(), 1, "one stored verdict for the pair");
    vault.reopen();
    vault.erase_confirmed(&replaced, home());
    let mut ticks = 0;
    loop {
        vault.ticks(1);
        ticks += 1;
        let rows = vault.stored_rows();
        vault.reopen();
        if rows.iter().all(|(key, _)| *key != replaced) {
            let left = rows.iter().filter(|(key, _)| (key.table == kinds::VERDICT || key.table == kinds::CHANGE) && names(key, people[0])).count();
            assert_eq!(left, 0, "the tick that landed the erase (tick {ticks}) took the verdict worked out from the new claim, and the standing \"entered\" that follows it");
            break;
        }
        assert!(ticks < 8, "the erase landed within its ticks");
    }
}

/// Sentence 7 for a claim replaced by a sealed one of the same value: a reader of the old claim sees no verdict.
#[test]
fn s7_a_claim_replaced_by_a_sealed_one_of_the_same_value_leaves_a_reader_of_the_old_claim_no_verdict() {
    use core_pack_api::rows::scope::level;
    let mut vault = opened();
    let person = person(&mut vault, "p0", "Berlin");
    let claim = state_tier(&mut vault, person, "gold");
    let bea = vault.let_in("bea", Some(home()));
    let query = put_query(&mut vault, IS_GOLD).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    let hers = |vault: &mut proofs_host::Vault| -> Vec<Verdict> { done_as(vault.call_as(&bea.key, verbs::VERDICTS, &VerdictsArgs { query, after: None, limit: 0 }, home())) };
    assert_eq!(hers(&mut vault).len(), 1, "the door is open: bea sees the verdict on the claim she may read");
    replace_tier_at_level(&mut vault, &claim, person, "gold", level::SEALED);
    let next = sweep(&mut vault, query);
    assert_eq!((next.written, next.kept), (1, 0), "the sealed claim is new evidence: {next:?}");
    assert_eq!(verdicts(&mut vault, query).len(), 1, "the owner sees the one verdict in force");
    assert_eq!(hers(&mut vault), Vec::new(), "bea sees no verdict worked out from a claim she may not read");
    // The standing "entered" follows the evidence that decides it now: bea is shown no change and counts no member.
    let her_changes: Vec<pack_saved_query::forms::Change> = done_as(vault.call_as(&bea.key, verbs::CHANGES, &ChangesArgs { query, entity: None, after: None, limit: 0 }, home()));
    let her_health: pack_saved_query::forms::Health = done_as(vault.call_as(&bea.key, verbs::HEALTH, &QueryRef { query }, home()));
    assert_eq!((her_changes.len(), her_health.members, her_health.verdicts), (0, 0, 0), "{her_changes:?}");
    assert_eq!(changes(&mut vault, query).len(), 1, "the owner still reads the one change");
}

/// The same for evidence that is the person's own fact: the person is sealed AFTER the verdict was kept and the
/// change written, the fact unchanged. The next sweep writes a new verdict and the standing "entered" follows.
#[test]
fn s7_a_person_sealed_after_the_verdict_was_kept_leaves_a_second_reader_no_verdict_and_no_change() {
    use core_pack_api::rows::scope::level;
    let mut vault = opened();
    let sealed_later = person_at_level(&mut vault, "p0", "Berlin", home(), level::PRIVATE);
    let bea = vault.let_in("bea", Some(home()));
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    let hers = |vault: &mut proofs_host::Vault| -> (usize, usize) {
        let verdicts: Vec<Verdict> = done_as(vault.call_as(&bea.key, verbs::VERDICTS, &VerdictsArgs { query, after: None, limit: 0 }, home()));
        let changes: Vec<pack_saved_query::forms::Change> = done_as(vault.call_as(&bea.key, verbs::CHANGES, &ChangesArgs { query, entity: None, after: None, limit: 0 }, home()));
        (verdicts.len(), changes.len())
    };
    assert_eq!(hers(&mut vault), (1, 1), "the door is open: bea reads the verdict and the change of a person she may read");
    assert_eq!(person_at_level(&mut vault, "p0", "Berlin", home(), level::SEALED), sealed_later);
    let next = sweep(&mut vault, query);
    assert_eq!((next.written, next.kept, next.entered, next.left), (1, 0, 0, 0), "a new verdict, no turn: {next:?}");
    assert_eq!(hers(&mut vault), (0, 0), "bea reads nothing of a person who is sealed now");
    assert_eq!((verdicts(&mut vault, query).len(), changes(&mut vault, query).len()), (1, 1), "the owner reads both");
}

/// A person who is DELETED (not erased) is no longer given by the read: the sweep finds the pair in the query's own
/// rows, takes the kept verdict and counts the pair undecided. The "left" cannot be written yet (need SQ-N8): no row
/// can name a deleted row as its source, and a "left" that names the query alone would be shown too widely.
#[test]
fn a_deleted_person_loses_the_kept_verdict_at_the_next_sweep_and_the_pair_is_counted_undecided() {
    let mut vault = opened();
    let gone = person(&mut vault, "p0", "Berlin");
    let stays = person(&mut vault, "p1", "Berlin");
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 2);
    delete_person(&mut vault, gone);
    let next = sweep(&mut vault, query);
    assert_eq!((next.evaluated, next.kept, next.written, next.undecided, next.left), (1, 1, 0, 1, 0), "{next:?}");
    let kept: Vec<Id> = verdicts(&mut vault, query).into_iter().map(|v| v.entity).collect();
    assert_eq!(kept, vec![stays], "no verdict is kept for a deleted person");
    // What stands until SQ-N8: the deleted person's "entered" and no "left"; health still counts a member.
    let of_gone: Vec<_> = changes(&mut vault, query).into_iter().filter(|c| c.entity == gone).map(|c| c.transition).collect();
    assert_eq!(of_gone, vec![Transition::Entered], "the \"entered\" stands and no \"left\" is written");
    let health: pack_saved_query::forms::Health = owner(&mut vault, verbs::HEALTH, &QueryRef { query });
    assert_eq!((health.verdicts, health.members, health.changes), (1, 2, 2), "health still counts the deleted person a member");
}

/// Sentence 7 on the way OUT. A "left" is read by the readers of the "entered" it ends, never by more: it names every
/// row that "entered" was decided by. The person's gold claim is sealed, so the second reader was shown no
/// "entered"; the claim is replaced by an OPEN claim of another value. She learns of no change and counts none.
#[test]
fn s7_a_sealed_claim_superseded_by_an_open_one_of_another_value_shows_a_second_reader_no_left() {
    use core_pack_api::rows::scope::level;
    let mut vault = opened();
    let person = person(&mut vault, "p0", "Berlin");
    let sealed = state_tier_at_level(&mut vault, person, "gold", level::SEALED);
    let bea = vault.let_in("bea", Some(home()));
    let query = put_query(&mut vault, IS_GOLD).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    assert_eq!(told(&mut vault, &bea, query), (Vec::new(), 0, 0), "first, bea is shown no \"entered\" decided by the sealed claim");
    replace_tier(&mut vault, &sealed, person, "silver");
    let next = sweep(&mut vault, query);
    assert_eq!((next.written, next.left, next.undecided), (1, 1, 0), "the door is open: the owner's sweep reports the left: {next:?}");
    let owners = changes(&mut vault, query);
    assert_eq!(entries(&owners), (1, 1, 0), "the owner reads both, under one epoch");
    assert!(owners.iter().all(|c| c.cause == Cause::Data), "{owners:?}");
    assert_eq!(told(&mut vault, &bea, query), (Vec::new(), 0, 0), "bea does not learn that the person was a member");
}

/// The same when the sealed claim stops holding: no evidence row stands at all, and the "left" still names the claim.
#[test]
fn s7_a_sealed_claim_that_stops_holding_shows_a_second_reader_no_left() {
    use core_pack_api::rows::scope::level;
    let mut vault = opened();
    let person = person(&mut vault, "p0", "Berlin");
    let until = vault.now() + 60_000;
    state_tier_as(&mut vault, person, "gold", level::SEALED, "a statement for a while", home(), Some(until));
    let bea = vault.let_in("bea", Some(home()));
    let query = put_query(&mut vault, IS_GOLD).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    vault.tick_after(120_000);
    let next = sweep(&mut vault, query);
    assert_eq!((next.written, next.left, next.undecided), (1, 1, 0), "the door is open: the owner's sweep reports the left: {next:?}");
    assert_eq!(changes(&mut vault, query).len(), 2, "the owner reads the entered and the left");
    assert_eq!(told(&mut vault, &bea, query), (Vec::new(), 0, 0), "bea does not learn that the person was a member");
}

/// The same for the cause "scope": the person is moved out of the query's place and is still shown.
#[test]
fn s7_a_person_moved_out_of_the_querys_place_shows_a_second_reader_no_left_of_a_sealed_claim() {
    use core_pack_api::rows::scope::level;
    let mut vault = opened();
    let moved = person_at(&mut vault, "p0", "Berlin", nook());
    state_tier_as(&mut vault, moved, "gold", level::SEALED, "the first statement", nook(), None);
    let bea = vault.let_in("bea", Some(home()));
    let put: PutAnswer = owner_at(&mut vault, verbs::PUT, &put_args(None, 0, IS_GOLD), nook());
    let query = put.query;
    let first: pack_saved_query::forms::EvaluateAnswer = owner_at(&mut vault, verbs::SWEEP, &SweepArgs { query, version: 0, after: None }, nook());
    assert_eq!(first.entered, 1, "{first:?}");
    assert_eq!(person_at(&mut vault, "p0", "Berlin", home()), moved);
    let next = sweep(&mut vault, query);
    assert_eq!((next.left, next.undecided), (1, 0), "the door is open: the owner's sweep reports the left: {next:?}");
    let last = changes(&mut vault, query).into_iter().find(|c| c.transition == Transition::Left).expect("the left");
    assert_eq!(last.cause, Cause::Scope);
    assert_eq!(told(&mut vault, &bea, query), (Vec::new(), 0, 0), "bea does not learn that the person was a member");
}

/// A standing "entered" that cannot follow its evidence ends fail-closed. The open claim is DELETED and stated again
/// sealed with the same value: Memory refuses to write the "entered" again (it names a row the act is no longer
/// shown), so the new verdict is not left standing beside a change with other readers. Need SQ-N8.
#[test]
fn an_entered_that_cannot_follow_a_deleted_claim_stated_again_sealed_leaves_no_verdict_and_the_pair_is_undecided() {
    use core_pack_api::rows::scope::level;
    let mut vault = opened();
    let person = person(&mut vault, "p0", "Berlin");
    let open = state_tier(&mut vault, person, "gold");
    let bea = vault.let_in("bea", Some(home()));
    let query = put_query(&mut vault, IS_GOLD).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    delete_row(&mut vault, &open);
    state_tier_as(&mut vault, person, "gold", level::SEALED, "the second statement", home(), None);
    let next = sweep(&mut vault, query);
    assert_eq!((next.evaluated, next.written, next.kept, next.undecided, next.entered, next.left), (1, 0, 0, 1, 0, 0), "{next:?}");
    assert_eq!(verdicts(&mut vault, query), Vec::new(), "no verdict stands for the pair, the owner's included");
    let hers: Vec<Verdict> = done_as(vault.call_as(&bea.key, verbs::VERDICTS, &VerdictsArgs { query, after: None, limit: 0 }, home()));
    assert_eq!(hers, Vec::new(), "bea reads no verdict decided by the sealed claim");
    let stands: Vec<_> = changes(&mut vault, query).into_iter().map(|c| c.transition).collect();
    assert_eq!(stands, vec![Transition::Entered], "the \"entered\" stands as it was, until SQ-N8");
    let again = sweep(&mut vault, query);
    assert_eq!((again.written, again.undecided), (0, 1), "and at every sweep: {again:?}");
}

/// No "left" with fewer sources than its "entered". The claim that decided the "entered" is DELETED: the "left" cannot
/// name it (Memory takes only a source the act is shown), so none is written; the pair's verdict goes, the pair is
/// counted undecided and the "entered" stands. Need SQ-N8.
#[test]
fn a_left_that_cannot_name_a_deleted_claim_of_its_entered_is_not_written_and_the_pair_is_undecided() {
    let (mut vault, people, claims, query) = people_with_tiers();
    assert_eq!(sweep(&mut vault, query).entered, 2);
    delete_row(&mut vault, &claims[0]);
    let next = sweep(&mut vault, query);
    assert_eq!((next.evaluated, next.written, next.kept, next.undecided, next.left), (4, 0, 3, 1, 0), "{next:?}");
    let of_person: Vec<_> = changes(&mut vault, query).into_iter().filter(|c| c.entity == people[0]).map(|c| c.transition).collect();
    assert_eq!(of_person, vec![Transition::Entered], "the \"entered\" stands and no \"left\" is written, until SQ-N8");
    assert!(verdicts(&mut vault, query).iter().all(|v| v.entity != people[0]), "no verdict stands for the pair");
}

/// A re-entry takes a NEW epoch, never one used before (old `S/membership.rs`), also after an erase of a claim took
/// the pair's last change: an epoch is made from the id of the act that wrote its "entered", and no row is kept for
/// the pair beside its changes.
#[test]
fn a_re_entry_after_an_erase_of_the_claim_took_the_entered_is_a_new_epoch_and_a_new_id() {
    use core_pack_api::rows::scope::level;
    let (mut vault, people, claims, query) = people_with_tiers();
    assert_eq!(sweep(&mut vault, query).entered, 2);
    let of_person = |vault: &mut proofs_host::Vault| -> Vec<pack_saved_query::forms::Change> { changes(vault, query).into_iter().filter(|c| c.entity == people[0]).collect() };
    let first = of_person(&mut vault);
    assert_eq!(first.len(), 1);
    vault.erase_confirmed(&claims[0], home());
    vault.ticks(8);
    assert_eq!(of_person(&mut vault), Vec::new(), "the erase of the claim took the change it decided");
    state_tier_as(&mut vault, people[0], "gold", level::PRIVATE, "the second statement", home(), None);
    assert_eq!(sweep(&mut vault, query).entered, 1);
    let second = of_person(&mut vault);
    assert_eq!(second.iter().map(|c| c.transition).collect::<Vec<_>>(), vec![Transition::Entered]);
    assert_ne!(second[0].epoch, first[0].epoch, "a new epoch, never the one the erased change held");
    let kept: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("savedquery.") && key.table != kinds::VERDICT && key.table != kinds::CHANGE).collect();
    assert_eq!(kept, Vec::new(), "the pack keeps no row for a pair beside its verdicts and its changes");
    assert_ne!(second[0].id, first[0].id, "a hearer that keeps one row for each id sees a new id");
}

/// A new verdict decided by the same rows (here: a new version of the query) leaves the standing "entered" as it is
/// stored: the change, which travels, is not written again and so not sent again.
#[test]
fn a_new_verdict_decided_by_the_same_rows_does_not_write_the_standing_entered_again() {
    let mut vault = opened();
    person(&mut vault, "p0", "Berlin");
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    let stored = |vault: &mut proofs_host::Vault| -> Vec<_> {
        let rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::CHANGE).collect();
        vault.reopen();
        rows
    };
    let before = stored(&mut vault);
    assert_eq!(before.len(), 1);
    let v2: PutAnswer = owner(&mut vault, verbs::PUT, &put_args(Some(query), 1, IN_BERLIN));
    assert_eq!(v2.version, 2);
    let next = sweep(&mut vault, query);
    assert_eq!((next.written, next.entered, next.left), (1, 0, 0), "the door is open: a new verdict was written: {next:?}");
    assert_eq!(stored(&mut vault), before, "the stored change is the same row, stamp and all");
}

/// A person moved to another place INSIDE the query's place keeps the key and the level: the verdict is new (the
/// place is in the fingerprint), and the standing "entered" is NOT written again. Memory marks a source read at two
/// places as unknown: a rewrite would leave an "entered" that nobody reads, the owner included.
#[test]
fn a_person_moved_to_another_place_inside_the_querys_is_a_new_verdict_and_the_standing_entered_stays_readable() {
    let mut vault = opened();
    let moved = person_at(&mut vault, "p0", "Berlin", nook());
    let query = put_query(&mut vault, IN_BERLIN).query;
    let first = sweep(&mut vault, query);
    assert_eq!(first.entered, 1, "{first:?}");
    assert_eq!(person_at(&mut vault, "p0", "Berlin", home()), moved);
    let next = sweep(&mut vault, query);
    assert_eq!((next.written, next.kept, next.entered, next.left), (1, 0, 0, 0), "a new verdict, no turn: {next:?}");
    let standing: Vec<_> = changes(&mut vault, query).into_iter().map(|c| (c.entity, c.transition)).collect();
    assert_eq!(standing, vec![(moved, Transition::Entered)], "the owner still reads the one \"entered\"");
    let again = sweep(&mut vault, query);
    assert_eq!((again.written, again.kept, again.entered, again.left), (0, 1, 0, 0), "and no second \"entered\" follows: {again:?}");
}

/// The four receipt words: a done evaluate, sweep and pause name the word their receipt ends in.
#[test]
fn the_receipt_of_an_evaluate_a_sweep_and_a_pause_ends_in_the_word_of_what_it_did() {
    let mut vault = opened();
    person(&mut vault, "p0", "Berlin");
    let query = put_query(&mut vault, IN_BERLIN).query;
    let swept = |vault: &mut proofs_host::Vault| proofs_host::done(vault.owner_answer(verbs::SWEEP, &SweepArgs { query, version: 0, after: None }, home()), &verbs::SWEEP).1.word;
    let evaluated = vault.owner_answer(verbs::EVALUATE, &pack_saved_query::forms::EvaluateArgs { query, version: 0, entity: None, after: None }, home());
    assert_eq!(proofs_host::done(evaluated, &verbs::EVALUATE).1.word, Some(words::EVALUATED));
    assert_eq!(swept(&mut vault), Some(words::ENTERED), "a sweep that reported an entered");
    person(&mut vault, "p0", "Lyon");
    assert_eq!(swept(&mut vault), Some(words::LEFT), "a sweep that reported a left");
    assert_eq!(swept(&mut vault), Some(words::EVALUATED), "a sweep that reported no turn");
    let paused = vault.owner_answer(verbs::PAUSE, &StateArgs { query, seen_version: 1 }, home());
    assert_eq!(proofs_host::done(paused, &verbs::PAUSE).1.word, Some(words::PAUSED));
}

/// Sentence 7 for a claim: the claim is sealed, the person is not.
#[test]
fn s7_for_a_claim_a_second_reader_who_may_not_see_a_persons_claim_sees_no_verdict_for_that_person() {
    use core_pack_api::rows::scope::level;
    let mut vault = opened();
    let open = person(&mut vault, "open", "Berlin");
    let hidden = person(&mut vault, "hidden", "Berlin");
    state_tier(&mut vault, open, "gold");
    state_tier_at_level(&mut vault, hidden, "gold", level::SEALED);
    let bea = vault.let_in("bea", Some(home()));
    let query = put_query(&mut vault, IS_GOLD).query;
    assert_eq!(sweep(&mut vault, query).entered, 2, "the sweep reports both people to the owner");
    let owners: Vec<Id> = verdicts(&mut vault, query).into_iter().filter(|v| v.matched).map(|v| v.entity).collect();
    assert!(owners.contains(&open) && owners.contains(&hidden), "the owner sees a yes for both people: {owners:?}");
    // A change says that its evidence matched: it names the claim as a source, as its verdict does.
    let her_changes: Vec<pack_saved_query::forms::Change> = done_as(vault.call_as(&bea.key, verbs::CHANGES, &ChangesArgs { query, entity: None, after: None, limit: 0 }, home()));
    assert_eq!(her_changes.iter().map(|c| c.entity).collect::<Vec<_>>(), vec![open], "bea is shown the change of the claim she may read, and no change of the sealed one");
    let her_health: pack_saved_query::forms::Health = done_as(vault.call_as(&bea.key, verbs::HEALTH, &QueryRef { query }, home()));
    assert_eq!((her_health.verdicts, her_health.members, her_health.changes), (1, 1, 1), "bea's counts hold nothing of the hidden person");
    let owners_health: pack_saved_query::forms::Health = owner(&mut vault, verbs::HEALTH, &QueryRef { query });
    assert_eq!((owners_health.verdicts, owners_health.members, owners_health.changes), (2, 2, 2));
    let hers: Vec<Id> = match vault.call_as(&bea.key, verbs::VERDICTS, &VerdictsArgs { query, after: None, limit: 0 }, home()) {
        CallAnswer::Done { output, .. } => proofs_host::decode::<Vec<Verdict>>(&output).into_iter().map(|v| v.entity).collect(),
        other => panic!("bea reads the verdicts of a query she may read: {other:?}"),
    };
    assert!(hers.contains(&open), "the door is open: bea sees a verdict on a claim she may read");
    assert!(!hers.contains(&hidden), "bea sees no verdict for a person whose claim she may not read");
}

/// An edge_exists and a task_owner term read the edges the view gives: with none, the term is decided "no" and its
/// negation "yes" (no call of the contract and no verb of the core puts an edge: a door with one is not possible yet).
#[test]
fn an_edge_term_and_a_task_owner_term_are_decided_from_the_edges_the_view_gives() {
    let owner_hex = "01".repeat(33);
    for filter_text in [r#"{"op":"not","term":{"op":"edge_exists","edge_kind":"works_at","target":null}}"#.to_string(), format!(r#"{{"op":"not","term":{{"op":"task_owner","owner":"{owner_hex}"}}}}"#)] {
        let mut vault = opened();
        person(&mut vault, "p0", "Berlin");
        person(&mut vault, "p1", "Lyon");
        let query = put_query(&mut vault, &filter_text).query;
        let answer = evaluate(&mut vault, query);
        assert_eq!((answer.evaluated, answer.undecided, answer.written), (2, 0, 2), "{filter_text}: {answer:?}");
        assert!(verdicts(&mut vault, query).iter().all(|v| v.matched), "no edge: the negation holds for both");
    }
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
    // An evaluate between the put and the sweep works every verdict out again and reports nothing; the sweep then
    // keeps them, and the turns still carry the cause "definition".
    let redone = evaluate(&mut vault, query);
    assert_eq!((redone.written, redone.kept, redone.entered, redone.left), (4, 0, 0, 0), "every verdict is worked out again: {redone:?}");
    let reported = sweep(&mut vault, query);
    assert_eq!((reported.written, reported.kept, reported.entered, reported.left), (0, 4, 2, 2), "{reported:?}");
    let latest: Vec<_> = changes(&mut vault, query).into_iter().filter(|c| c.version == 2).collect();
    assert_eq!(latest.len(), 4);
    assert!(latest.iter().all(|c| c.cause == Cause::Definition), "{latest:?}");
    // The turns of one person: one epoch, entered and left, each with an id of its own.
    let of_first = |vault: &mut proofs_host::Vault| -> Vec<_> { changes(vault, query).into_iter().filter(|c| c.entity == first_person).collect() };
    assert_eq!(entries(&of_first(&mut vault)), (1, 1, 0));
    // A person whose evidence moves under the same version turns with the cause "data".
    person(&mut vault, "p0", "Lyon");
    assert_eq!(sweep(&mut vault, query).entered, 1);
    let third = of_first(&mut vault);
    assert_eq!(entries(&third), (2, 1, 1), "a new epoch, never the first again");
    let open = third.iter().find(|c| c.transition == Transition::Entered && !third.iter().any(|l| l.transition == Transition::Left && l.epoch == c.epoch)).expect("the open entry");
    assert_eq!(open.cause, Cause::Data);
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
fn s8_an_erase_of_one_evidence_row_takes_its_verdict_at_the_tick_that_lands_the_erase() {
    let mut vault = opened();
    let people: Vec<_> = (0..3).map(|n| person(&mut vault, &format!("p{n}"), "Berlin")).collect();
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 3);
    // The person's evidence changes once before the erase: the verdict that is replaced leaves its lineage row
    // behind (a bare delete), and the erase must reach that row too.
    person(&mut vault, "p0", "Lyon");
    assert_eq!(sweep(&mut vault, query).left, 1);
    let gone = people[0].to_stored();
    let pack_tables = |vault: &mut proofs_host::Vault| -> Vec<String> { vault.tables_holding(&gone).into_iter().filter(|t| t.starts_with("savedquery.") || t.starts_with("memory.lineage")).collect() };
    let before = pack_tables(&mut vault);
    assert!(before.iter().any(|t| t.starts_with("savedquery.verdict")) && before.iter().any(|t| t.starts_with("savedquery.change")), "first, the rows that name the person are there: {before:?}");
    vault.reopen();
    // The Owner's erase is confirmed, then taken on by a tick. At the first tick after which the person's own row is
    // gone, no row of the pack names the person: the verdict and the changes went at the tick that landed the erase.
    vault.erase_confirmed(&entity_key(people[0]), home());
    let mut ticks = 0;
    loop {
        vault.ticks(1);
        ticks += 1;
        let rows = vault.stored_rows();
        vault.reopen();
        let names_the_person = |key: &core_pack_api::rows::store::RowKey| key.key.windows(gone.len()).any(|part| part == gone);
        if rows.iter().all(|(key, _)| *key != entity_key(people[0])) {
            let left: Vec<_> = rows.iter().filter(|(key, _)| key.table.as_str().starts_with("savedquery.") && names_the_person(key)).collect();
            assert!(left.is_empty(), "the tick that landed the erase (tick {ticks}) took the person's verdict and changes: {left:?}");
            break;
        }
        assert!(ticks < 8, "the erase landed within its ticks");
    }
    assert_eq!(pack_tables(&mut vault), Vec::<String>::new(), "no row of the pack and no lineage row holds the person's id, in a key or a body");
    vault.reopen();
    assert_eq!(verdicts(&mut vault, query).len(), 2);
}

/// Sentence 8, its second half. An archive writes the query's entity again.
#[test]
fn s8_an_archive_takes_the_querys_verdicts_changes_and_sweep() {
    let mut vault = opened();
    for n in 0..3 {
        person(&mut vault, &format!("p{n}"), "Berlin");
    }
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 3);
    let of_the_query = |vault: &mut proofs_host::Vault| -> usize { vault.stored_rows().into_iter().filter(|(key, _)| [kinds::VERDICT, kinds::CHANGE].contains(&key.table) && key.key.starts_with(&query.to_stored())).count() };
    assert_eq!(of_the_query(&mut vault), 6, "first, three verdicts and three changes are stored");
    vault.reopen();
    // Archive: one way; its verdicts, changes and sweep go.
    let archived: StateAnswer = owner(&mut vault, verbs::ARCHIVE, &StateArgs { query, seen_version: 1 });
    assert_eq!(archived.state, QueryState::Archived);
    assert_eq!(of_the_query(&mut vault), 0, "no verdict and no change of the archived query is left");
    vault.reopen();
    let fired = vault.tick_after(3_600_000);
    assert!(fired.receipts.iter().all(|receipt| receipt.verb != verbs::SWEEP), "the sweep was taken off: {fired:?}");
}

#[test]
fn a_watch_on_one_row_says_it_changed_once_the_row_is_written_again_and_a_clear_takes_it_out() {
    let mut vault = opened();
    let p0 = person(&mut vault, "p0", "Lyon");
    let row = entity_key(p0);
    let set: pack_saved_query::forms::Watch = owner(&mut vault, verbs::WATCH_SET, &pack_saved_query::forms::WatchArgs { row: row.clone() });
    let again: pack_saved_query::forms::Watch = owner(&mut vault, verbs::WATCH_SET, &pack_saved_query::forms::WatchArgs { row: row.clone() });
    assert_eq!(set, again, "one watch for each watcher and row");
    let list = |vault: &mut proofs_host::Vault| -> Vec<pack_saved_query::forms::Watch> { owner(vault, verbs::WATCH_LIST, &pack_saved_query::forms::WatchListArgs {}) };
    assert_eq!(list(&mut vault).iter().map(|w| w.changed).collect::<Vec<_>>(), vec![false]);
    vault.tick_after(1_000);
    person(&mut vault, "p0", "Berlin");
    assert_eq!(list(&mut vault).iter().map(|w| w.changed).collect::<Vec<_>>(), vec![true], "the row was written since");
    // A set over a watch that is on keeps what it saw: "it changed" is not lost by setting again.
    let kept: pack_saved_query::forms::Watch = owner(&mut vault, verbs::WATCH_SET, &pack_saved_query::forms::WatchArgs { row: row.clone() });
    assert_eq!(kept.seen_version, set.seen_version);
    assert_eq!(list(&mut vault).iter().map(|w| w.changed).collect::<Vec<_>>(), vec![true], "still changed after a second set");
    // The list is cut to the call's place: asked in another world, the Owner's watch of this one is not in it.
    let elsewhere = core_pack_api::rows::scope::Place::whole_world(Id::of(core_pack_api::base::fingerprint::Purpose::new("savedquery.door_test.other"), &[b"other"]));
    let there: Vec<pack_saved_query::forms::Watch> = owner_at(&mut vault, verbs::WATCH_LIST, &pack_saved_query::forms::WatchListArgs {}, elsewhere);
    assert!(there.is_empty(), "{there:?}");
    let _: pack_saved_query::forms::Watch = owner(&mut vault, verbs::WATCH_CLEAR, &pack_saved_query::forms::WatchArgs { row: row.clone() });
    assert!(list(&mut vault).is_empty());
    // A watch on a row that is deleted afterwards is not answered as "unchanged": it is out of the list.
    let _: pack_saved_query::forms::Watch = owner(&mut vault, verbs::WATCH_SET, &pack_saved_query::forms::WatchArgs { row });
    assert_eq!(list(&mut vault).len(), 1);
    delete_person(&mut vault, p0);
    assert!(list(&mut vault).is_empty(), "the watch of a deleted row is not in the list");
}

#[test]
fn a_pause_stops_evaluation_and_a_resume_undoes_it_and_read_and_health_answer_the_query_as_it_stands() {
    use pack_saved_query::forms::{Health, QueryView};
    let mut vault = opened();
    person(&mut vault, "p0", "Berlin");
    let query = put_query(&mut vault, IN_BERLIN).query;
    let paused: StateAnswer = owner(&mut vault, verbs::PAUSE, &StateArgs { query, seen_version: 1 });
    assert_eq!(paused.state, QueryState::Paused);
    let answer = vault.owner_answer(verbs::EVALUATE, &pack_saved_query::forms::EvaluateArgs { query, version: 0, entity: None, after: None }, home());
    assert_eq!(word_of(answer), words::NOT_ACTIVE.as_str(), "a paused query is not evaluated");
    let resumed: StateAnswer = owner(&mut vault, verbs::RESUME, &StateArgs { query, seen_version: 1 });
    assert_eq!((resumed.state, resumed.version), (QueryState::Active, 1), "the resume undoes the pause, the version stands");
    assert_eq!(sweep(&mut vault, query).entered, 1);
    let read: QueryView = owner(&mut vault, verbs::READ, &QueryRef { query });
    assert_eq!((read.query, read.filter.as_str(), read.state), (query, IN_BERLIN, QueryState::Active));
    let health: Health = owner(&mut vault, verbs::HEALTH, &QueryRef { query });
    assert_eq!((health.verdicts, health.members, health.changes), (1, 1, 1));
}

/// One pair's changes as a hearer tells them, with no order of time and no count read from an epoch: how many epochs
/// hold an "entered", how many of them a "left", how many stand open. Every "left" carries the epoch of an "entered"
/// that is read with it, an epoch holds one of each at most, and no id is twice.
fn entries(changes: &[pack_saved_query::forms::Change]) -> (usize, usize, usize) {
    use std::collections::BTreeSet;
    let of = |turn: Transition| -> BTreeSet<Id> { changes.iter().filter(|c| c.transition == turn).map(|c| c.epoch).collect() };
    let (entered, left) = (of(Transition::Entered), of(Transition::Left));
    assert!(left.is_subset(&entered), "a left carries the epoch of its entered: {changes:?}");
    assert_eq!(entered.len() + left.len(), changes.len(), "one entered and one left at most for each epoch: {changes:?}");
    assert_eq!(changes.iter().map(|c| c.id).collect::<BTreeSet<_>>().len(), changes.len(), "no id is twice: {changes:?}");
    (entered.len(), left.len(), entered.len() - left.len())
}

/// THE EPOCH TELLS NOTHING. Sealed gold (an "entered" hidden from the second reader), open silver (the "left",
/// hidden), open gold (an "entered" she is shown). What she reads of that person is, field for field and byte for
/// byte in length, what she reads of a twin who enters for the first time in the same sweep: an epoch that is the
/// change's own id, no count, no gap, no field that says "again"; and the epoch is another one than the hidden entry's.
#[test]
fn a_shown_entered_after_a_hidden_entered_and_a_hidden_left_reads_to_a_second_reader_as_a_first_entered() {
    use core_pack_api::rows::scope::level;
    let mut vault = opened();
    let again = person(&mut vault, "p0", "Berlin");
    let twin = person(&mut vault, "p1", "Berlin");
    let sealed = state_tier_at_level(&mut vault, again, "gold", level::SEALED);
    let bea = vault.let_in("bea", Some(home()));
    let query = put_query(&mut vault, IS_GOLD).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    assert_eq!(told(&mut vault, &bea, query), (Vec::new(), 0, 0), "sealed gold: the entered is hidden from bea");
    let hidden_epoch = changes(&mut vault, query)[0].epoch;
    let silver = replace_tier(&mut vault, &sealed, again, "silver");
    assert_eq!(sweep(&mut vault, query).left, 1);
    assert_eq!(told(&mut vault, &bea, query), (Vec::new(), 0, 0), "open silver: the left is hidden from bea");
    replace_tier_as(&mut vault, &silver, again, "gold", level::PRIVATE, "the third statement");
    state_tier(&mut vault, twin, "gold");
    let both = sweep(&mut vault, query);
    assert_eq!((both.entered, both.undecided), (2, 0), "open gold, and the twin's first entry: {both:?}");
    let owners: Vec<_> = changes(&mut vault, query).into_iter().filter(|c| c.entity == again).collect();
    assert_eq!(entries(&owners), (2, 1, 1), "the owner reads the three changes of the pair");
    let (hers, counted, members) = told(&mut vault, &bea, query);
    assert_eq!((hers.len(), counted, members), (2, 2, 2), "bea is shown the two entered and nothing else: {hers:?}");
    let shown = |entity: Id| hers.iter().find(|c| c.entity == entity).expect("an entered she is shown").clone();
    let (third, first) = (shown(again), shown(twin));
    // Everything that is no id of the person or of the entry is the same; the ids have the same form.
    let plain = |c: &pack_saved_query::forms::Change| {
        let rows: Vec<_> = c.decided_by.iter().map(|(key, at, place)| (key.table.clone(), key.key.len(), *at, *place)).collect();
        (c.query, c.transition, c.cause, c.version, c.detected_at, rows, c.id == c.epoch, postcard::to_allocvec(c).expect("plain data").len())
    };
    assert_eq!(plain(&third), plain(&first), "the entered after a hidden entry reads as a first entered");
    assert_ne!(third.epoch, hidden_epoch, "another entry than the hidden one");
}

/// THE PAIR'S ROW. A person's place moves inside the query's place, and then the evidence changes, twice in a row:
/// each change is written as one new row and the owner reads it. No row of the pack is written again in place for
/// the pair, so none is left that Memory shows to no one, and no later change of the pair is refused.
#[test]
fn a_person_whose_place_moved_and_whose_evidence_then_changes_twice_has_each_change_written_and_read() {
    let mut vault = opened();
    let moved = person_at(&mut vault, "p0", "Berlin", nook());
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    assert_eq!(person_at(&mut vault, "p0", "Berlin", home()), moved, "the same person, at another place inside the query's");
    person(&mut vault, "p0", "Lyon");
    let away = sweep(&mut vault, query);
    assert_eq!((away.left, away.undecided), (1, 0), "the first change after the move: {away:?}");
    assert_eq!(entries(&changes(&mut vault, query)), (1, 1, 0), "the owner reads the left");
    person(&mut vault, "p0", "Berlin");
    let back = sweep(&mut vault, query);
    assert_eq!((back.entered, back.undecided), (1, 0), "the second change after the move: {back:?}");
    assert_eq!(entries(&changes(&mut vault, query)), (2, 1, 1), "the owner reads the new entry");
    person(&mut vault, "p0", "Lyon");
    let gone = sweep(&mut vault, query);
    assert_eq!((gone.left, gone.undecided), (1, 0), "and the one after it: {gone:?}");
    assert_eq!(entries(&changes(&mut vault, query)), (2, 2, 0));
    let health: pack_saved_query::forms::Health = owner(&mut vault, verbs::HEALTH, &QueryRef { query });
    assert_eq!((health.members, health.changes), (0, 4), "health reads no member and the four changes");
}

/// A standing "entered" stays readable after ANY later rewrite, not only the first. The person's place moves inside
/// the query's place (no rewrite), and LATER the person's level moves: the "entered" must then name the person as
/// the row stands now. Written in place it would name one source at two places and be read by no one; it is written
/// anew, the same epoch under a new id, and the owner reads it. The "left" that follows ends that epoch.
#[test]
fn a_standing_entered_is_written_anew_and_stays_readable_when_its_evidence_moves_after_the_persons_place_moved() {
    use core_pack_api::rows::scope::level;
    let mut vault = opened();
    let moved = person_at(&mut vault, "p0", "Berlin", nook());
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    let first = changes(&mut vault, query);
    assert_eq!(person_at(&mut vault, "p0", "Berlin", home()), moved);
    assert_eq!(sweep(&mut vault, query).written, 1, "the place moved: a new verdict, the entered as it is");
    assert_eq!(changes(&mut vault, query), first);
    assert_eq!(person_at_level(&mut vault, "p0", "Berlin", home(), level::SEALED), moved);
    let next = sweep(&mut vault, query);
    assert_eq!((next.written, next.entered, next.left, next.undecided), (1, 0, 0, 0), "the level moved: a new verdict, no turn: {next:?}");
    let anew = changes(&mut vault, query);
    assert_eq!(anew.iter().map(|c| (c.epoch, c.transition)).collect::<Vec<_>>(), vec![(first[0].epoch, Transition::Entered)], "the owner reads the one entered, the same entry");
    assert_ne!(anew[0].id, first[0].id, "written anew, not in place");
    let again = sweep(&mut vault, query);
    assert_eq!((again.written, again.entered, again.undecided), (0, 0, 0), "and no second entered follows: {again:?}");
    person_at_level(&mut vault, "p0", "Lyon", home(), level::SEALED);
    let away = sweep(&mut vault, query);
    assert_eq!((away.left, away.undecided), (1, 0), "{away:?}");
    assert_eq!(entries(&changes(&mut vault, query)), (1, 1, 0), "the left ends the epoch of the entered written anew");
}
