//! The doors of the body's reads: the status gate of a claim, the ceilings of a read, the reader's budget, the reads by
//! a row's two clocks.

use crate::set_up::*;
use core_gate::types::CallAnswer;
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Moment, Window};
use core_pack_api::rows::store::{Row, RowKey};
use pack_recall_ranking::forms::{
    AskArgs, Clock, Cut, CutWhy, Mark, Read, Reply, Signal, Step, TimeWindow,
};
use pack_recall_ranking::keys;
use proofs_host::decode;
use proofs_host::linking_pack::{link, node};
use std::collections::BTreeMap;

/// The start of 2019 and of 2020, and a day of December 2026, in milliseconds since the epoch.
const Y2019: u64 = 1_546_300_800_000;
const Y2020: u64 = 1_577_836_800_000;
const TODAY: u64 = 1_797_984_000_000;
const DAY: u64 = 86_400_000;

fn served(reply: &Reply) -> Vec<&RowKey> {
    reply.rows.iter().map(|row| &row.key).collect()
}

/// A claim written today that holds for 2019 is found by a window on 2019 by the time it holds (`Occurred`, and
/// `Either`), not by its write (`Learned`, and `Both`, which its write must meet too); `Both` finds it in a window from
/// 2019 to today. It is served with both its times, and that its time is over does not sink it. A claim beside it that
/// names no time is found by its write alone and carries no other time.
#[test]
fn a_claim_written_today_that_holds_for_2019_is_found_by_the_time_it_holds_and_carries_both_its_times()
 {
    let mut vault = opened();
    vault.machine.at(TODAY);
    let subject = person(&mut vault, "member-a");
    let year = Window {
        from: Some(Moment(Y2019)),
        until: Some(Moment(Y2020)),
    };
    let held = claim_that_holds(
        &mut vault,
        subject,
        "identity.home",
        "a flat by the weir",
        "c4",
        year,
    );
    let undated = claim(
        &mut vault,
        subject,
        "preference.drink",
        "earl grey tea",
        "c5",
    );
    let mut asked = |until_ms, clock| {
        let window = TimeWindow {
            from_ms: Some(Y2019),
            until_ms: Some(until_ms),
            clock,
        };
        ask(
            &mut vault,
            &AskArgs {
                window: Some(window),
                kinds: vec![KIND_CLAIM],
                ..light("")
            },
        )
    };
    for clock in [Clock::Occurred, Clock::Either] {
        let reply = asked(Y2020, clock);
        assert_eq!(
            served(&reply),
            vec![&held],
            "{clock:?} finds the claim that holds for 2019, and it alone"
        );
        let row = &reply.rows[0];
        assert_eq!(row.occurred, Some(Moment(Y2019)), "{clock:?}: when it held");
        assert!(
            (TODAY..TODAY + DAY).contains(&row.learned.0),
            "{clock:?}: written today, {:?}",
            row.learned
        );
        assert!(
            row.score > 0.0,
            "{clock:?}: its time is over, as the question asked: {}",
            row.score
        );
        assert_eq!(reply.mark, Mark::Full, "{clock:?}: {:?}", reply.why);
    }
    for clock in [Clock::Learned, Clock::Both] {
        let reply = asked(Y2020, clock);
        assert!(
            reply.rows.is_empty(),
            "{clock:?}: nothing was written in 2019, {:?}",
            reply.rows
        );
    }
    let to_today = asked(TODAY + DAY, Clock::Both);
    assert_eq!(
        served(&to_today),
        vec![&held],
        "both its clocks meet a window from 2019 to today"
    );
    let written = asked(TODAY + DAY, Clock::Learned);
    let row = written
        .rows
        .iter()
        .find(|row| row.key == undated)
        .expect("found by its write");
    assert_eq!(
        row.occurred, None,
        "a claim that names no time carries none"
    );
}

