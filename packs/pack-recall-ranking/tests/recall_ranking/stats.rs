//! Corpus telemetry through the Gate. Compare the actual bytes across a change in hidden rows.

use crate::set_up::{
    capture_runs, claim, derived, elsewhere, home, opened, opened_with_links, record, record_at,
};
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::Audience;
use core_pack_api::base::Id;
use core_pack_api::decls::grant::{EndChoice, GrantKind, Holder, powers};
use core_pack_api::rows::memory::{Source, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::{Axis, Moment, Place, level};
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{StatsArgs, StatsReply, TableCounts};
use pack_recall_ranking::{body, declaration, kinds, verbs::STATS, words};
use proofs_host::linking_pack::{held_node, link, node};
use proofs_host::{
    Build, LetIn, MillisecondALook, Reach, Vault, decode, done, openings::at, refused,
};
use std::sync::Arc;

fn terms(words: &[&str]) -> StatsArgs {
    StatsArgs {
        terms: words.iter().map(|s| (*s).into()).collect(),
        ..StatsArgs::default()
    }
}

fn stats(vault: &mut Vault, args: &StatsArgs) -> StatsReply {
    vault.owner_at(STATS, args, home())
}

fn as_reader(vault: &mut Vault, who: LetIn, args: &StatsArgs) -> Vec<u8> {
    done(vault.call_at(Some(who), STATS, args, home()), &STATS).0
}

#[test]
fn counts_all_four_tables_and_documents_not_occurrences() {
    let mut vault = opened_with_links();
    let a = node(&mut vault, "a", "heron", home());
    let b = node(&mut vault, "b", "willow", home());
    link(&mut vault, &a, &b, home());
    claim(
        &mut vault,
        Id::from_stored(&a.key).unwrap(),
        "facts.seen_by",
        "Ada",
        "sighting",
    );
    record(&mut vault, "river", "heron heron");
    let reply = stats(&mut vault, &terms(&["heron", "absent", "Ada"]));
    assert_eq!(
        reply.visible_counts,
        TableCounts {
            entities: 2,
            claims: 1,
            records: 1,
            edges: 1,
            capped: false,
        }
    );
    assert_eq!(reply.word_documents, 4);
    assert_eq!(
        reply.term_df,
        [("heron".into(), 2), ("absent".into(), 0), ("Ada".into(), 1)].into()
    );
    assert!(reply.word_stats_complete && !reply.deadline_hit && reply.complete);
}

#[test]
fn absent_options_in_the_json_form_give_all_indexed_tables_but_no_terms() {
    let mut v = opened_with_links();
    record(&mut v, "r1", "oak");
    node(&mut v, "n1", "elm", home());
    let args = serde_json::from_str("{}").unwrap();
    let reply = stats(&mut v, &args);
    assert_eq!(reply.word_documents, 2);
    assert!(reply.term_df.is_empty() && reply.complete);
}

#[test]
fn mean_counts_repeated_tokens_and_document_lengths_with_source_marks() {
    let mut v = opened();
    let first = record(&mut v, "first", "oak");
    derived(&mut v, "next", "oak oak", &first);
    let reply = stats(&mut v, &terms(&["oak"]));
    assert_eq!(reply.term_df["oak"], 2);
    assert_eq!(reply.mean_length_milli, 1500);
}

#[test]
fn tables_select_the_corpus_not_the_counts() {
    let mut v = opened_with_links();
    node(&mut v, "tree", "elm", home());
    record(&mut v, "first", "red oak");
    let args = StatsArgs {
        tables: vec![TABLE_RECORD],
        ..terms(&["elm", "oak"])
    };
    let reply = stats(&mut v, &args);
    assert_eq!(reply.visible_counts.entities, 1);
    assert_eq!(reply.word_documents, 1);
    assert_eq!(reply.mean_length_milli, 2000);
    assert_eq!(reply.term_df["elm"], 0);
    assert_eq!(reply.term_df["oak"], 1);
}

#[test]
fn an_empty_word_corpus_has_zero_mean_even_with_visible_rows() {
    let mut v = opened_with_links();
    held_node(&mut v, "private", "willow", home());
    let reply = stats(&mut v, &terms(&["willow"]));
    assert_eq!(reply.visible_counts.entities, 1);
    assert_eq!((reply.word_documents, reply.mean_length_milli), (0, 0));
    assert_eq!(reply.term_df["willow"], 0);
    assert!(reply.word_stats_complete && reply.complete);
}

#[test]
fn multiple_tables_are_a_union_not_a_sum_of_repeated_requests() {
    let mut v = opened_with_links();
    node(&mut v, "tree", "elm", home());
    record(&mut v, "first", "elm");
    let args = StatsArgs {
        tables: vec![TABLE_ENTITY, TABLE_RECORD, TABLE_RECORD],
        ..terms(&["elm"])
    };
    let reply = stats(&mut v, &args);
    assert_eq!((reply.word_documents, reply.term_df["elm"]), (2, 2));
}

#[test]
fn a_multiword_term_uses_memorys_document_intersection() {
    let mut v = opened();
    record(&mut v, "one", "red");
    record(&mut v, "two", "oak");
    record(&mut v, "both", "oak and red");
    let reply = stats(&mut v, &terms(&["red oak"]));
    assert_eq!(reply.term_df["red oak"], 1);
}

#[test]
fn duplicate_requests_collapse_without_losing_the_requested_spelling() {
    let mut v = opened();
    record(&mut v, "tree", "oak");
    let reply = stats(&mut v, &terms(&["oak", " OAK ", "oak"]));
    assert_eq!(
        reply.term_df,
        [("oak".into(), 1), (" OAK ".into(), 1)].into()
    );
}

#[test]
fn a_term_the_index_skips_still_gets_a_zero() {
    let mut v = opened();
    record(&mut v, "tree", "oak");
    let reply = stats(&mut v, &terms(&[" ", "oak"]));
    assert_eq!(reply.term_df[" "], 0);
    assert!(reply.complete);
}

#[test]
fn places_narrow_both_counts_and_words_before_the_cap() {
    let mut v = opened();
    record(&mut v, "here", "elm");
    record_at(&mut v, "away", "elm cedar", elsewhere());
    let args = StatsArgs {
        places: vec![home()],
        count_cap: Some(2),
        ..terms(&["cedar", "elm"])
    };
    let reply = stats(&mut v, &args);
    assert_eq!(reply.visible_counts.records, 1);
    assert_eq!(reply.word_documents, 1);
    assert_eq!(reply.mean_length_milli, 1000);
    assert_eq!(reply.term_df["cedar"], 0);
    assert_eq!(reply.term_df["elm"], 1);
    assert!(reply.complete);
}

#[test]
fn unspecified_places_use_the_frame_even_for_the_owner() {
    let mut v = opened();
    record(&mut v, "here", "elm");
    record_at(&mut v, "away", "cedar", elsewhere());
    let reply: StatsReply = v.owner_at(STATS, &terms(&["elm", "cedar"]), elsewhere());
    assert_eq!(reply.visible_counts.records, 1);
    assert_eq!(reply.term_df["elm"], 0);
    assert_eq!(reply.term_df["cedar"], 1);
}

#[test]
fn overlapping_places_charge_the_same_row_only_once() {
    let mut v = opened();
    let inner = Place {
        facet: Axis::One(elsewhere().world),
        ..home()
    };
    record_at(&mut v, "inner", "oak", inner);
    record(&mut v, "outer", "oak");
    let args = StatsArgs {
        places: vec![inner, home(), inner],
        count_cap: Some(3),
        ..terms(&["oak"])
    };
    let reply = stats(&mut v, &args);
    assert_eq!(reply.visible_counts.records, 2);
    assert_eq!(reply.term_df["oak"], 2);
    assert!(reply.complete);
}

#[test]
fn a_named_place_can_add_another_world_the_caller_reads() {
    let mut v = opened();
    record(&mut v, "here", "elm");
    record_at(&mut v, "away", "elm cedar", elsewhere());
    let args = StatsArgs {
        places: vec![home(), elsewhere()],
        ..terms(&["elm"])
    };
    let reply = stats(&mut v, &args);
    assert_eq!(reply.visible_counts.records, 2);
    assert_eq!(reply.word_documents, 2);
    assert_eq!(reply.term_df["elm"], 2);
    assert_eq!(reply.mean_length_milli, 1500);
}

#[test]
fn hidden_rows_change_neither_counts_nor_df_nor_any_reply_byte() {
    let mut vault = opened();
    let reader = vault.let_in("reader", Some(home()));
    record(&mut vault, "public", "heron");
    let args = StatsArgs {
        places: vec![home(), elsewhere()],
        terms: vec!["heron".into(), "nightjar".into()],
        ..StatsArgs::default()
    };
    let before = as_reader(&mut vault, reader, &args);
    let seen: StatsReply = decode(&before);
    assert_eq!(
        seen.visible_counts,
        TableCounts {
            records: 1,
            ..TableCounts::default()
        }
    );
    assert_eq!(seen.word_documents, 1);
    assert_eq!(seen.term_df["heron"], 1);
    assert_eq!(seen.term_df["nightjar"], 0);
    assert!(seen.complete);
    record_at(&mut vault, "secret", "nightjar heron", elsewhere());
    let owner = stats(&mut vault, &args);
    assert!(owner.term_df["nightjar"] > 0);
    assert_eq!(as_reader(&mut vault, reader, &args), before);
    let outside = StatsArgs {
        places: vec![elsewhere()],
        ..args
    };
    let empty: StatsReply = decode(&as_reader(&mut vault, reader, &outside));
    assert_eq!(empty.word_documents, 0);
    assert_eq!(empty.mean_length_milli, 0);
    assert_eq!(empty.term_df["heron"], 0);
    assert_eq!(empty.visible_counts, TableCounts::default());
}

#[test]
fn a_note_restricted_after_indexing_leaves_no_posting_for_a_non_reader() {
    let mut v = opened();
    let reader = v.let_in("member", Some(home()));
    let keeper = v.let_in("keeper", Some(home()));
    let args = terms(&["poppy"]);
    let before = as_reader(&mut v, reader, &args);
    let note = record(&mut v, "private", "poppy");
    let visible: StatsReply = decode(&as_reader(&mut v, reader, &args));
    assert_eq!(visible.term_df["poppy"], 1);
    v.hold_rows(&[note], Readers::named([keeper.person.0]));
    assert_eq!(as_reader(&mut v, reader, &args), before);
}

#[test]
fn a_band_above_the_readers_sight_has_no_effect_even_in_the_same_place() {
    let mut v = opened();
    let reader = v.let_in("member", Some(home()));
    let args = terms(&["oak"]);
    let before = as_reader(&mut v, reader, &args);
    let sealed = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: "oak".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::SEALED,
        written_from: vec![],
        origin: b"sealed".to_vec(),
        occurred: None,
    };
    let _: RowKey = v.owner_at(PUT_RECORD, &sealed, home());
    assert_eq!(as_reader(&mut v, reader, &args), before);
}

