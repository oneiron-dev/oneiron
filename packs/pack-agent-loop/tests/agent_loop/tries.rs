//! What the model is sent, and the one rule of the tries: A REQUEST THAT MAY HAVE LEFT IS NEVER SENT AGAIN BY THE
//! LOOP (old `models/media/calls.rs`, FIX 2245). Each try is handed as agent-dispatch hands it (`drive`).

use crate::stand_ins::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use pack_agent_loop::forms::{SeatEnd, SeatRun};
use pack_agent_loop::words;
use pack_model_routing::forms::FailureClass;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn a_program() -> pack_model_routing::forms::SlotAnswer {
    replies("const answer = 4271;")
}

/// HIGH 1: the model is sent the words of the message that woke the run, and no row key or internal id: not the
/// message's key, not the run's id.
#[test]
fn the_model_is_sent_the_waking_messages_words_and_no_row_key_or_run_id() {
    let mut vault = vault(a_program);
    let cause = message(&mut vault, "please count the open invoices 7731", home());
    let run = the_try(&cause);
    let _ = drive(&mut vault, run.clone());
    let sent = sent(&mut vault);
    assert_eq!(sent.len(), 1, "one request");
    assert!(sent[0].contains("please count the open invoices 7731"), "the waking words are sent: {:?}", sent[0]);
    assert!(!sent[0].contains(&hex(&cause.key)), "no row key is sent: {:?}", sent[0]);
    assert!(!sent[0].contains(&hex(&run.id.to_stored())), "no run id is sent: {:?}", sent[0]);
}

/// HIGH 1: a cause the view does not show gives the model nothing to read: no call, and the try ends with the
/// pack's word.
#[test]
fn a_cause_the_view_does_not_show_makes_no_model_call() {
    let mut vault = vault(a_program);
    let unseen = RowKey::by_id(TABLE_RECORD, Id::of(Purpose::new("loop.tests"), &[b"no such message"]));
    let (ended, _) = drive(&mut vault, the_try(&unseen));
    assert_eq!(requests(&mut vault), 0, "no model call");
    assert_eq!(ended.end, SeatEnd::Failed { word: words::CAUSE_NOT_SHOWN });
}

/// HIGH 2 (a): a request whose end model-routing does not know (`model.not_confirmed`) is sent once: the step
/// closes not confirmed, and no later try calls the model, over a close, a reopen and three ticks.
#[test]
fn a_request_not_confirmed_is_sent_once_over_a_close_a_reopen_and_three_ticks() {
    let mut vault = vault(|| fails(FailureClass::CutAfterSend));
    let cause = message(&mut vault, "a request that may have left", home());
    let (first, next) = drive(&mut vault, the_try(&cause));
    assert_eq!(first.end, SeatEnd::Failed { word: words::NOT_CONFIRMED });
    vault.close();
    vault.reopen();
    vault.ticks(3);
    let (again, _) = drive(&mut vault, next);
    assert_eq!(again.end, first.end);
    assert_eq!(requests(&mut vault), 1, "one model call in all");
}

/// HIGH 2 (b): a conclusive failure of the request itself ends the run with its word after one call; no park.
#[test]
fn a_conclusive_failure_ends_the_run_after_one_call() {
    let mut vault = vault(|| fails(FailureClass::InvalidRequest));
    let cause = message(&mut vault, "a request the provider cannot take", home());
    let (ended, next) = drive(&mut vault, the_try(&cause));
    assert_eq!(ended.end, SeatEnd::Failed { word: Name::new("model.failure.invalid_request") });
    let (again, _) = drive(&mut vault, next);
    assert_eq!(again.end, ended.end);
    assert_eq!(requests(&mut vault), 1, "one model call in all");
}

/// HIGH 2 (c): a job's wake past its wrap time ends the run (`Ended`, the receipt `loop.landed` on the seat's own
/// act), and the model is not called.
#[test]
fn a_wake_past_its_wrap_time_ends_the_run_with_no_model_call() {
    let mut vault = vault(a_program);
    let cause = message(&mut vault, "wrap me", home());
    let (ended, _) = drive(&mut vault, SeatRun { wrap_at: Some(Moment(1)), ..the_try(&cause) });
    assert_eq!(ended.end, SeatEnd::Ended);
    assert_eq!(requests(&mut vault), 0, "no model call");
}

/// HIGH 2 (d): a failure that left nothing (the provider's rate limit) parks on `loop.retry_waits`, the first wait.
#[test]
fn a_rate_limit_parks_on_the_first_of_the_retry_waits() {
    let mut vault = vault(|| fails(FailureClass::RateLimited));
    let cause = message(&mut vault, "a provider at its limit", home());
    let (ended, _) = drive(&mut vault, the_try(&cause));
    assert!(matches!(ended.end, SeatEnd::Parked { after_ms: 250, .. }), "{:?}", ended.end);
    assert_eq!(requests(&mut vault), 1);
}

/// HIGH 2 (e): a stop after the model answered and before the step's commit (here the core's write-time scan
/// refuses the reply's row): the next try sends nothing and closes the step not confirmed. (The same try handed
/// again with the SAME bytes is not proved here: on this bench it sends again; NOTES.md, what is not done.)
#[test]
fn a_stop_after_the_answer_and_before_the_commit_sends_nothing_again() {
    let planted = ["AK", "IA", "7Q3M", "X9P2", "R4T8", "V6W5"].concat();
    let mut vault = vault(|| replies(&format!("const found = \"{}\";", ["AK", "IA", "7Q3M", "X9P2", "R4T8", "V6W5"].concat())));
    let cause = message(&mut vault, "find the value", home());
    let (stopped, next) = drive(&mut vault, the_try(&cause));
    assert_eq!(stopped.end, SeatEnd::Failed { word: Name::new("secret.content_holds_a_secret") });
    let (after, _) = drive(&mut vault, next);
    assert_eq!(after.end, SeatEnd::Failed { word: words::NOT_CONFIRMED });
    assert_eq!(requests(&mut vault), 1, "the request is not sent again");
    assert!(vault.tables_holding(planted.as_bytes()).is_empty());
}