/// A turn put today that occurred in 2019 is found by a window on 2019 by the moment it occurred (`Occurred`, and
/// `Either`), not by its write (`Learned`, and `Both`, which its write must meet too); `Both` finds it in a window from
/// 2019 to today. It is served with both its times, the moment it was put with and the one the vault wrote it at. A
/// turn put with no moment is found by its write alone, and carries the time of it and no other.
#[test]
fn a_turn_put_today_that_occurred_in_2019_is_found_by_when_it_occurred_and_carries_both_its_times()
{
    let mut vault = opened();
    vault.machine.at(TODAY);
    let at = Moment(Y2019 + 100 * DAY);
    let dated = record_that_occurred(&mut vault, "t1", "the ferry was late again", at);
    let undated = record(&mut vault, "t2", "the kettle is on");
    let stored: BTreeMap<RowKey, Row> = vault.stored_rows().into_iter().collect();
    vault.reopen();
    let written = |key: &RowKey| stored[key].stamp.when;
    assert!(
        (TODAY..TODAY + DAY).contains(&written(&dated).0),
        "written today"
    );
    let mut asked = |until_ms, clock| {
        let window = TimeWindow {
            from_ms: Some(Y2019),
            until_ms: Some(until_ms),
            clock,
        };
        ask(
            &mut vault,
            &AskArgs {
                window: Some(window),
                kinds: vec![KIND_RECORD],
                rows: Some(10),
                ..light("")
            },
        )
    };
    for clock in [Clock::Occurred, Clock::Either] {
        let reply = asked(Y2020, clock);
        assert_eq!(served(&reply), vec![&dated], "{clock:?}");
        let row = &reply.rows[0];
        assert_eq!((row.occurred, row.learned), (Some(at), written(&dated)));
        assert_eq!(reply.mark, Mark::Full, "{clock:?}: {:?}", reply.why);
    }
    for clock in [Clock::Learned, Clock::Both] {
        let reply = asked(Y2020, clock);
        assert!(
            reply.rows.is_empty(),
            "{clock:?}: nothing was written in 2019, {:?}",
            reply.rows
        );
    }
    assert_eq!(served(&asked(TODAY + DAY, Clock::Both)), vec![&dated]);
    let by_write = asked(TODAY + DAY, Clock::Learned);
    let times = by_write.rows.iter();
    let times = times.map(|row| (&row.key, (row.occurred, row.learned)));
    assert_eq!(
        times.collect::<BTreeMap<_, _>>(),
        BTreeMap::from([
            (&dated, (Some(at), written(&dated))),
            (&undated, (None, written(&undated))),
        ])
    );
}

/// A conversation is served as it went by a window on when it occurred, in whatever order its turns were put: here in
/// two, neither its own. It has more turns than a list of the ask holds, and still the first reply is its beginning and
/// each Continue goes on from there. Two turns of one moment stand as the vault learned them.
#[test]
fn a_conversation_replayed_out_of_order_is_served_in_the_order_it_occurred() {
    for replay in [[8, 3, 5, 0, 7, 1, 6, 2, 4], [4, 7, 2, 8, 0, 6, 1, 5, 3_u64]] {
        let mut vault = opened();
        vault.machine.at(TODAY);
        vault.put_setting(keys::FUSION_LIST_DEPTH, Value::Int(4));
        let mut turns: Vec<(Moment, usize, RowKey)> = Vec::new();
        for (put, n) in replay.into_iter().enumerate() {
            let at = Moment(Y2019 + n.min(7) * DAY);
            let (origin, text) = (format!("t{n}"), format!("the word of turn {n}"));
            let turn = record_that_occurred(&mut vault, &origin, &text, at);
            turns.push((at, put, turn));
        }
        turns.sort();
        let window = TimeWindow {
            from_ms: Some(Y2019),
            until_ms: Some(Y2020),
            clock: Clock::Occurred,
        };
        let asked = AskArgs {
            window: Some(window),
            rows: Some(4),
            ..light("")
        };
        let mut reply = step(&mut vault, None, Step::Search(asked));
        for four in turns.chunks(4) {
            let in_order: Vec<&RowKey> = four.iter().map(|(.., turn)| turn).collect();
            assert_eq!(served(&reply), in_order, "put in the order {replay:?}");
            reply = step(&mut vault, reply.handle, Step::Continue);
        }
    }
}

/// At max effort both clocks of a row must lie near now: an ask that names nothing is answered with the turn that
/// occurred yesterday, not with those written beside it, which occurred long ago or say no moment.
#[test]
fn at_max_effort_the_records_nearest_now_are_those_that_occurred_near_it() {
    let mut vault = opened();
    vault.machine.at(TODAY);
    let yesterday = Moment(TODAY - DAY);
    let near = record_that_occurred(&mut vault, "n1", "the lock was mended", yesterday);
    record_that_occurred(&mut vault, "n2", "the ferry was late", Moment(Y2019));
    record(&mut vault, "n3", "the kettle is on");
    let asked = AskArgs {
        effort: Some("max".into()),
        kinds: vec![KIND_RECORD],
        rows: Some(10),
        ..AskArgs::default()
    };
    assert_eq!(served(&ask(&mut vault, &asked)), vec![&near]);
}

