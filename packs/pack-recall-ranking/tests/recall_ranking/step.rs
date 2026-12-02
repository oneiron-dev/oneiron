//! `recall.step` and the refusals of the two reads, through the base host.

use crate::set_up::*;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{AskArgs, Read, Reply, Step, StepArgs, Why};
use pack_recall_ranking::{verbs, words};
use proofs_host::{Vault, decode, done, refused};

fn step(vault: &mut Vault, handle: Option<Vec<u8>>, step: Step) -> CallAnswer {
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&StepArgs { handle, step }).expect("plain data"), ..ActInput::default() };
    vault.call(None, verbs::STEP, frame, home())
}

fn stepped(vault: &mut Vault, handle: Option<Vec<u8>>, s: Step) -> Reply {
    match step(vault, handle, s) {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the step was not answered: {other:?}"),
    }
}

/// A search, then Continue: the next rows after those served, none twice; Widen asks for twice the rows.
#[test]
fn a_step_continues_after_the_rows_served_and_widen_doubles_the_rows() {
    let mut vault = opened();
    for n in 0..5 {
        record(&mut vault, &format!("o{n}"), &format!("heron sighting number {n} by the river"));
    }
    let first = stepped(&mut vault, None, Step::Search(AskArgs { rows: Some(2), ..light("heron") }));
    assert_eq!(first.rows.len(), 2);
    let next = stepped(&mut vault, first.handle.clone(), Step::Continue);
    assert_eq!(next.rows.len(), 2);
    let all: Vec<&RowKey> = first.rows.iter().chain(&next.rows).map(|row| &row.key).collect();
    let mut distinct = all.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), 4, "no row is served twice across the steps");
    let wider = stepped(&mut vault, first.handle.clone(), Step::Widen);
    assert_eq!(wider.rows.len(), 4, "twice the rows asked");
    let stop = stepped(&mut vault, wider.handle, Step::Stop);
    assert!(stop.rows.is_empty() && stop.handle.is_none(), "the loop ends and reads nothing");
    assert_eq!((stop.mark, stop.why.len()), (pack_recall_ranking::forms::Mark::Stopped, 0), "with a mark of its own, not `full`");
}

/// Drill reads the rows a served row was written from, as the reader is shown them.
#[test]
fn a_step_drills_into_the_sources_of_a_served_row() {
    let mut vault = opened();
    let source = record(&mut vault, "src", "the field notes of the survey");
    let derived = PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "a heron summary of the survey".into(), fields: Default::default(), source: Source::Inferred, level: level::PRIVATE, written_from: vec![source.clone()], origin: b"derived".to_vec() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&derived).expect("plain data"), ..ActInput::default() };
    let summary: RowKey = decode(&done(vault.call(None, PUT_RECORD, frame, home()), &PUT_RECORD).0);
    let found = stepped(&mut vault, None, Step::Search(light("heron summary")));
    let served = found.rows.iter().find(|row| row.key == summary).expect("the summary is served");
    assert_eq!(served.sources, vec![source.clone()], "a served row names the sources the reader is shown");
    let drilled = stepped(&mut vault, found.handle, Step::Drill { row: summary });
    assert_eq!(drilled.rows.iter().map(|row| &row.key).collect::<Vec<_>>(), vec![&source]);
    assert_eq!(drilled.reads[0].read, Read::Sources);
}

