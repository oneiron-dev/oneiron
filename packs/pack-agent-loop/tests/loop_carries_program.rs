//! Native seat steps through the Gate, with and without the Code Mode pack.

mod laboratory;

use core_pack_api::base::register::Name;
use laboratory::id;
use laboratory::programs::{answer_with, seat};
use pack_agent_loop::forms::{Part, SeatEnd, StepEnd};
use pack_agent_loop::words;
use pack_code_mode::forms::RunState;
use pack_code_mode::verbs::{EXECUTE, RESUME};
use proofs_host::Steps;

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
    let saw = |i: usize, words: &str| {
        sent[i]
            .messages
            .iter()
            .flat_map(|m| &m.parts)
            .any(|p| matches!(p, Part::Text { text, .. } if text.contains(words)))
    };
    assert!(saw(1, "turn-fault"));
    assert!(saw(2, "<console>\n437\n</console>"));
    let fixed = seat.closed(1);
    assert_eq!(fixed.console, "437");
    assert_eq!(fixed.end, StepEnd::Ran);
    assert_eq!(fixed.acts.len(), 1);
    assert_eq!(seat.nested_calls(EXECUTE), 2);
}

#[test]
fn held_program_parks_and_resumes_without_rerunning_journaled_calls() {
    let code = Steps::default();
    let (mut seat, mut run) = seat(
        &[
            "await people.read(null);\nthrow new Error('after the read');",
            "finish('second program');",
            "rest()",
        ],
        Some(&code),
    );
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
    let held = id("inner act");
    answer_with(&code, RunState::EndedOnHeld { held: Some(held) });
    assert_eq!(seat.drive(&mut run), SeatEnd::Ended);
    let resumed = seat.closed(0);
    assert_eq!(resumed.acts, parked.acts);
    assert_eq!(resumed.end, StepEnd::Ran);
    assert_eq!(seat.nested_calls(Name::new("people.read")), 1);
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