/// A light ask with every read made is `full`. Its anchor of now is one of those reads: in the room the matches leave,
/// the rows nearest now follow them, not matched, the last written first (two of one second too), and a claim that still
/// holds though it was written long ago; a row of long ago is not among them, nor one of a world no match stands in,
/// wherever the ask is made from. A question nothing matches is an empty list with its reason; an ask that names no
/// question is answered with the rows nearest now of every world.
#[test]
fn a_light_ask_with_every_read_made_is_full_and_the_rows_nearest_now_follow_its_matches() {
    let mut vault = opened();
    vault.machine.at(TODAY - 30 * DAY);
    record(&mut vault, "r20", "the old mill");
    let subject = person(&mut vault, "member-a");
    let since_2019 = Window {
        from: Some(Moment(Y2019)),
        until: None,
    };
    let holds = claim_that_holds(
        &mut vault,
        subject,
        "identity.home",
        "a flat by the weir",
        "c6",
        since_2019,
    );
    vault.machine.at(TODAY);
    let matched = record(&mut vault, "r21", "a heron by the river");
    vault.tick_after(60_000);
    let keeper = RowKey::by_id(TABLE_ENTITY, person(&mut vault, "lock-keeper"));
    vault.tick_after(400);
    let ferry = record(&mut vault, "r22", "the ferry leaves at nine");
    vault.tick_after(400);
    let lamp = record_at(&mut vault, "r23", "the lamp is lit", elsewhere());

    let reply = ask(&mut vault, &light("heron"));
    assert_eq!(
        (reply.mark, reply.why.as_slice()),
        (Mark::Full, [].as_slice())
    );
    assert_eq!(
        reply.reads.iter().map(|made| made.read).collect::<Vec<_>>(),
        vec![Read::Words, Read::Time]
    );
    assert_eq!(served(&reply), vec![&matched, &ferry, &keeper, &holds]);
    let matches = reply.rows.iter().flat_map(|row| &row.parts);
    let matches = matches.filter(|part| part.signal == Signal::Matched);
    assert_eq!(
        matches.map(|part| part.value).collect::<Vec<_>>(),
        vec![1.0, 0.0, 0.0, 0.0]
    );
    let two = ask(
        &mut vault,
        &AskArgs {
            rows: Some(2),
            ..light("heron")
        },
    );
    assert_eq!(
        served(&two),
        vec![&matched, &ferry],
        "they take the room the matches leave, and no more"
    );
    let from_elsewhere = ask_answer(&mut vault, None, &light("heron"), elsewhere());
    let CallAnswer::Done { output, .. } = from_elsewhere else {
        panic!("the ask was not answered: {from_elsewhere:?}")
    };
    assert_eq!(served(&decode::<Reply>(&output)), served(&reply));
    let unnamed = ask(&mut vault, &light(""));
    assert_eq!(
        served(&unnamed),
        vec![&lamp, &ferry, &keeper, &matched, &holds]
    );
    let none = ask(&mut vault, &light("zebra"));
    assert_eq!(
        (none.mark, none.rows.len()),
        (Mark::Full, 0),
        "{:?}",
        none.rows
    );
    assert_eq!(
        none.empty.expect("an empty list says why").reason,
        "no_data"
    );
}

/// The rows nearest now stand below the rows linked to a match as below the match itself, and score no higher than one
/// written long ago: a caller who sorts by the score keeps the order.
#[test]
fn the_rows_nearest_now_stand_and_score_below_the_rows_linked_to_a_match() {
    let mut vault = opened_with_links();
    vault.machine.at(TODAY - 30 * DAY);
    let mill = node(&mut vault, "n2", "the old mill", home());
    vault.machine.at(TODAY);
    let heron = node(&mut vault, "n1", "a heron by the weir", home());
    link(&mut vault, &heron, &mill, home());
    let ferry = record(&mut vault, "r24", "the ferry leaves at nine");
    let medium = AskArgs {
        effort: Some("medium".into()),
        ..light("heron")
    };
    let reply = ask(&mut vault, &medium);
    assert_eq!(served(&reply), vec![&heron, &mill, &ferry]);
    let scores: Vec<f32> = reply.rows.iter().map(|row| row.score).collect();
    assert!(scores.is_sorted_by(|a, b| a >= b), "{scores:?}");
}

/// A claim the vault replaced or withdrew is never served, by the word read or by the read by time: it goes to `cut`
/// with its reason. The claim that replaced it is served.
#[test]
fn a_withdrawn_or_replaced_claim_is_never_served_and_the_claim_that_replaced_it_is() {
    let mut vault = opened();
    let subject = person(&mut vault, "member-a");
    let old = claim(&mut vault, subject, "preference.drink", "earl grey tea", "c1");
    let newer = supersede(&mut vault, subject, &old, "preference.drink", "earl grey tea with milk", "c2");
    let gone = claim(&mut vault, subject, "preference.snack", "tea cakes", "c3");
    withdraw(&mut vault, &gone);
    let expected_cut = vec![Cut { key: old.clone(), why: CutWhy::Replaced }, Cut { key: gone.clone(), why: CutWhy::Withdrawn }];
    let sorted = |mut cut: Vec<Cut>| {
        cut.sort_by(|a, b| a.key.cmp(&b.key));
        cut
    };
    let by_words = ask(&mut vault, &AskArgs { kinds: vec![KIND_CLAIM], ..light("tea") });
    assert_eq!(served(&by_words), vec![&newer], "only the claim the vault believes: {:?}", by_words.rows);
    assert_eq!(sorted(by_words.cut), sorted(expected_cut.clone()), "the two others are cut with their reasons");
    let window = TimeWindow { from_ms: None, until_ms: None, clock: Clock::Learned };
    let by_time = ask(&mut vault, &AskArgs { window: Some(window), kinds: vec![KIND_CLAIM], ..light("") });
    assert_eq!(served(&by_time), vec![&newer], "the read by time keeps them out too: {:?}", by_time.rows);
    assert_eq!(sorted(by_time.cut), sorted(expected_cut));
}