#[test]
fn an_in_scope_summary_cannot_reveal_its_out_of_scope_source() {
    let mut v = opened();
    let reader = v.let_in("member", Some(home()));
    let source = record_at(&mut v, "private", "oak", elsewhere());
    let args = terms(&["acorn"]);
    let before = as_reader(&mut v, reader, &args);
    derived(&mut v, "summary", "acorn", &source);
    assert_eq!(stats(&mut v, &args).term_df["acorn"], 1);
    assert_eq!(as_reader(&mut v, reader, &args), before);
}

#[test]
fn read_sight_alone_does_not_grant_the_verb() {
    let mut v = opened();
    let reader = v.let_in("reader", None);
    v.give(
        Holder::person(reader.person),
        None,
        &[powers::READ],
        Reach::At(home()),
    );
    let answer = v.call_at(Some(reader), STATS, &StatsArgs::default(), home());
    assert_eq!(refused(answer).word.as_str(), "grant.missing_power");
}

#[test]
fn taking_back_read_sight_closes_the_verb_even_after_a_successful_call() {
    let mut v = opened();
    let reader = v.let_in("reader", None);
    let holder = Holder::person(reader.person);
    v.give(holder, None, &[STATS], Reach::At(home()));
    let grant = v.grant(holder, None, &[powers::READ], Reach::At(home()));
    record(&mut v, "one", "elm");
    let args = terms(&["elm"]);
    let allowed: StatsReply = decode(&as_reader(&mut v, reader, &args));
    assert_eq!(allowed.word_documents, 1);
    v.take_back(grant);
    let answer = v.call_at(Some(reader), STATS, &args, home());
    assert_eq!(refused(answer).word.as_str(), "grant.missing_power");
}

