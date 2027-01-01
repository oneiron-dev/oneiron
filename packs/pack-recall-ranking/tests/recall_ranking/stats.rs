//! Corpus telemetry through the Gate. Compare the actual bytes across a change in hidden rows.

use crate::memory::record_input;
use crate::set_up::*;
use core_gate::core_body::part_a::memory::PUT_RECORD;
use core_pack_api::Audience;
use core_pack_api::base::Id;
use core_pack_api::decls::grant::{EndChoice, GrantKind, Holder, powers};
use core_pack_api::rows::memory::{TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::{Axis, Moment, Place, level};
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{StatsArgs, StatsReply, TableCounts};
use pack_recall_ranking::{kinds, verbs::STATS, words};
use proofs_host::linking_pack::{held_node, link, node};
use proofs_host::{LetIn, Reach, Vault, decode, done, openings::at, refused};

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
fn tables_select_documents_without_changing_visibility_counts() {
    let mut v = opened_with_links();
    node(&mut v, "tree", "red elm", home());
    record(&mut v, "r", "red oak");
    let defaults = stats(&mut v, &serde_json::from_str("{}").unwrap());
    assert_eq!(defaults.word_documents, 2);
    assert!(defaults.term_df.is_empty() && defaults.complete);
    for (tables, docs, elm) in [
        (vec![TABLE_RECORD], 1, 0),
        (vec![TABLE_ENTITY, TABLE_RECORD, TABLE_RECORD], 2, 1),
    ] {
        let reply = stats(
            &mut v,
            &StatsArgs {
                tables,
                ..terms(&["elm", "oak", "red"])
            },
        );
        assert_eq!(reply.visible_counts.entities, 1);
        assert_eq!(reply.word_documents, docs);
        assert_eq!(reply.mean_length_milli, 2000);
        assert_eq!(reply.term_df["elm"], elm);
        assert_eq!(reply.term_df["oak"], 1);
        assert_eq!(reply.term_df["red"], docs);
    }
}

#[test]
fn term_frequency_counts_documents_and_preserves_requested_spellings() {
    let mut v = opened();
    let first = record(&mut v, "tree", "oak");
    let reply = stats(&mut v, &terms(&["oak", " OAK ", "oak", " "]));
    assert!(reply.complete);
    assert_eq!(
        reply.term_df,
        [("oak".into(), 1), (" OAK ".into(), 1), (" ".into(), 0)].into()
    );
    derived(&mut v, "next", "oak oak", &first);
    let reply = stats(&mut v, &terms(&["oak"]));
    assert_eq!((reply.term_df["oak"], reply.mean_length_milli), (2, 1500));
    record(&mut v, "one", "red");
    record(&mut v, "both", "oak and red");
    let reply = stats(&mut v, &terms(&["red oak"]));
    assert_eq!(reply.term_df["red oak"], 1);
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
fn place_union_scopes_words_and_counts_before_the_cap() {
    let mut v = opened();
    record(&mut v, "here", "elm");
    record_at(&mut v, "away", "elm cedar", elsewhere());
    for (places, expected, mean, cedar) in [
        (vec![home()], 1, 1000, 0),
        (vec![home(), elsewhere()], 2, 1500, 1),
    ] {
        let args = StatsArgs {
            places,
            count_cap: Some(expected + 1),
            ..terms(&["cedar", "elm"])
        };
        let reply = stats(&mut v, &args);
        assert_eq!(reply.visible_counts.records, expected);
        assert_eq!(reply.word_documents, u64::from(expected));
        assert_eq!(reply.mean_length_milli, mean);
        assert_eq!(reply.term_df["cedar"], cedar);
        assert_eq!(reply.term_df["elm"], u64::from(expected));
        assert!(reply.complete);
    }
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
fn held_sealed_and_source_restricted_notes_leave_no_posting() {
    let mut v = opened();
    let reader = v.let_in("reader", Some(home()));
    let keeper = v.let_in("keeper", Some(home()));
    let query = terms(&["poppy", "oak", "acorn"]);
    let clean = as_reader(&mut v, reader, &query);
    let note = record(&mut v, "private", "poppy");
    let visible: StatsReply = decode(&as_reader(&mut v, reader, &query));
    assert_eq!(visible.term_df["poppy"], 1);
    v.hold_rows(&[note], Readers::named([keeper.person.0]));
    assert_eq!(as_reader(&mut v, reader, &query), clean);
    let mut sealed = record_input("sealed", "oak");
    sealed.level = level::SEALED;
    let _: RowKey = v.owner_at(PUT_RECORD, &sealed, home());
    assert_eq!(as_reader(&mut v, reader, &query), clean);
    let source = record_at(&mut v, "source", "oak", elsewhere());
    derived(&mut v, "summary", "acorn", &source);
    assert_eq!(stats(&mut v, &query).term_df["acorn"], 1);
    assert_eq!(as_reader(&mut v, reader, &query), clean);
}

#[test]
fn stats_requires_both_verb_and_current_read_sight() {
    let mut v = opened();
    let reader = v.let_in("reader", None);
    let holder = Holder::person(reader.person);
    let read = v.grant(holder, None, &[powers::READ], Reach::At(home()));
    let args = terms(&["elm"]);
    let denied = |v: &mut Vault| {
        let answer = v.call_at(Some(reader), STATS, &args, home());
        assert_eq!(refused(answer).word.as_str(), "grant.missing_power");
    };
    denied(&mut v);
    v.give(holder, None, &[STATS], Reach::At(home()));
    record(&mut v, "one", "elm");
    let allowed: StatsReply = decode(&as_reader(&mut v, reader, &args));
    assert_eq!(allowed.word_documents, 1);
    v.take_back(read);
    denied(&mut v);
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
fn zero_exact_and_overflow_caps_apply_per_table_without_truncating_df() {
    let mut v = opened_with_links();
    record(&mut v, "a", "elm");
    let capped = |v: &mut Vault, cap, records, entities, docs| {
        let args = StatsArgs {
            count_cap: Some(cap),
            ..terms(&["elm"])
        };
        let r = stats(v, &args);
        assert_eq!(
            (r.visible_counts.records, r.visible_counts.entities),
            (records, entities)
        );
        assert!(r.visible_counts.capped && !r.complete);
        assert!(r.word_stats_complete && !r.deadline_hit);
        assert_eq!((r.word_documents, r.term_df["elm"]), (docs, docs));
    };
    capped(&mut v, 0, 0, 0, 1);
    capped(&mut v, 1, 1, 0, 1);
    node(&mut v, "a", "elm", home());
    for id in ["b", "c"] {
        record(&mut v, id, "elm");
        node(&mut v, id, "elm", home());
    }
    capped(&mut v, 2, 2, 2, 6);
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

#[test]
fn limits_count_repetitions_and_utf8_bytes_before_deduplication() {
    let mut v = opened();
    let args = StatsArgs {
        terms: vec!["x".into(); 64],
        tables: vec![TABLE_RECORD; 16],
        places: vec![home(); 32],
        count_cap: None,
    };
    let r = stats(&mut v, &args);
    assert!(r.complete && r.term_df.len() == 1);
    let wide = terms(&[&"é".repeat(128)]);
    assert!(stats(&mut v, &wide).term_df.contains_key(&wide.terms[0]));
    let mut words = args.clone();
    words.terms.push("x".into());
    let mut tables = args.clone();
    tables.tables.push(TABLE_CLAIM);
    let mut places = args;
    places.places.push(home());
    let mut bytes = wide;
    bytes.terms[0].push('x');
    for args in [words, tables, places, bytes] {
        let answer = v.call_at(None, STATS, &args, home());
        assert_eq!(refused(answer).word, words::INPUT_REFUSED);
    }
    let mut input = at(home(), &StatsArgs::default());
    input.args.resize(64 * 1024 + 1, 0);
    assert_eq!(
        refused(v.owner_frame(STATS, input, home())).word,
        words::INPUT_REFUSED
    );
}

#[test]
fn a_deadline_distinguishes_unstarted_and_finished_word_statistics() {
    let mut v = timed_vault();
    record(&mut v, "one", "elm");
    for ms in 1..=32 {
        let mut frame = at(home(), &terms(&["elm"]));
        frame.deadline_ms = Some(ms);
        let (bytes, receipt) = done(v.owner_frame(STATS, frame, home()), &STATS);
        let r: StatsReply = decode(&bytes);
        assert!(receipt.partial && r.deadline_hit && !r.complete);
        assert_eq!(r.visible_counts.records, 0);
        if ms == 1 {
            assert!(!r.word_stats_complete);
            assert_eq!(r.term_df["elm"], 0);
        } else if r.word_stats_complete {
            assert_eq!(r.term_df["elm"], 1);
            return;
        } else {
            assert!(r.term_df["elm"] <= 1);
        }
    }
    panic!("word statistics never completed");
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
