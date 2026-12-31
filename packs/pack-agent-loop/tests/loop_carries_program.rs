//! Native seat steps through the Gate, with and without the Code Mode pack.

mod laboratory;

use core_gate::core_body::part_a::memory::PUT_RECORD;
use core_pack_api::ArmersProgramLanguage;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use laboratory::programs::{answer_with, seat};
use laboratory::{bytes, id};
use pack_agent_loop::body::run::WIRE_TEACHING;
use pack_agent_loop::forms::{Part, SeatEnd, StepEnd};
use pack_agent_loop::{keys, outside, words};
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

/// CM-11: the seat's model is told of `help()` and of short ids, its program's own read is answered and what it
/// finishes with is the next step's console, and the run's record keeps the model view of ids the loop asked for.
#[test]
fn cm11_loop_seat_runs_codemode_with_model_ids_and_teaches_help() {
    // The program says how many people it read and spells no id: this laboratory's fence has no numbers of the vault,
    // so it shows whole ids in either view.
    let (mut seat, mut run) = seat(
        &[
            "const seen = await people.read(null);\nfinish('people read: ' + seen.people.length);",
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
    for taught in [WIRE_TEACHING, "await help()", "short model IDs"] {
        assert!(saw(0, taught), "not in the prompt: {taught}");
    }
    // A program that fails ends its step as `Ran` too, its error on the console: these words say this one did not.
    let ran = seat.closed(0);
    assert_eq!(ran.end, StepEnd::Ran);
    assert_eq!(ran.console, "people read: 1");
    assert!(saw(1, "<console>\npeople read: 1\n</console>"));

    let key = record_key(RecordId(ran.acts[0]));
    let rows = seat.v.rows_and_reopen();
    let (_, row) = rows.into_iter().find(|(k, _)| *k == key).unwrap();
    let record = row.read::<RecordBody>().unwrap();
    assert_eq!(
        record.fields.get("model_ids").map(String::as_str),
        Some("true")
    );
}

/// CM-6 through the seat: a resume answers the program's write from the journal and never makes it again, and makes
/// its read anew.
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
        let key = record_key(RecordId(seat.closed(0).acts[0]));
        let record = seat
            .v
            .rows_and_reopen()
            .into_iter()
            .find(|(k, _)| k == &key)
            .unwrap()
            .1
            .read::<RecordBody>()
            .unwrap();
        assert!(record.fields["imports"].split(',').count() >= 3);
        assert_eq!(
            serde_json::to_value(expected).unwrap(),
            record.fields["language"]
        );
        assert_eq!(seat.nested_calls(EXECUTE), 1);
    }
}