#[test]
fn the_owners_answer_is_narrowed_to_the_audience_too() {
    let mut v = opened();
    let reader = v.let_in("guest", Some(home()));
    record(&mut v, "one", "oak");
    record_at(&mut v, "two", "oak elm", elsewhere());
    let args = StatsArgs {
        places: vec![home(), elsewhere()],
        ..terms(&["oak", "elm"])
    };
    let mut frame = at(home(), &args);
    frame.audience.push(Audience::Person(reader.person.0));
    assert_eq!(stats(&mut v, &args).word_documents, 2);
    let joint = done(v.owner_frame(STATS, frame, home()), &STATS).0;
    assert_eq!(joint, as_reader(&mut v, reader, &args));
}

#[test]
fn a_frame_outside_read_sight_refuses_identically_whether_populated_or_not() {
    let mut v = opened();
    let reader = v.let_in("reader", Some(home()));
    v.give(
        Holder::person(reader.person),
        None,
        &[STATS],
        Reach::At(elsewhere()),
    );
    let args = terms(&["cedar"]);
    let empty = refused(v.call_at(Some(reader), STATS, &args, elsewhere()));
    record_at(&mut v, "secret", "cedar", elsewhere());
    let full = refused(v.call_at(Some(reader), STATS, &args, elsewhere()));
    assert_eq!(empty.word.as_str(), "grant.missing_power");
    assert_eq!(empty, full);
}

