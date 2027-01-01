//! Native seat steps through the Gate, with and without the Code Mode pack.

pub mod laboratory;

use core_gate::core_body::part_a::memory::PUT_RECORD;
use core_pack_api::ArmersProgramLanguage;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use laboratory::programs::{answer_with, seat};
use laboratory::{Loop, bytes, id};
use pack_agent_loop::body::run::WIRE_TEACHING;
use pack_agent_loop::forms::{SeatEnd, StepEnd};
use pack_agent_loop::{keys, words};
use pack_code_mode::forms::{ExecuteInput, RunState};
use pack_code_mode::verbs::{EXECUTE, RESUME};
use pack_model_routing::forms::{Part, SlotRequest};
use proofs_host::Steps;

fn saw(request: &SlotRequest, words: &str) -> bool {
    request
        .messages
        .iter()
        .flat_map(|m| &m.parts)
        .any(|p| matches!(p, Part::Text {text,..} if text.contains(words)))
}

fn journal(seat: &mut Loop) -> RecordBody {
    let key = record_key(RecordId(seat.closed(0).acts[0]));
    seat.v
        .rows_and_reopen()
        .into_iter()
        .find(|(k, _)| k == &key)
        .unwrap()
        .1
        .read()
        .unwrap()
}

#[test]
fn model_emitted_program_runs_via_codemode_and_feeds_console_to_next_step() {
    let (mut seat, mut run) = seat(
        &[
            "```js\nthrow new Error(['turn','fault'].join('-'));\n```",
            "finish(String(19 * 23));",
            "rest()",
        ],
        Some(&Steps::default()),
    );
    assert_eq!(seat.drive(&mut run), SeatEnd::Ended);
    let sent = seat.sent();
    assert!(saw(&sent[1], "turn-fault"));
    assert!(saw(&sent[2], "<console>\n437\n</console>"));
    let fixed = seat.closed(1);
    assert_eq!(fixed.console, "437");
    assert_eq!(fixed.end, StepEnd::Ran);
    assert_eq!(fixed.acts.len(), 1);
    assert_eq!(seat.nested_calls(EXECUTE), 2);
}

#[test]
fn cm11_loop_seat_runs_codemode_with_model_ids_and_teaches_help() {
    const PROGRAM: &str =
        "const seen = await people.read(null);\nfinish('people read: ' + seen.people.length);";
    let (mut seat, mut run) = seat(&[PROGRAM, "rest()"], Some(&Steps::default()));
    for _ in 0..3 {
        assert!(matches!(
            seat.try_by(None, &mut run),
            SeatEnd::Parked { after_ms: 0, .. }
        ));
    }
    assert_eq!(seat.closed(0).end, StepEnd::Waits { on: EXECUTE });
    // Restrict the carried imports to one of the names the seat was granted.
    let imports = vec![Name::new("people.read")];
    let granted: Vec<Name> = proofs_host::decode(run.left.as_ref().unwrap());
    assert!(granted.contains(&imports[0]));
    run.left = Some(bytes(&imports));
    let calls = seat.watched_try(&mut run);
    let [args] = calls.executions.as_slice() else {
        panic!("one execute")
    };
    let input: ExecuteInput = pack_code_mode::forms::read(args).unwrap();
    assert_eq!(input.code, PROGRAM);
    assert_eq!(input.imports, imports);
    assert!(input.model_ids);
    assert_eq!(args.last(), Some(&1));
    assert_eq!(seat.drive(&mut run), SeatEnd::Ended);
    let sent = seat.sent();
    for taught in [WIRE_TEACHING, "await help()", "short model IDs"] {
        assert!(saw(&sent[0], taught), "not in the prompt: {taught}");
    }
    let ran = seat.closed(0);
    assert_eq!(ran.end, StepEnd::Ran);
    assert_eq!(ran.console, "people read: 1");
    assert!(saw(&sent[1], "<console>\npeople read: 1\n</console>"));
    assert_eq!(journal(&mut seat).fields["model_ids"], "true");
}

