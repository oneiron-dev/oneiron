use crate::set_up::*;
use core_gate::core_body::part_a::memory::{
    self, DocumentAt, DocumentEditForm, DocumentEdited, DocumentSeen,
};
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_pack_api::base::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::document::{DocumentId, OpId, Version};
use core_pack_api::rows::memory::{EntityId, Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Window};
use core_pack_api::rows::store::{Row, RowKey, View};
use pack_recall_ranking::forms::{
    AskArgs, Clock, Mark, Read, Reply, Served, ServedText, Signal, Step, TimeWindow,
};
use pack_recall_ranking::keys;
use proofs_host::{Vault, decode, done};
use std::collections::BTreeMap;

const Y2019: u64 = 1_546_300_800_000;
const Y2020: u64 = 1_577_836_800_000;

fn check_clocks(
    v: &mut Vault,
    args: AskArgs,
    dated: &RowKey,
    at: Moment,
    check: impl Fn(&Served),
) -> Reply {
    let mut read = |until_ms, clock| {
        let window = TimeWindow {
            from_ms: Some(Y2019),
            until_ms: Some(until_ms),
            clock,
        };
        ask(
            v,
            &AskArgs {
                window: Some(window),
                ..args.clone()
            },
        )
    };
    for clock in [Clock::Occurred, Clock::Either] {
        let reply = read(Y2020, clock);
        assert_eq!(served(&reply), [dated], "{clock:?}");
        let row = &reply.rows[0];
        assert_eq!(row.occurred, Some(at));
        assert!((TODAY..TODAY + DAY).contains(&row.learned.0));
        check(row);
        assert_eq!(reply.mark, Mark::Full, "{clock:?}: {:?}", reply.why);
    }
    for clock in [Clock::Learned, Clock::Both] {
        assert!(read(Y2020, clock).rows.is_empty(), "{clock:?}");
    }
    assert_eq!(served(&read(TODAY + DAY, Clock::Both)), [dated]);
    read(TODAY + DAY, Clock::Learned)
}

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

    let args = AskArgs {
        kinds: vec![KIND_CLAIM],
        ..light("")
    };
    let by_write = check_clocks(&mut vault, args, &held, Moment(Y2019), |row| {
        assert!(row.score > 0.0)
    });
    assert_eq!(
        by_write
            .rows
            .iter()
            .find(|row| row.key == undated)
            .unwrap()
            .occurred,
        None
    );
}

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

    let args = AskArgs {
        kinds: vec![KIND_RECORD],
        rows: Some(10),
        ..light("")
    };
    let by_write = check_clocks(&mut vault, args, &dated, at, |row| {
        assert_eq!(row.learned, written(&dated))
    });
    let times = by_write
        .rows
        .iter()
        .map(|r| (&r.key, (r.occurred, r.learned)));
    assert_eq!(
        times.collect::<BTreeMap<_, _>>(),
        BTreeMap::from([
            (&dated, (Some(at), written(&dated))),
            (&undated, (None, written(&undated)))
        ])
    );
}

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

    assert_eq!(reply.mark, Mark::Full);
    assert!(reply.why.is_empty());
    let reads = reply.reads.iter().map(|r| r.read);
    assert!(reads.eq([Read::Words, Read::Time]));
    assert_eq!(served(&reply), [&matched, &ferry, &keeper, &holds]);
    let parts = reply.rows.iter().flat_map(|row| &row.parts);
    let scores = parts
        .filter(|part| part.signal == Signal::Matched)
        .map(|p| p.value);
    assert!(scores.eq([1.0, 0.0, 0.0, 0.0]));
    let two = AskArgs {
        rows: Some(2),
        ..light("heron")
    };
    assert_eq!(served(&ask(&mut vault, &two)), [&matched, &ferry]);

    let away: Reply = vault.owner_at(
        pack_recall_ranking::verbs::ASK,
        &light("heron"),
        elsewhere(),
    );
    assert_eq!(served(&away), served(&reply));
    let unnamed = ask(&mut vault, &light(""));
    assert_eq!(served(&unnamed), [&lamp, &ferry, &keeper, &matched, &holds]);
    let none = ask(&mut vault, &light("zebra"));
    assert_eq!((none.mark, none.rows.len()), (Mark::Full, 0));
    assert_eq!(none.empty.unwrap().reason, "no_data");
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
fn an_entity_includes_its_document_and_a_passage_expands_whole() {
    let filler = " Water stood in the lower field and nothing was sown there.".repeat(40);
    let long = format!("{filler} We found the verdigris lantern.{filler}");
    let (mut vault, key, _, pin) = brief(&long);
    let reply = ask(&mut vault, &light("verdigris lantern"));
    assert_eq!(served(&reply), [&key]);
    assert!(reply.rows[0].text.contains("verdigris lantern"));
    let ServedText::Passage { whole } = &reply.served_as.unwrap().texts[0] else {
        panic!("expected a passage")
    };
    let expanded = step(
        &mut vault,
        None,
        Step::Expand {
            reference: whole.clone(),
        },
    );
    assert_eq!(served(&expanded), [&key]);
    assert_eq!(expanded.document_pin_of(&key), Some(pin));
    assert_eq!(expanded.rows[0].text, format!("Survey\n{long}"));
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
    let created = vault
        .host()
        .gate()
        .store_snapshot()
        .get(&key)
        .unwrap()
        .version();
    let middle = replace_brief(&mut vault, entity, Version::of([birth]), "willow middle");
    let middle = middle.pin.unwrap();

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
        assert_eq!(
            reply.document_versions.as_ref().unwrap().len(),
            reply.rows.len()
        );
        assert_eq!(reply.document_version_of(&record), None);
    };
    check(&ask(&mut vault, &light("willow")));
    let search = step(&mut vault, None, Step::Search(light("willow")));
    check(&search);
    let next = step(&mut vault, first.handle.clone(), Step::Continue);
    check(&next);
    assert!(next.served_as.is_none());
    assert_eq!(next.rows[0].text, "Survey\nwillow latest");
    check(&step(&mut vault, first.handle.clone(), Step::Widen));
    let drill = Step::Drill {
        row: record.clone(),
    };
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
    let merged = replace_brief(&mut vault, entity, base, "north willow");
    let heads = merged.version.unwrap().heads;
    let right = heads.into_iter().find(|head| *head != left).unwrap();
    assert_eq!(
        read_brief(&mut vault, entity, Some(right)).text,
        "north willow"
    );
    let reply = ask(&mut vault, &light("willow"));
    let version = reply.document_version_of(&key).unwrap();
    assert_eq!(version, &Version::of([left, right]));
    assert_eq!(reply.document_pin_of(&key), None);
    assert_eq!(reply.rows[0].text, "Survey\nnorth willow south");
    assert_eq!(
        read_brief(&mut vault, entity, None).text,
        "north willow south"
    );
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

#[test]
fn doc_heads_search_reply_tail_wire_compat() {
    use super::legacy::LegacyReply;
    use forms_recall_ranking::{PlanRan, ServedAs, StoredVector};
    type Before = (
        LegacyReply,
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
    let (((_, _, _, rows, ..), .., vectors), tail) =
        postcard::take_from_bytes::<Before>(&bytes).unwrap();
    let keys: Vec<_> = rows.iter().map(|row| &row.key).collect();
    assert_eq!(keys, [&record, &key]);
    assert_eq!(vectors, Some(vec![None, None]));
    let expected = Some(vec![None, Some(Version::of([pin]))]);
    assert_eq!(tail, postcard::to_allocvec(&expected).unwrap());
    assert_eq!(decode::<Reply>(&bytes).document_versions, expected);
}
