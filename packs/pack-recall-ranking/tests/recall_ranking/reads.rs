//! The doors of the body's reads: the status gate of a claim, the ceilings of a read, the reader's budget, the reads by
//! a row's two clocks.

use crate::set_up::*;
use core_gate::core_body::part_a::memory::{
    self, DocumentAt, DocumentEditForm, DocumentEdited, DocumentSeen, PutEntityInput,
};
use core_gate::types::CallAnswer;
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_pack_api::base::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::document::{DocumentId, OpId, Version};
use core_pack_api::rows::memory::{EntityId, Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Window, level};
use core_pack_api::rows::store::{Row, RowKey, View};
use pack_recall_ranking::forms::{
    AskArgs, Clock, Cut, CutWhy, Mark, Read, Reply, Signal, Step, TimeWindow,
};
use pack_recall_ranking::keys;
use proofs_host::linking_pack::{link, node};
use proofs_host::{Build, Vault, decode, done};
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

/// A task's brief is an indexed entity document, separate from its label.
fn task() -> (Vault, RowKey, EntityId) {
    let build = Build::default()
        .with_pack(pack_recall_ranking::declaration(), pack_recall_ranking::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_recall_ranking::declaration());
    vault.install(&pack_tasks::declaration());
    let task = PutEntityInput {
        kind: pack_tasks::kinds::TASK,
        origin: b"survey".to_vec(),
        label: "Survey".into(),
        fields: Default::default(),
        level: level::PRIVATE,
        written_from: Vec::new(),
    };
    let key: RowKey = vault.owner_at(memory::PUT_ENTITY, &task, home());
    let entity = EntityId(Id::from_stored(&key.key).unwrap());
    (vault, key, entity)
}

fn brief(text: &str) -> (Vault, RowKey, EntityId, OpId) {
    let (mut vault, key, entity) = task();
    let edit = replace_brief(&mut vault, entity, Version::default(), text);
    (vault, key, entity, edit.pin.unwrap())
}

fn replace_brief(vault: &mut Vault, entity: EntityId, at: Version, text: &str) -> DocumentEdited {
    let change =
        DocumentEditForm::replace(entity, text.into(), Some(at), Source::UserStated, vec![]);
    vault.owner_at(memory::EDIT_DOCUMENT, &change, home())
}

fn read_brief(vault: &mut Vault, entity: EntityId, pin: Option<OpId>) -> DocumentSeen {
    let args = DocumentAt {
        document: DocumentId::head(entity),
        at: pin.map(|p| Version::of([p])),
    };
    let read: Option<DocumentSeen> = vault.owner(memory::READ_DOCUMENT_AT, &args, home());
    read.expect("the cited text is still readable")
}

#[test]
fn doc_heads_search_only_an_edited_empty_document_has_a_head() {
    let (mut vault, key, entity) = task();
    let query = light("survey");
    let before = ask(&mut vault, &query);
    assert_eq!(served(&before), [&key]);
    assert_eq!(before.document_versions, None);

    let first = replace_brief(&mut vault, entity, Version::default(), "draft");
    let cleared = replace_brief(&mut vault, entity, first.version.unwrap(), "");
    let pin = cleared.pin.unwrap();
    let after = ask(&mut vault, &query);
    assert_eq!(after.rows[0].text, "Survey");
    assert_eq!(after.document_pin_of(&key), Some(pin));
    let whole = Step::Expand {
        reference: format!("doc-text:{}", entity.0.to_hex()),
    };
    let opened = step(&mut vault, None, whole);
    assert_eq!(opened.rows[0].text, "");
    assert_eq!(opened.document_pin_of(&key), Some(pin));
}

#[test]
fn doc_heads_search_sequential_edits_advance_head_and_preserve_historical_pin() {
    let (mut vault, key, entity, birth) = brief("willow before");
    let created = vault.host().gate().store_snapshot().get(&key).unwrap().version();
    let middle = replace_brief(&mut vault, entity, Version::of([birth]), "willow middle");
    let middle = middle.pin.unwrap();

    // Only the record matches both words on page one. The next page must read the edited brief.
    let record = derived(&mut vault, "digest", "willow digest", &key);
    let page = AskArgs {
        rows: Some(1),
        ..light("willow digest")
    };
    let first = step(&mut vault, None, Step::Search(page));
    assert_eq!(served(&first), [&record]);
    assert_eq!(first.document_versions, None);
    let latest = replace_brief(&mut vault, entity, Version::of([middle]), "willow latest");
    let latest = latest.pin.unwrap();
    let current = Version::of([latest]);
    let check = |reply: &Reply| {
        let row = reply.rows.iter().find(|row| row.key == key).unwrap();
        assert_eq!(row.version, created);
        assert_eq!(reply.document_version_of(&key), Some(&current));
        assert_eq!(reply.document_pin_of(&key), Some(latest));
        assert_eq!(reply.document_versions.as_ref().unwrap().len(), reply.rows.len());
        assert_eq!(reply.document_version_of(&record), None);
    };
    check(&ask(&mut vault, &light("willow")));
    let search = step(&mut vault, None, Step::Search(light("willow")));
    check(&search);
    let next = step(&mut vault, first.handle.clone(), Step::Continue);
    check(&next);
    assert_eq!(next.rows[0].text, "Survey\nwillow latest");
    check(&step(&mut vault, first.handle.clone(), Step::Widen));
    let drill = Step::Drill { row: record.clone() };
    check(&step(&mut vault, first.handle, drill));
    check(&step(&mut vault, next.handle, expand(&key)));
    let whole = Step::Expand {
        reference: format!("doc-text:{}", entity.0.to_hex()),
    };
    let opened = step(&mut vault, None, whole);
    check(&opened);
    assert_eq!(opened.rows[0].text, "willow latest");

    for (at, pin, text) in [
        (None, latest, "willow latest"),
        (Some(birth), birth, "willow before"),
        (Some(middle), middle, "willow middle"),
    ] {
        let read = read_brief(&mut vault, entity, at);
        assert_eq!(read.version, Version::of([pin]));
        assert_eq!(read.text, text);
    }
}