/// Each refusal ends in its own word: a handle that does not read, a step that needs one with none, an unknown
/// effort, an unknown form, a deadline of zero. A form this build does not write is refused and says so; `txt` and
/// `json` are written. Expand
/// is no read of the core yet: the reply is degraded and names it.
#[test]
fn the_refusals_of_ask_and_step_end_in_their_own_words() {
    let mut vault = opened();
    record(&mut vault, "r1", "a heron by the river");
    assert_eq!(refused(step(&mut vault, Some(b"not a handle".to_vec()), Step::Continue)).word, words::NO_SUCH_HANDLE);
    assert_eq!(refused(step(&mut vault, None, Step::Widen)).word, words::NO_SUCH_HANDLE);
    assert_eq!(refused(ask_answer(&mut vault, None, &AskArgs { effort: Some("hard".into()), ..light("heron") }, home())).word, words::UNKNOWN_EFFORT);
    assert_eq!(refused(ask_answer(&mut vault, None, &AskArgs { form: Some("html".into()), ..light("heron") }, home())).word, words::UNKNOWN_FORM);
    assert_eq!(refused(ask_answer(&mut vault, None, &AskArgs { deadline_ms: Some(0), ..light("heron") }, home())).word, words::INPUT_REFUSED);
    let not_written = refused(ask_answer(&mut vault, None, &AskArgs { form: Some("yaml".into()), ..light("heron") }, home()));
    assert!(not_written.word == words::INPUT_REFUSED && not_written.why.contains("not written by this build"), "{not_written:?}");
    let as_text = ask(&mut vault, &AskArgs { form: Some("txt".into()), ..light("heron") });
    assert_eq!(as_text.text.as_deref(), Some("1. [memory.record] a heron by the river\n"));
    let as_json = ask(&mut vault, &AskArgs { form: Some("json".into()), ..light("heron") });
    let json: serde_json::Value = serde_json::from_str(as_json.text.as_deref().expect("the json form")).expect("json");
    assert_eq!(json["memory.record"][0]["text"], "a heron by the river", "rows by kind, each with its words: {json}");
    let first = stepped(&mut vault, None, Step::Search(light("heron")));
    let expanded = stepped(&mut vault, first.handle, Step::Expand { reference: "ladder:summary".into() });
    assert_eq!(expanded.why, vec![Why::ReadNotMade { read: Read::Ladder, need: "NEW".into() }]);
}

/// A malformed question (a run of 32 equal characters with no space) abstains before any blend (old RET-01): no
/// row is served, the reply says why, and the receipt ends in `recall.abstained`.
#[test]
fn a_malformed_question_abstains_and_serves_no_row() {
    let mut vault = opened();
    record(&mut vault, "r1", "a heron by the river");
    let CallAnswer::Done { output, receipt, .. } = ask_answer(&mut vault, None, &light(&format!("heron {}", "a".repeat(32))), home()) else { panic!("answered") };
    let reply: Reply = decode(&output);
    assert_eq!((reply.mark, reply.rows.len(), &reply.why), (pack_recall_ranking::forms::Mark::Abstained, 0, &vec![Why::NoEvidence]));
    assert_eq!(receipt.word, Some(words::ABSTAINED));
}

/// Widen doubles the rows the ask was served under: `recall.rows.default` when it named none, and 0 (no cut) stays
/// no cut.
#[test]
fn widen_doubles_the_default_rows_when_none_were_named_and_keeps_no_cut_as_no_cut() {
    use core_pack_api::decls::setting::Value;
    let mut vault = opened();
    proofs_host::done(vault.set(None, pack_recall_ranking::keys::ROWS_DEFAULT, Value::Int(2)), &core_gate::core_body::part_a::setting::SET);
    for n in 0..5 {
        record(&mut vault, &format!("w{n}"), &format!("heron sighting number {n} by the river"));
    }
    let first = stepped(&mut vault, None, Step::Search(light("heron")));
    assert_eq!(first.rows.len(), 2, "the default rows");
    assert_eq!(stepped(&mut vault, first.handle, Step::Widen).rows.len(), 4, "twice the default rows");
    let all = stepped(&mut vault, None, Step::Search(AskArgs { rows: Some(0), ..light("heron") }));
    assert_eq!(all.rows.len(), 5, "0 is no cut");
    assert_eq!(stepped(&mut vault, all.handle, Step::Widen).rows.len(), 5, "and stays no cut when widened");
}