#[test]
fn multi_speech_run_advances_head_without_forking_wake_turn() {
    use core_pack_api::Answer;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::conversation::{
        ConversationId, MessageBody, MessageId, SessionId, TABLE_MESSAGE, TABLE_TURN, TurnBody,
        TurnId, message_key, turn_key,
    };
    use core_pack_api::rows::form::encode;
    use core_pack_api::rows::memory::MOVE_NOT_MADE;
    use core_pack_api::rows::store::Draft;
    use forms_talk::{End, MessageKept, PostArgs, Posted, TurnKept, TurnRead};
    use laboratory::{home, woken_by};
    use pack_agent_loop::body::run::{closed_after, replied_from};
    use pack_agent_loop::forms::{RunRef, StepPart, StepRow};
    use pack_agent_loop::steps::{Half, step_key};
    use pack_agent_loop::{kinds, verbs};
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, stamp};
    use proofs_host::openings::overlaid;
    use serde_json::{from_value, json};

    let cx = call_of_a_person(home(), 1, Default::default());
    let (room, wake, message) = (id("room"), id("wake turn"), id("message"));
    let (author, session) = (id("owner"), id("session"));
    let conversation = ConversationId(Id::of(
        Purpose::new("talk.conversation"),
        &[&room.to_stored()],
    ));
    let key = turn_key(conversation, TurnId(wake));
    let mut run = woken_by(&key);
    run.wakes[0].cause.kind = TABLE_TURN;
    run.agent = cx.actor.person_id().unwrap();
    run.run = RunRef::OfAgent {
        agent: run.agent,
        n: 1,
    };

    // The wake is shown both by Talk and by the two rows that back its words.
    let read: TurnRead = from_value(json!({"turn": {
        "turn": wake, "end": "Complete",
        "row": {"room": room, "session": session, "author": author, "at": cx.at,
                "addressed_to": [], "end": "Complete"},
        "messages": [{"message": message, "text": "Count.",
                      "row": {"turn": wake, "order": 0, "end": "Complete"}}]
    }}))
    .unwrap();
    let turn = TurnBody {
        conversation,
        session: SessionId(session),
        author,
        at: cx.at,
        follows: None,
        thread: None,
        text: String::new(),
        level: 1,
        kept: encode(&from_value::<TurnKept>(json!({"room": room, "end": "Complete"})).unwrap())
            .unwrap(),
    };
    let part = MessageBody {
        conversation,
        turn: TurnId(wake),
        order: 0,
        text: "Count.".into(),
        level: 1,
        kept: encode(&from_value::<MessageKept>(json!({"end": "Complete"})).unwrap()).unwrap(),
    };
    let part_key = message_key(conversation, TurnId(wake), MessageId(message));
    let mut rows = Rows::default();
    let mut show = |draft: Draft| {
        let (key, row) = draft.stamped(&stamp("speech"));
        rows.0.insert(key, row);
    };
    show(Draft::in_form(key, TABLE_TURN, home(), &turn).unwrap());
    show(Draft::in_form(part_key, TABLE_MESSAGE, home(), &part).unwrap());

    let first = id("interim speech");
    let reply = |text| closed_after(replied_from(&[text], true, "model".into()));
    let mut interim = reply("```ts\nfinish('one');\n```\nCounting.");
    interim.turn = Some(first);
    interim.end = StepEnd::Ran;
    let mut closing = reply("rest()\nDone.");
    closing.end = StepEnd::Waits {
        on: outside::TALK_TURN_POST,
    };
    for (step, closed) in [(0, interim), (1, closing)] {
        let key = step_key(&run.id, step, Half::Closed);
        let row = StepRow {
            run: run.id,
            step,
            part: StepPart::Closed(closed),
        };
        show(Draft::in_form(key, kinds::STEP, home(), &row).unwrap());
    }

    // No live room read here: the earlier speech must supply the parent on its own.
    let body = overlaid(
        &pack_agent_loop::declaration(),
        pack_agent_loop::body(),
        |_, verb, _, _, _, _| {
            let output = if *verb == outside::TALK_READ_TURN {
                bytes(&read)
            } else if *verb == outside::TALK_TURN_POST {
                let turn = id("closing speech");
                bytes(&Posted {
                    turn,
                    messages: vec![],
                    session,
                    head: Some(turn),
                    head_moved: true,
                    end: End::Complete,
                })
            } else {
                return None;
            };
            Some(Ok(Answer {
                output,
                ..Answer::default()
            }))
        },
    );
    let seat = BodyAlone::new(&body, cx, rows, []);
    // BodyAlone records nested calls but has no writer for the updated step.
    let refused = seat.call(&verbs::SEAT_RUN, bytes(&run)).unwrap_err();
    assert_eq!(refused.word, MOVE_NOT_MADE);
    let calls = seat.verbs.borrow();
    let (_, args) = calls
        .iter()
        .find(|(verb, _)| *verb == outside::TALK_TURN_POST)
        .unwrap();
    let posted: PostArgs = proofs_host::decode(args);
    assert_eq!(posted.parts[0].text, "Done.");
    assert_eq!(posted.placing.head, Some(first));
}