#[test]
fn a_temporary_read_grant_contributes_only_while_it_stands() {
    let mut v = opened();
    let reader = v.let_in("reader", Some(home()));
    record_at(&mut v, "temporary", "oak", elsewhere());
    let args = StatsArgs {
        places: vec![elsewhere()],
        ..terms(&["oak"])
    };
    let before = as_reader(&mut v, reader, &args);
    let end = v.now() + 60_000;
    v.give_of_kind(
        Holder::person(reader.person),
        None,
        &[powers::READ],
        Reach::At(elsewhere()),
        GrantKind::OrdinaryEnding {
            end: EndChoice::At(Moment(end)),
        },
    );
    let during: StatsReply = decode(&as_reader(&mut v, reader, &args));
    assert_eq!(during.term_df["oak"], 1);
    v.machine.at(end + 1);
    assert_eq!(as_reader(&mut v, reader, &args), before);
}

#[test]
fn the_cap_is_per_table_and_does_not_truncate_df() {
    let mut v = opened_with_links();
    for origin in ["a", "b", "c"] {
        record(&mut v, origin, "elm");
        node(&mut v, origin, "elm", home());
    }
    let args = StatsArgs {
        count_cap: Some(2),
        ..terms(&["elm"])
    };
    let reply = stats(&mut v, &args);
    assert_eq!(reply.visible_counts.records, 2);
    assert_eq!(reply.visible_counts.entities, 2);
    assert!(reply.visible_counts.capped && !reply.complete);
    assert!(reply.word_stats_complete && !reply.deadline_hit);
    assert_eq!(reply.term_df["elm"], 6);
}

#[test]
fn reaching_the_limit_is_a_cut_without_needing_an_extra_row() {
    let mut v = opened();
    record(&mut v, "one", "elm");
    let args = StatsArgs {
        count_cap: Some(1),
        ..StatsArgs::default()
    };
    let reply = stats(&mut v, &args);
    assert_eq!(reply.visible_counts.records, 1);
    assert!(reply.visible_counts.capped && !reply.complete);
}

#[test]
fn a_zero_cap_is_not_memorys_unlimited_read() {
    let mut v = opened();
    record(&mut v, "one", "elm");
    let args = StatsArgs {
        count_cap: Some(0),
        ..StatsArgs::default()
    };
    let reply = stats(&mut v, &args);
    assert_eq!(reply.visible_counts.records, 0);
    assert!(reply.visible_counts.capped && !reply.complete);
    assert_eq!(reply.word_documents, 1);
}

#[test]
fn a_holders_only_row_cannot_tip_the_readers_capped_bit() {
    let mut v = opened_with_links();
    let reader = v.let_in("member", Some(home()));
    node(&mut v, "a", "elm", home());
    held_node(&mut v, "b", "oak", home());
    let args = StatsArgs {
        count_cap: Some(2),
        ..StatsArgs::default()
    };
    assert!(stats(&mut v, &args).visible_counts.capped);
    let reply: StatsReply = decode(&as_reader(&mut v, reader, &args));
    assert_eq!(reply.visible_counts.entities, 1);
    assert!(!reply.visible_counts.capped && reply.complete);
}

