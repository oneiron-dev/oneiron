//! `recall.step` and the refusals of the two reads, through the base host.

use crate::set_up::*;
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::decls::setting::Value;
use pack_recall_ranking::forms::{AskArgs, Read, Reply, Step, StepArgs, Why};
use pack_recall_ranking::{floor_pair, keys, verbs, words};
use proofs_host::{Vault, decode, refused};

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

/// Each refusal ends in its own word: a handle that does not read, a step that needs one with none, an unknown
/// effort, an unknown form, a deadline of zero. A form this build does not write is refused and says so; `txt` and
/// `json` are written. Expanding a ladder reference (`ladder:summary`; unlike a `table/key` row reference, which opens
/// the row via Memory) has no core ladder read yet: the reply is degraded and names it.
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

/// The core takes any Map as `recall.floor`: it reads no entry of a pack's key. So the first ask or search after it is
/// told which entry does not read (here a space that holds its kinds in a map of its own); once it is mended both are
/// answered again.
#[test]
fn an_entry_of_the_floors_that_does_not_read_is_named_to_whoever_asks_until_it_is_mended() {
    let mut vault = opened();
    record(&mut vault, "r1", "a heron by the river");
    let floors = |of_space: Value| Value::Map([("5f".to_owned(), of_space)].into());
    let nested = Value::Map([("memory.record".to_owned(), floor_pair(30, 50))].into());
    vault.put_setting(keys::FLOOR, floors(nested));
    for answer in [
        ask_answer(&mut vault, None, &light("heron"), home()),
        step(&mut vault, None, Step::Search(light("heron"))),
    ] {
        let refusal = refused(answer);
        assert_eq!(refusal.word, words::INPUT_REFUSED);
        let says = |word| refusal.why.contains(word);
        assert!(says("recall.floor") && says("\"5f\""), "{refusal}");
    }
    vault.put_setting(keys::FLOOR, floors(floor_pair(30, 50)));
    assert_eq!(ask(&mut vault, &light("heron")).rows.len(), 1);
    assert_eq!(stepped(&mut vault, None, Step::Search(light("heron"))).rows.len(), 1);
}
