//! The doors of the body's reads: the status gate of a claim, the ceilings of a read, the reader's budget.

use crate::set_up::*;
use core_memory::shapes::KIND_CLAIM;
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{AskArgs, Clock, Cut, CutWhy, Reply, TimeWindow};

fn served(reply: &Reply) -> Vec<&RowKey> {
    reply.rows.iter().map(|row| &row.key).collect()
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

/// The same gate in a drill: a source claim the vault withdrew is not served as a row a row was written from; it
/// goes to `cut` with its reason.
#[test]
fn a_drill_serves_no_withdrawn_source_claim() {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use core_pack_api::ActInput;
    use core_pack_api::rows::memory::Source;
    use core_pack_api::rows::scope::level;
    use pack_recall_ranking::forms::{Step, StepArgs};
    let mut vault = opened();
    let subject = person(&mut vault, "member-a");
    let gone = claim(&mut vault, subject, "preference.drink", "earl grey tea", "c1");
    let derived = PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "a heron summary".into(), fields: Default::default(), source: Source::Inferred, level: level::PRIVATE, written_from: vec![gone.clone()], origin: b"derived".to_vec() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&derived).expect("plain data"), ..ActInput::default() };
    let summary: RowKey = proofs_host::decode(&proofs_host::done(vault.call(None, PUT_RECORD, frame, home()), &PUT_RECORD).0);
    withdraw(&mut vault, &gone);
    let drill = StepArgs { handle: Some(postcard::to_allocvec(&(AskArgs::default(), 0_u32, 0_u32)).expect("plain data")), step: Step::Drill { row: summary } };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&drill).expect("plain data"), ..ActInput::default() };
    let drilled: Reply = proofs_host::decode(&proofs_host::done(vault.call(None, pack_recall_ranking::verbs::STEP, frame, home()), &pack_recall_ranking::verbs::STEP).0);
    assert!(drilled.rows.is_empty(), "the withdrawn source is not served: {:?}", drilled.rows);
    assert_eq!(drilled.cut, vec![Cut { key: gone, why: CutWhy::Withdrawn }]);
}

/// A reply is cut to its reader's budget in o200k_base tokens: the long row that does not fit goes to `cut` with its
/// reason, the short rows that do are served.
#[test]
fn a_reply_is_cut_to_its_readers_budget() {
    let mut vault = opened();
    let long = record(&mut vault, "b1", "a heron heron stood for a long while in the shallows of the river where the reeds bend over the old stones and the water runs slow and brown under the bridge");
    let short = [record(&mut vault, "b2", "a heron by the river"), record(&mut vault, "b3", "a heron at dawn")];
    let count = |text: &str| tiktoken_rs::o200k_base_singleton().count_ordinary(text) as u64;
    let budget = count("a heron by the river") + count("a heron at dawn");
    let reply = ask(&mut vault, &AskArgs { reader_tokens: Some(budget), ..light("heron") });
    let mut kept: Vec<&RowKey> = served(&reply);
    kept.sort();
    let mut expected: Vec<&RowKey> = short.iter().collect();
    expected.sort();
    assert_eq!(kept, expected, "the rows that fit: {:?}", reply.rows);
    assert!(reply.rows.iter().map(|row| count(&row.text)).sum::<u64>() <= budget);
    assert_eq!(reply.cut, vec![Cut { key: long, why: CutWhy::ReaderBudget }]);
}

/// The vault's `recall.reader_budget = none` wins over a caller's own number of tokens: the reply is skipped.
#[test]
fn reader_budget_none_wins_over_a_callers_number() {
    use core_pack_api::decls::setting::Value;
    use pack_recall_ranking::forms::Mark;
    let mut vault = opened();
    record(&mut vault, "n1", "a heron by the river");
    let none = [("default".to_owned(), Value::Text("none".into()))].into_iter().collect();
    proofs_host::done(vault.set(None, pack_recall_ranking::keys::READER_BUDGET, Value::Map(none)), &core_gate::core_body::part_a::setting::SET);
    let reply = ask(&mut vault, &AskArgs { reader_tokens: Some(100_000), ..light("heron") });
    assert_eq!((reply.mark, reply.rows.len(), reply.run), (Mark::Skipped, 0, None), "the Owner's Setting says skip");
}

/// The half-life of recency is keyed by this engine's kinds: a contact (the old person) ages by 365 days, so after
/// 60 days its recency is 2^(-60/365), not the default's 2^(-60/28).
#[test]
fn a_contact_ages_by_the_half_life_of_a_person() {
    use pack_recall_ranking::forms::Signal;
    let mut vault = opened();
    person(&mut vault, "member-a");
    vault.tick_after(60 * 86_400_000);
    let window = TimeWindow { from_ms: None, until_ms: None, clock: Clock::Learned };
    let reply = ask(&mut vault, &AskArgs { window: Some(window), kinds: vec![core_memory::contact::KIND_CONTACT], ..light("") });
    assert_eq!(reply.rows.len(), 1, "{:?}", reply.rows);
    let recency = reply.rows[0].parts.iter().find(|part| part.signal == Signal::Recency).map(|part| part.value).expect("a recency part");
    assert!((recency - 2f32.powf(-60.0 / 365.0)).abs() < 0.01, "{recency}");
}