#[test]
fn held_program_parks_and_resumes_without_rerunning_journaled_calls() {
    let code = Steps::default();
    let (mut seat, mut run) = seat(
        &[
            // The write comes first: unanswered it throws, and the read is never reached. It names no origin, so that
            // made again it would put a second record and be counted, not be refused as a row already there.
            "await memory.put_record({ kind: 'memory.record', text: 'written once', fields: {}, \
             source: 'Observed', level: 1, written_from: [], origin: [] });\n\
             await people.read(null);\n\
             throw new Error('after the read');",
            "finish('second program');",
            "rest()",
        ],
        Some(&code),
    );
    seat.v.never_ask_for_reversible_work();
    answer_with(&code, RunState::AwaitingReview);
    let wait = seat.drive(&mut run);
    assert!(
        matches!(wait, SeatEnd::Parked { after_ms: 1.., .. }),
        "{wait:?}"
    );
    let parked = seat.closed(0);
    assert!(matches!(parked.end, StepEnd::Waits { .. }));
    assert_eq!(parked.acts.len(), 1);
    assert_eq!(seat.sent().len(), 1);
    assert_eq!(seat.nested_calls(RESUME), 0);
    assert_eq!(seat.nested_calls(PUT_RECORD), 1);
    assert_eq!(seat.nested_calls(Name::new("people.read")), 1);
    let held = id("inner act");
    answer_with(&code, RunState::EndedOnHeld { held: Some(held) });
    assert_eq!(seat.drive(&mut run), SeatEnd::Ended);
    let resumed = seat.closed(0);
    assert_eq!(resumed.acts, parked.acts);
    assert_eq!(resumed.end, StepEnd::Ran);
    assert_eq!(seat.nested_calls(PUT_RECORD), 1);
    assert_eq!(seat.nested_calls(Name::new("people.read")), 2);
    let ended = seat.closed(1);
    assert_eq!(ended.end, StepEnd::Ran);
    assert_eq!(ended.acts.last(), Some(&held));
    assert!(ended.console.contains("held"));
    assert_eq!(seat.nested_calls(EXECUTE), 2);
    assert_eq!(seat.nested_calls(RESUME), 1);
}

#[test]
fn missing_codemode_pack_still_returns_program_not_carried() {
    let (mut seat, mut run) = seat(&["finish('no runner');"], None);
    let word = words::PROGRAM_NOT_CARRIED;
    assert_eq!(seat.drive(&mut run), SeatEnd::Failed { word });
    let closed = seat.closed(0);
    assert_eq!(closed.end, StepEnd::NotCarried);
    assert!(closed.acts.is_empty());
}

#[test]
fn first_review_park_uses_initial_backoff_and_executes_configured_language() {
    for (setting, expected) in [
        (None, ArmersProgramLanguage::TypeScript),
        (Some("javascript"), ArmersProgramLanguage::JavaScript),
    ] {
        let (mut seat, mut run) = seat(&["finish('review');"], Some(&Steps::default()));
        seat.v
            .put_setting(pack_code_mode::keys::OUTSIDE_CODE_REVIEW, Value::Bool(true));
        if let Some(language) = setting {
            seat.v
                .put_setting(keys::LANGUAGE, Value::Text(language.into()));
        }
        // The shipped second wait is 1000 ms. Exercise a configured second slot instead.
        seat.v.put_setting(
            keys::RETRY_WAITS,
            Value::List(vec![Value::Int(250), Value::Int(500), Value::Int(4000)]),
        );
        for (after_ms, count) in [(250, 1u32), (500, 2)] {
            assert_eq!(
                seat.drive(&mut run),
                SeatEnd::Parked {
                    after_ms,
                    left: bytes(&count)
                }
            );
            assert_eq!(
                seat.closed(0).end,
                StepEnd::Waits {
                    on: pack_code_mode::words::REVIEW_NEEDED
                }
            );
        }
        // Execute journals the granted imports and language before it waits for review.
        let record = journal(&mut seat);
        assert!(record.fields["imports"].split(',').count() >= 3);
        assert_eq!(
            serde_json::to_value(expected).unwrap(),
            record.fields["language"]
        );
        assert_eq!(seat.nested_calls(EXECUTE), 1);
    }
}
