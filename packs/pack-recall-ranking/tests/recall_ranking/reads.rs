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
    let drill = StepArgs { handle: Some(postcard::to_allocvec(&(AskArgs::default(), 0_u32)).expect("plain data")), step: Step::Drill { row: summary } };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&drill).expect("plain data"), ..ActInput::default() };
    let drilled: Reply = proofs_host::decode(&proofs_host::done(vault.call(None, pack_recall_ranking::verbs::STEP, frame, home()), &pack_recall_ranking::verbs::STEP).0);
    assert!(drilled.rows.is_empty(), "the withdrawn source is not served: {:?}", drilled.rows);
    assert_eq!(drilled.cut, vec![Cut { key: gone, why: CutWhy::Withdrawn }]);
}