#[test]
fn doc_heads_search_concurrent_edits_expose_multi_head_frontier_without_single_pin() {
    let (mut vault, key, entity, birth) = brief("willow");
    let base = Version::of([birth]);
    let mut append =
        DocumentEditForm::splice(entity, 6, 0, " south".into(), Source::UserStated, vec![]);
    append.at = Some(base.clone());
    let left: DocumentEdited = vault.owner_at(memory::EDIT_DOCUMENT, &append, home());
    let left = left.pin.unwrap();
    // Replace at the same birth pin, not at the head the append left behind.
    let merged = replace_brief(&mut vault, entity, base, "north willow");
    let heads = merged.version.unwrap().heads;
    let right = heads.into_iter().find(|head| *head != left).unwrap();
    assert_eq!(read_brief(&mut vault, entity, Some(right)).text, "north willow");
    let reply = ask(&mut vault, &light("willow"));
    let version = reply.document_version_of(&key).unwrap();
    assert_eq!(version, &Version::of([left, right]));
    assert_eq!(reply.document_pin_of(&key), None);
    assert_eq!(reply.rows[0].text, "Survey\nnorth willow south");
    assert_eq!(read_brief(&mut vault, entity, None).text, "north willow south");
}

#[test]
fn doc_heads_search_dependent_summary_tracks_current_changed_and_inaccessible_sources() {
    let (mut vault, key, entity, birth) = brief("willow nesting");
    let cited = Version::of([birth]);
    let review = |reply: &Reply| reply.document_version_of(&key) != Some(&cited);
    let query = light("willow");
    assert!(!review(&ask(&mut vault, &query)));
    let changed = replace_brief(&mut vault, entity, cited.clone(), "willow hatchlings");
    let latest = changed.pin.unwrap();
    let visible = ask(&mut vault, &query);
    assert_eq!(visible.document_pin_of(&key), Some(latest));
    assert!(review(&visible));

    let reader = vault.let_in("Reader", Some(elsewhere()));
    let answer = ask_answer(&mut vault, Some(reader.key), &query, elsewhere());
    let (bytes, _) = done(answer, &pack_recall_ranking::verbs::ASK);
    let hidden: Reply = decode(&bytes);
    assert!(hidden.rows.iter().all(|row| row.key != key));
    assert_eq!(hidden.document_version_of(&key), None);
    assert!(review(&hidden));
    for secret in [
        b"hatchlings".as_slice(),
        &birth.0.to_stored(),
        &latest.0.to_stored(),
    ] {
        assert!(!bytes.windows(secret.len()).any(|part| part == secret));
    }
}

/// A reader stopping at vectors can still read mixed hits. Only the aligned versions follow.
#[test]
fn doc_heads_search_reply_tail_wire_compat() {
    use forms_recall_ranking::{Empty, PlanRan, ReadMade, Served, ServedAs, StoredVector, Why};

    type Before = (
        Mark,
        Vec<Why>,
        String,
        Vec<Served>,
        Vec<Cut>,
        u32,
        Option<Empty>,
        Vec<ReadMade>,
        Option<Id>,
        Option<String>,
        Option<Vec<u8>>,
        Option<ServedAs>,
        Option<PlanRan>,
        Option<Id>,
        Option<Vec<Option<RowKey>>>,
        Option<Vec<Option<StoredVector>>>,
    );
    let (mut vault, key, _, pin) = brief("willow");
    let record = derived(&mut vault, "digest", "willow digest", &key);
    let query = AskArgs {
        include_vectors: Some(true),
        ..light("willow digest")
    };
    let answer = ask_answer(&mut vault, None, &query, home());
    let (bytes, _) = done(answer, &pack_recall_ranking::verbs::ASK);
    let ((_, _, _, rows, .., vectors), tail) = postcard::take_from_bytes::<Before>(&bytes).unwrap();
    let keys: Vec<_> = rows.iter().map(|row| &row.key).collect();
    assert_eq!(keys, [&record, &key]);
    assert_eq!(vectors, Some(vec![None, None]));
    let expected = Some(vec![None, Some(Version::of([pin]))]);
    assert_eq!(tail, postcard::to_allocvec(&expected).unwrap());
    assert_eq!(decode::<Reply>(&bytes).document_versions, expected);
}
