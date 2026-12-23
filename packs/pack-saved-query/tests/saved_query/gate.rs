//! The sentences of the brief's section 6, one test each, named as the sentence.

use crate::set_up::*;
use pack_saved_query::forms::Verdict;

use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use pack_saved_query::forms::{Cause, ChangesArgs, QueryRef, QueryState, StateAnswer, StateArgs, Transition, VerdictsArgs};
use pack_saved_query::{verbs, words};
use proofs_host::refused;

fn word_of(answer: CallAnswer) -> String {
    refused(answer).word.as_str().to_string()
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

// Guards against an agent's wider-place put widening a narrow query's reach to the whole vault.
#[test]
fn a_new_version_sent_from_a_wider_place_leaves_the_stored_querys_place_as_it_was() {
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::scope::{Axis, Place};
    use pack_saved_query::forms::PutAnswer;

    let nook = Place { relationship: Axis::One(Id::of(Purpose::new("savedquery.door_test"), &[b"a nook"])), ..home() };
    let mut vault = opened();
    let put: PutAnswer = owner_at(&mut vault, verbs::PUT, &put_args(None, 0, IN_BERLIN), nook.clone());
    let place_of = |vault: &mut proofs_host::Vault| -> Place {
        let rows = vault.stored_rows();
        vault.reopen();
        rows.into_iter().find(|(key, _)| *key == entity_key(put.query)).expect("the query's row").1.place
    };
    assert_eq!(place_of(&mut vault), nook, "the first put takes the call's place");
    let v2: PutAnswer = owner(&mut vault, verbs::PUT, &put_args(Some(put.query), 1, IN_BERLIN));
    assert_eq!(v2.version, 2);
    assert_eq!(place_of(&mut vault), nook, "a new version from a wider place does not move the query");
}

// Guards: a stale read must not archive or rewrite the current query version.
#[test]
fn a_pause_resume_or_archive_on_a_stale_version_is_refused() {
    let mut vault = opened();
    let query = put_query(&mut vault, IN_BERLIN).query;
    let v2: pack_saved_query::forms::PutAnswer = owner(&mut vault, verbs::PUT, &put_args(Some(query), 1, IN_BERLIN));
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