fn input_refused(v: &mut Vault, args: &StatsArgs) {
    let answer = v.call_at(None, STATS, args, home());
    assert_eq!(refused(answer).word, words::INPUT_REFUSED);
}

#[test]
fn the_term_limit_is_before_deduplication() {
    let mut v = opened();
    let mut args = StatsArgs {
        terms: vec!["x".into(); 64],
        ..StatsArgs::default()
    };
    assert_eq!(stats(&mut v, &args).term_df.len(), 1);
    args.terms.push("x".into());
    input_refused(&mut v, &args);
}

#[test]
fn a_terms_limit_is_in_utf8_bytes_not_characters() {
    let mut v = opened();
    let mut args = StatsArgs {
        terms: vec!["é".repeat(128)],
        ..StatsArgs::default()
    };
    assert!(stats(&mut v, &args).term_df.contains_key(&args.terms[0]));
    args.terms[0].push('x');
    input_refused(&mut v, &args);
}

#[test]
fn the_place_limit_counts_repetitions() {
    let mut v = opened();
    let mut args = StatsArgs {
        places: vec![home(); 32],
        ..StatsArgs::default()
    };
    assert!(stats(&mut v, &args).complete);
    args.places.push(home());
    input_refused(&mut v, &args);
}

#[test]
fn the_table_limit_is_independent_of_the_number_of_terms() {
    let mut v = opened();
    let mut args = StatsArgs {
        tables: vec![TABLE_RECORD; 16],
        ..StatsArgs::default()
    };
    assert!(stats(&mut v, &args).complete);
    args.tables.push(TABLE_CLAIM);
    input_refused(&mut v, &args);
}

#[test]
fn an_oversized_input_is_refused_even_with_a_decodable_prefix() {
    let mut v = opened();
    let mut input = at(home(), &StatsArgs::default());
    input.args.resize(64 * 1024 + 1, 0);
    let answer = v.owner_frame(STATS, input, home());
    assert_eq!(refused(answer).word, words::INPUT_REFUSED);
}

fn timed_vault() -> Vault {
    let build = Build::default().with_pack(declaration(), body());
    let mut vault = Vault::open(build.opening_with(|opening| {
        opening.ports.steady = Some(Arc::new(MillisecondALook::default()));
    }));
    vault.install(&declaration());
    vault
}

#[test]
fn an_expired_act_returns_incomplete_word_statistics() {
    let mut vault = timed_vault();
    record(&mut vault, "one", "elm");
    let mut input = at(home(), &terms(&["elm"]));
    input.deadline_ms = Some(1);
    let (bytes, receipt) = done(vault.owner_frame(STATS, input, home()), &STATS);
    let reply: StatsReply = decode(&bytes);
    assert!(receipt.partial && reply.deadline_hit);
    assert!(!reply.complete && !reply.word_stats_complete);
    assert_eq!(reply.visible_counts.records, 0);
    assert_eq!(reply.term_df["elm"], 0);
}

#[test]
fn a_table_deadline_preserves_the_finished_word_statistics() {
    let mut v = timed_vault();
    record(&mut v, "one", "oak");
    // Advance the cut one clock look at a time until the word read finishes.
    for ms in 2..=32 {
        let mut input = at(home(), &terms(&["oak"]));
        input.deadline_ms = Some(ms);
        let reply: StatsReply = decode(&done(v.owner_frame(STATS, input, home()), &STATS).0);
        if reply.word_stats_complete {
            assert!(reply.deadline_hit && !reply.complete);
            assert_eq!(reply.term_df["oak"], 1);
            assert_eq!(reply.visible_counts.records, 0);
            return;
        }
    }
    panic!("the word read did not finish");
}

#[test]
fn even_with_run_capture_the_verb_writes_nothing_now_or_later() {
    let mut v = opened();
    capture_runs(&mut v);
    record(&mut v, "one", "oak");
    let (_, receipt) = done(v.call_at(None, STATS, &terms(&["oak"]), home()), &STATS);
    assert!(receipt.changed.is_empty());
    v.ticks(4);
    assert!(
        !v.rows_and_reopen()
            .iter()
            .any(|(key, _)| key.table == kinds::TABLE_RUN)
    );
}
