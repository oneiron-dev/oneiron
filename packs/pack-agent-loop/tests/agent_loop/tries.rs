//! What the model is sent, and the one rule of the tries: A REQUEST THAT MAY HAVE LEFT IS NEVER SENT AGAIN BY THE
//! LOOP (old `models/media/calls.rs`, FIX 2245). Each try is handed as agent-dispatch hands it (`drive`).

use crate::stand_ins::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use pack_agent_loop::forms::{SeatEnd, SeatEnded, SeatRun};
use pack_agent_loop::words;
use pack_model_routing::forms::{FailureClass, HealCount, Named, PaidBy};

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

/// HIGH 2 (e): the core's write-time scan refuses the closed part (the reply repeats a planted value), and a later
/// try sends nothing and closes the step not confirmed. (The same try handed again with the SAME bytes is not
/// proved here: on this bench it sends again; NOTES.md, what is not done.)
#[test]
fn a_reply_the_write_time_scan_refuses_is_not_sent_again_by_a_later_try() {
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

/// MED (lib.rs:134; the lead's ruling A1): a provider's ANSWERED failure is a known end: an outage
/// (`server_error`, `empty`) or a sign-in (`auth`, `seat_signed_out`) parks the try on the first of
/// `loop.retry_waits` after one call, and the run waits it out.
#[test]
fn an_outage_or_a_sign_in_the_provider_answered_parks_on_the_first_retry_wait() {
    let scripts: [Script; 4] = [|| fails(FailureClass::ServerError), || fails(FailureClass::Empty), || fails(FailureClass::Auth), || fails(FailureClass::SeatSignedOut)];
    for script in scripts {
        let mut vault = vault(script);
        let cause = message(&mut vault, "a provider that answered with a failure", home());
        let (ended, _) = drive(&mut vault, the_try(&cause));
        assert!(matches!(ended.end, SeatEnd::Parked { after_ms: 250, .. }), "{:?}", ended.end);
        assert_eq!(requests(&mut vault), 1);
    }
}

/// MED (run.rs:236; ruling A3): the opening try handed again (the same `landed`) has sent nothing: the step stays
/// open and the try parks; the try the opened part names sends the request once.
#[test]
fn the_opening_try_handed_again_leaves_the_step_open_and_the_named_try_sends_once() {
    let mut vault = vault(a_program);
    let cause = message(&mut vault, "open me twice", home());
    let run = the_try(&cause);
    let opened: SeatEnded = vault.owner(TRY, &run, home());
    assert!(matches!(opened.end, SeatEnd::Parked { after_ms: 0, .. }), "{:?}", opened.end);
    let again: SeatEnded = vault.owner(TRY, &run, home());
    assert!(matches!(again.end, SeatEnd::Parked { after_ms: 0, .. }), "the try parks with no wait: {:?}", again.end);
    assert_eq!(step_rows(&mut vault).len(), 1, "the step stays open: its opened part alone stands");
    let (ended, _) = drive(&mut vault, SeatRun { landed: 1, ..run });
    assert_eq!(ended.end, SeatEnd::Failed { word: words::PROGRAM_NOT_CARRIED });
    assert_eq!(requests(&mut vault), 1, "the request is sent once");
}

/// MED (run.rs:59; ruling A4): a task's wake sends the task's document (its brief) when the view shows it; a task
/// with no document shown makes no call.
#[test]
fn a_tasks_wake_sends_its_brief_and_a_task_with_no_brief_makes_no_call() {
    let mut vault = vault(a_program);
    let briefed = task(&mut vault, b"stand-in task 0001", "Invoice review", Some("Count the open invoices of account 7731 and list the oldest."));
    let _ = drive(&mut vault, task_try(briefed, b"briefed run"));
    let sent = sent(&mut vault);
    assert_eq!(sent.len(), 1, "one request");
    assert!(sent[0].contains("Count the open invoices of account 7731 and list the oldest."), "the brief is sent: {:?}", sent[0]);
    let bare = task(&mut vault, b"stand-in task 0002", "A task with no brief", None);
    let (ended, _) = drive(&mut vault, task_try(bare, b"bare run"));
    assert_eq!(ended.end, SeatEnd::Failed { word: words::CAUSE_NOT_SHOWN });
    assert_eq!(requests(&mut vault), 1, "no call for the task with no brief");
}

/// The chief's order B1: until a request is journalled before its send (the core's c-sendmark-1), the seat asks
/// no route paid by use: its Grant holds neither paid attempt (red if it asked one), and with only a paid offer no
/// request leaves (today model-routing's walk passes such an offer over as well; the Grant holds when it opens).
#[test]
fn a_paid_offer_is_never_called_and_the_seat_holds_no_paid_power() {
    let powers = pack_agent_loop::declaration().grant_asked.powers;
    for paid in [Name::new("model.attempt.paid"), Name::new("model.attempt.paid.unkept")] {
        assert!(!powers.contains(&paid), "the seat asks no power of {paid}");
    }
    let mut vault = vault_paid_by(a_program, PaidBy::Use);
    let cause = message(&mut vault, "only a paid offer", home());
    let (ended, _) = drive(&mut vault, the_try(&cause));
    assert!(!matches!(ended.end, SeatEnd::Failed { ref word } if word == &words::PROGRAM_NOT_CARRIED), "no reply came: {:?}", ended.end);
    assert_eq!(requests(&mut vault), 0, "a paid offer is never called");
}

/// The chief's order B2 (sentence 4's half): each healed reply is reported to model-routing against the model that
/// wrote it (`model.heal.report`), once its closed part stands, and its count at the run's place reads one reply
/// healed, also after a later try of the ended run.
#[test]
fn a_healed_reply_is_counted_once_against_its_model() {
    let mut vault = vault(|| replies("```ts\nconst healed = 1;\n```"));
    let cause = message(&mut vault, "heal me", home());
    let (ended, next) = drive(&mut vault, the_try(&cause));
    assert_eq!(ended.end, SeatEnd::Failed { word: words::PROGRAM_NOT_CARRIED });
    let (again, _) = drive(&mut vault, next);
    assert_eq!(again.end, ended.end);
    let count: HealCount = vault.owner(pack_model_routing::verbs::HEAL_COUNT, &Named { name: "family/wire".to_string() }, home());
    assert_eq!(count.replies, 1, "{count:?}");
    assert!(count.repairs >= 1, "{count:?}");
}

/// MED (window.rs:228): the journal's digest covers what the step is ABOUT (the row it is written from and the kept
/// steps), not what a query reads: a memory that matches the new turn, written between the try that opens the step
/// and the try that sends it, does not reopen the step; the request is sent once and carries the memory read then.
#[test]
fn a_memory_written_between_the_opening_and_the_sending_try_rides_and_does_not_reopen_the_step() {
    let mut vault = vault_with(a_program, &[Beside::Recall]);
    let cause = message(&mut vault, "where are the receipts of account 6619", home());
    let run = the_try(&cause);
    let opened: SeatEnded = vault.owner(TRY, &run, home());
    assert!(matches!(opened.end, SeatEnd::Parked { after_ms: 0, .. }), "{:?}", opened.end);
    let _ = message_from(&mut vault, "the receipts of account 6619 are kept in the green box", home(), b"stand-in room message 0004");
    let (ended, _) = drive(&mut vault, SeatRun { landed: 1, ..run });
    assert_eq!(ended.end, SeatEnd::Failed { word: words::PROGRAM_NOT_CARRIED });
    let sent = sent(&mut vault);
    assert_eq!(sent.len(), 1, "the request is sent once");
    assert!(sent[0].contains("kept in the green box"), "the sending try sends the memory it reads then: {:?}", sent[0]);
    let steps = step_rows(&mut vault);
    assert_eq!(steps.len(), 2, "one step, opened and closed, not reopened: {steps:?}");
    assert!(steps.iter().all(|row| row.step == 0), "{steps:?}");
}

/// LOW (run.rs:276): a heal is reported only after the step's closed part stands: a fenced reply the core's
/// write-time scan refuses (it repeats a planted value) is healed but never kept, and it is not counted.
#[test]
fn a_healed_reply_the_write_time_scan_refuses_is_not_counted() {
    let planted = ["AK", "IA", "4N8B", "Y2C6", "D7F3", "H5J9"].concat();
    let mut vault = vault(|| replies(&format!("```ts\nconst found = \"{}\";\n```", ["AK", "IA", "4N8B", "Y2C6", "D7F3", "H5J9"].concat())));
    let cause = message(&mut vault, "find the value and fence it", home());
    let (stopped, _) = drive(&mut vault, the_try(&cause));
    assert_eq!(stopped.end, SeatEnd::Failed { word: Name::new("secret.content_holds_a_secret") });
    let count: HealCount = vault.owner(pack_model_routing::verbs::HEAL_COUNT, &Named { name: "family/wire".to_string() }, home());
    assert_eq!(count.replies, 0, "a reply never kept is not counted: {count:?}");
    assert!(vault.tables_holding(planted.as_bytes()).is_empty());
}

/// The narrowed digest still guards what the step is ABOUT: the task's brief edited between the try that opens the
/// step and the try that sends it closes that step waiting on `loop.request_changed` with nothing sent, and the next
/// step sends the brief as it stands, once.
#[test]
fn a_brief_edited_between_the_opening_and_the_sending_try_reopens_the_step_and_sends_the_new_words_once() {
    use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput};
    use core_pack_api::rows::memory::Source;
    let mut vault = vault(a_program);
    let briefed = task(&mut vault, b"stand-in task 0003", "Receipt review", Some("Count the receipts of account 6620."));
    let run = task_try(briefed, b"edited run");
    let opened: SeatEnded = vault.owner(TRY, &run, home());
    assert!(matches!(opened.end, SeatEnd::Parked { after_ms: 0, .. }), "{:?}", opened.end);
    let edit = EditDocumentInput { entity: briefed, offset: 0, remove: 0, insert: "Only the paid ones. ".to_owned(), source: Source::UserStated, written_from: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&edit).expect("plain data"), ..core_pack_api::ActInput::default() };
    proofs_host::done(vault.owner_frame(EDIT_DOCUMENT, frame, home()), &EDIT_DOCUMENT);
    let (ended, _) = drive(&mut vault, SeatRun { landed: 1, ..run });
    assert_eq!(ended.end, SeatEnd::Failed { word: words::PROGRAM_NOT_CARRIED });
    let sent = sent(&mut vault);
    assert_eq!(sent.len(), 1, "the request is sent once: {sent:?}");
    assert!(sent[0].contains("Only the paid ones. Count the receipts of account 6620."), "{:?}", sent[0]);
    let steps = step_rows(&mut vault);
    assert!(steps.iter().any(|row| matches!(&row.part, pack_agent_loop::forms::StepPart::Closed(closed) if row.step == 0 && closed.end == pack_agent_loop::forms::StepEnd::Waits { on: words::REQUEST_CHANGED })), "{steps:?}");
    assert_eq!(steps.len(), 4, "two steps, each opened and closed: {steps:?}");
}
