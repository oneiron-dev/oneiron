//! Antigravity CLI's full step log through `HistoryFile::antigravity_messages` and through the
//! import's source contract. Every log here is made up: no CLI runs and no sample of one is kept.

use pack_source_import::history::{DELEGATING_AGENT, HistoryFile};
use pack_source_import::normalized::{
    ANTIGRAVITY_SOURCE_ID, AntigravitySource, IngestError, IngestSource,
};
use proptest::prelude::*;
use serde_json::{Value, json};

const RECORDED_AT: u64 = 1_800_000_000_000;

fn file() -> HistoryFile {
    HistoryFile {
        stem: "conversation-1".into(),
        parent: None,
    }
}

fn log(steps: &[Value]) -> String {
    steps.iter().map(|step| format!("{step}\n")).collect()
}

fn read(steps: &[Value]) -> Vec<Value> {
    file()
        .antigravity_messages(&log(steps), RECORDED_AT)
        .expect("the log reads")
}

fn column(messages: &[Value], name: &str) -> Vec<Value> {
    messages
        .iter()
        .map(|message| message[name].clone())
        .collect()
}

/// A step's type with what it holds, finished at a place in the log.
fn step(index: usize, kind: &str, held: Value) -> Value {
    let mut step = json!({"step_index": index, "type": kind, "status": "DONE"});
    for (name, value) in held.as_object().expect("a step holds fields") {
        step[name] = value.clone();
    }
    step
}

fn planner(index: usize, calls: Value) -> Value {
    step(index, "PLANNER_RESPONSE", json!({"tool_calls": calls}))
}

fn generic(index: usize, content: &str) -> Value {
    step(
        index,
        "GENERIC",
        json!({"source": "MODEL", "content": content}),
    )
}

/// The user, the system, a planner that thinks and calls twice without a word, the two returns,
/// and the planner's answer.
fn six_steps() -> Vec<Value> {
    vec![
        json!({"step_index": 0, "source": "USER_EXPLICIT", "type": "USER_INPUT", "status": "DONE",
            "created_at": "2026-12-01T10:00:00Z", "content": "Which fruit is on both lists?"}),
        json!({"step_index": 1, "source": "SYSTEM", "type": "SYSTEM_MESSAGE", "status": "DONE",
            "created_at": "2026-12-01T10:00:01Z", "content": "The lists are read only."}),
        json!({"step_index": 2, "source": "MODEL", "type": "PLANNER_RESPONSE", "status": "DONE",
            "created_at": "2026-12-01T10:00:02.250Z", "thinking": "Read both, then compare.",
            "tool_calls": [
                {"name": "read_list", "args": {"path": "a.txt", "lines": [1, [2, 3]]}},
                {"name": "read_list", "args": {"path": "b.txt", "options": {"trim": null}}}
            ],
            "model": "stand-in-model-a", "input_tokens": 120, "cache_read_tokens": 80,
            "output_tokens": 9}),
        json!({"step_index": 3, "source": "MODEL", "type": "GENERIC", "status": "DONE",
            "created_at": "2026-12-01T10:00:03Z", "content": " pears\nplums\n"}),
        json!({"step_index": 4, "source": "MODEL", "type": "GENERIC", "status": "DONE",
            "created_at": "2026-12-01T11:00:04+01:00", "content": "[\"pears\"]"}),
        json!({"step_index": 5, "source": "MODEL", "type": "PLANNER_RESPONSE", "status": "DONE",
            "created_at": "2026-12-01T10:00:06Z", "content": "Pears are on both.",
            "model": "stand-in-model-b", "input_tokens": 150, "cache_read_tokens": 120,
            "output_tokens": 6}),
    ]
}

/// The row's case, whole: the planner's message and a return in full, the rest by field.
#[test]
fn a_six_step_log_is_six_ordered_messages_with_linked_calls_and_no_thinking_in_its_speech() {
    let messages = read(&six_steps());
    assert_eq!(messages.len(), 6);
    assert_eq!(
        messages[2],
        json!({
            "messageId": "conversation-1:2", "conversationId": "conversation-1",
            "platformSource": "antigravity", "role": "assistant", "speakerId": null, "content": "",
            "occurredAt": 1_796_119_202_250_u64, "recordedAt": RECORDED_AT,
            "characterCard": null, "isGroupChat": false,
            "parts": [
                {"kind": "reasoning", "text": "Read both, then compare."},
                {"kind": "tool_call", "id": "conversation-1:2/0", "name": "read_list",
                    "input": {"path": "a.txt", "lines": [1, [2, 3]]}},
                {"kind": "tool_call", "id": "conversation-1:2/1", "name": "read_list",
                    "input": {"path": "b.txt", "options": {"trim": null}}}
            ],
            "step_index": 2, "source": "MODEL", "type": "PLANNER_RESPONSE", "status": "DONE",
            "created_at": "2026-12-01T10:00:02.250Z", "model": "stand-in-model-a",
            "input_tokens": 120, "cache_read_tokens": 80, "output_tokens": 9
        })
    );
    // A return is exactly the text the tool gave, and it is the tool's, whatever `source` says.
    assert_eq!(
        messages[3]["parts"],
        json!([{"kind": "tool_result", "id": "conversation-1:2/0", "output": " pears\nplums\n",
            "is_error": false, "association": "ordinal"}])
    );
    assert_eq!(
        messages[4]["parts"],
        json!([{"kind": "tool_result", "id": "conversation-1:2/1", "output": "[\"pears\"]",
            "is_error": false, "association": "ordinal"}])
    );
    assert_eq!(
        column(&messages, "role"),
        ["user", "system", "assistant", "tool", "tool", "assistant"]
    );
    assert_eq!(
        column(&messages, "content"),
        [
            "Which fruit is on both lists?",
            "The lists are read only.",
            "",
            "",
            "",
            "Pears are on both."
        ]
    );
    assert_eq!(
        messages[5]["parts"],
        json!([{"kind": "text", "text": "Pears are on both."}])
    );
    assert_eq!(column(&messages, "conversationId"), ["conversation-1"; 6]);
    assert_eq!(
        column(&messages, "platformSource"),
        [ANTIGRAVITY_SOURCE_ID; 6]
    );
    assert_eq!(column(&messages, "recordedAt"), [RECORDED_AT; 6]);
    assert_eq!(
        column(&messages, "occurredAt"),
        [
            1_796_119_200_000_u64,
            1_796_119_201_000,
            1_796_119_202_250,
            1_796_119_203_000,
            1_796_119_204_000,
            1_796_119_206_000
        ]
    );
    assert_eq!(messages[5]["model"], "stand-in-model-b");
    for (name, count) in [
        ("input_tokens", 150),
        ("cache_read_tokens", 120),
        ("output_tokens", 6),
    ] {
        assert_eq!(messages[5][name], count, "{name}");
    }
}

/// The contract over the same parse: every step is a message, and a record holds spoken words.
#[test]
fn the_source_contract_gives_every_step_as_a_message_and_only_spoken_words_as_records() {
    let source = AntigravitySource(file());
    let import = source
        .parse_import(&log(&six_steps()), RECORDED_AT)
        .unwrap();
    let ids: Vec<&str> = import
        .messages
        .iter()
        .map(|message| message.message_id.as_str())
        .collect();
    assert_eq!(column(&read(&six_steps()), "messageId"), ids);
    assert!(
        import
            .messages
            .iter()
            .all(|message| message.recorded_at == RECORDED_AT)
    );
    assert_eq!(import.normalized.source_id, ANTIGRAVITY_SOURCE_ID);
    let records: Vec<_> = import
        .normalized
        .records
        .iter()
        .map(|record| {
            (
                record.speaker.as_deref(),
                record.text.as_str(),
                record.occurred_at,
            )
        })
        .collect();
    assert_eq!(
        records,
        [
            (
                Some("user"),
                "Which fruit is on both lists?",
                Some(1_796_119_200_000)
            ),
            (
                Some("system"),
                "The lists are read only.",
                Some(1_796_119_201_000)
            ),
            (
                Some("assistant"),
                "Pears are on both.",
                Some(1_796_119_206_000)
            ),
        ]
    );
    assert_eq!(source.normalize(&log(&six_steps())), Ok(import.normalized));
}

/// What a return with no complete run of its own answers is not known: the material stays, with no
/// call named and no mark of a match.
#[test]
fn a_return_outside_a_complete_run_is_kept_and_names_no_call() {
    let call = json!({"name": "look", "args": {}});
    let unlinked = |steps: &[Value], at: usize, output: &str| {
        let part = json!({"kind": "tool_result", "id": null, "output": output, "is_error": false});
        assert_eq!(read(steps)[at]["parts"], json!([part]), "{steps:?}");
    };
    // No planner called anything.
    unlinked(&[generic(0, "stray")], 0, "stray");
    // Two calls, one return, and the session was resumed: the return that is missing is not made
    // up, and the new batch keeps its own return.
    let resumed = [
        planner(0, json!([call, call])),
        generic(1, "one of two"),
        planner(2, json!([call])),
        generic(3, "the new call's"),
    ];
    unlinked(&resumed, 1, "one of two");
    assert_eq!(read(&resumed)[3]["parts"][0]["id"], "conversation-1:2/0");
    // One return more than calls.
    let surplus = [
        planner(0, json!([call])),
        generic(1, "its return"),
        generic(2, "surplus"),
    ];
    unlinked(&surplus, 2, "surplus");
    assert_eq!(read(&surplus)[1]["parts"][0]["id"], "conversation-1:0/0");
    // An event's call is no planner's batch.
    let event = step(0, "TOOL_CALL", json!({"id": "c:1", "name": "look"}));
    unlinked(&[event, generic(1, "whose?")], 1, "whose?");
    // A run that another step breaks.
    let broken = [
        planner(0, json!([call, call])),
        generic(1, "before"),
        step(2, "SYSTEM_MESSAGE", json!({"content": "A notice."})),
        generic(3, "after"),
    ];
    unlinked(&broken, 1, "before");
    unlinked(&broken, 3, "after");
}

/// An id the log states is the link, in whatever order the returns come, and it is no derived one.
#[test]
fn ids_the_log_states_win_over_position() {
    let calls = json!([{"id": "call-a", "name": "look", "args": {"at": "a"}},
        {"id": "call-b", "name": "look", "args": {"at": "b"}}]);
    let named = |index: usize, call: &str| {
        step(
            index,
            "GENERIC",
            json!({"tool_call_id": call, "content": call}),
        )
    };
    let messages = read(&[
        planner(0, calls.clone()),
        named(1, "call-b"),
        named(2, "call-a"),
    ]);
    assert_eq!(messages[0]["parts"][0]["id"], "call-a");
    assert_eq!(messages[0]["parts"][1]["id"], "call-b");
    for (at, call) in [(1, "call-b"), (2, "call-a")] {
        assert_eq!(
            messages[at]["parts"],
            json!([{"kind": "tool_result", "id": call, "output": call, "is_error": false}])
        );
    }
    // A return that names no call among ones that do is not told by what is left over.
    let mixed = read(&[
        planner(0, calls.clone()),
        generic(1, "?"),
        named(2, "call-a"),
    ]);
    assert_eq!(mixed[1]["parts"][0]["id"], Value::Null);
    assert_eq!(mixed[2]["parts"][0]["id"], "call-a");
    // Calls with ids, a complete run of returns without: by position, to the ids as stated.
    let derived = read(&[planner(0, calls), generic(1, "a"), generic(2, "b")]);
    assert_eq!(derived[2]["parts"][0]["id"], "call-b");
    assert_eq!(derived[2]["parts"][0]["association"], "ordinal");
}

/// The tool events of `tools/m2/attach.sh`, which may state no `step_index`: each is a message of
/// its own, its payload as it is.
#[test]
fn explicit_tool_events_are_read_as_they_are_stated() {
    let output = json!([{"type": "text", "text": "page 4"}, {"nested": [null, 1.5, "x"]}]);
    let messages = read(&[
        json!({"type": "TOOL_CALL", "id": "c:1", "name": "inspect", "input": {"page": 4}}),
        json!({"type": "TOOL_RESULT", "tool_call_id": "c:1", "content": output, "is_error": true}),
        json!({"type": "TOOL_RESULT", "id": "event-9", "content": "whose?"}),
        json!({"type": "IMAGE_REF", "ref": "page.png"}),
    ]);
    assert_eq!(
        column(&messages, "role"),
        ["assistant", "tool", "tool", "assistant"]
    );
    assert_eq!(column(&messages, "content"), [""; 4]);
    assert_eq!(
        messages[0]["parts"],
        json!([{"kind": "tool_call", "id": "c:1", "name": "inspect", "input": {"page": 4}}])
    );
    assert_eq!(
        messages[1]["parts"],
        json!([{"kind": "tool_result", "id": "c:1", "output": output, "is_error": true}])
    );
    // Its own id is the event's, not a call's.
    assert_eq!(messages[2]["parts"][0]["id"], Value::Null);
    assert_eq!(messages[2]["id"], "event-9");
    assert_eq!(
        messages[3]["parts"],
        json!([{"kind": "image", "ref": "page.png"}])
    );
    assert_eq!(messages[3]["messageId"], "conversation-1:L4");
}

/// A return failed when the log says so. One that is not done, or says nothing, is no success.
#[test]
fn a_failed_return_is_an_error_and_an_unfinished_one_is_not_called_a_success() {
    let mut steps: Vec<Value> = (0..4).map(|index| generic(index, "output")).collect();
    steps[1]["status"] = json!("ERROR");
    steps[2]["status"] = json!("RUNNING");
    steps[3].as_object_mut().unwrap().remove("status");
    let messages = read(&steps);
    let failed: Vec<&Value> = messages
        .iter()
        .map(|m| &m["parts"][0]["is_error"])
        .collect();
    assert_eq!(
        failed,
        [&json!(false), &json!(true), &Value::Null, &Value::Null]
    );
    assert_eq!(messages[2]["status"], "RUNNING");
}

/// A step that states no model, time or count gets none: not the step before's, and no zero.
#[test]
fn what_a_step_does_not_state_is_not_made_up() {
    let mut steps = six_steps();
    for name in [
        "model",
        "created_at",
        "input_tokens",
        "cache_read_tokens",
        "output_tokens",
    ] {
        steps[5].as_object_mut().unwrap().remove(name);
    }
    steps.push(step(
        6,
        "USER_INPUT",
        json!({"created_at": "yesterday", "content": "And now?"}),
    ));
    let messages = read(&steps);
    for name in [
        "model",
        "input_tokens",
        "cache_read_tokens",
        "output_tokens",
    ] {
        assert_eq!(messages[5].get(name), None, "{name}");
    }
    assert_eq!(messages[5]["occurredAt"], Value::Null);
    assert_eq!(messages[6]["occurredAt"], Value::Null);
    assert_eq!(messages[6]["created_at"], "yesterday");
}

/// The same tool called with the same words is another call each time, in one batch and across two.
#[test]
fn repeated_calls_of_one_tool_stay_apart() {
    let call = json!({"name": "look", "args": {"at": "a"}});
    let messages = read(&[
        planner(0, json!([call, call])),
        generic(1, "first"),
        generic(2, "second"),
        planner(3, json!([call])),
        generic(4, "third"),
    ]);
    let id = |at: usize, part: usize| messages[at]["parts"][part]["id"].clone();
    assert_eq!(
        [id(1, 0), id(2, 0), id(4, 0)],
        [id(0, 0), id(0, 1), id(3, 0)]
    );
    assert_eq!(
        [id(0, 0), id(0, 1), id(3, 0)],
        [
            "conversation-1:0/0",
            "conversation-1:0/1",
            "conversation-1:3/0"
        ]
    );
}

/// The last line of a live log is left for the next read; a line broken any other way is refused
/// by its number, so no step goes missing unseen.
#[test]
fn a_half_written_last_line_waits_and_a_broken_line_is_refused_by_its_number() {
    let whole = log(&six_steps());
    let half = whole.len() - 40;
    let messages = file()
        .antigravity_messages(&whole[..half], RECORDED_AT)
        .unwrap();
    assert_eq!(messages, read(&six_steps())[..5]);

    let refused = |input: &str| file().antigravity_messages(input, RECORDED_AT).unwrap_err();
    let torn = format!("{}\n{}", &whole[..half], six_steps()[0]);
    assert!(matches!(
        refused(&torn),
        IngestError::InvalidJson {
            source_id: ANTIGRAVITY_SOURCE_ID,
            line: 6,
            ..
        }
    ));
    assert!(matches!(
        refused("not a log"),
        IngestError::InvalidJson { line: 1, .. }
    ));
    assert_eq!(
        refused("\n[]\n"),
        IngestError::JsonLineNotObject {
            source_id: ANTIGRAVITY_SOURCE_ID,
            line: 2
        }
    );
    for (kind, name) in [
        ("USER_INPUT", "content"),
        ("PLANNER_RESPONSE", "thinking"),
        ("PLANNER_RESPONSE", "tool_calls"),
    ] {
        let path = format!("line 1: {name}");
        assert_eq!(
            refused(&json!({"step_index": 0, "type": kind, name: 7}).to_string()),
            IngestError::InvalidDocumentField {
                source_id: ANTIGRAVITY_SOURCE_ID,
                path
            }
        );
    }
}

/// Read half way, read whole, read again after more was said, and read after the log wrote its
/// steps a second time: one message for each step, the same ids, the same links.
#[test]
fn a_log_that_grows_or_is_written_again_keeps_its_messages_and_links() {
    let steps = six_steps();
    let whole = read(&steps);
    let early = read(&steps[..4]);
    assert_eq!(early[..3], whole[..3]);
    assert_eq!(
        early[3]["parts"][0]["id"],
        Value::Null,
        "one return of two is not matched yet"
    );
    assert_eq!(read(&steps[..5]), whole[..5]);

    let mut more = steps.clone();
    more.push(planner(6, json!([{"name": "read_list", "args": {}}])));
    more.push(generic(7, "figs"));
    let resumed = read(&more);
    assert_eq!(resumed[..6], whole[..]);
    assert_eq!(resumed[7]["parts"][0]["id"], "conversation-1:6/0");

    assert_eq!(read(&[steps.clone(), steps.clone()].concat()), whole);
    // A step logged while it ran stands as it was stated last, in the place it took first.
    let mut running = steps.clone();
    running[3]["status"] = json!("RUNNING");
    running[3]["content"] = json!("");
    running.push(steps[3].clone());
    assert_eq!(read(&running), whole);
}

/// A subagent's log: the agent that delegated the task gave the prompt, not the person.
#[test]
fn a_delegated_prompt_is_the_delegating_agents() {
    let file = HistoryFile {
        parent: Some("conversation-0".into()),
        ..file()
    };
    let messages = file
        .antigravity_messages(&log(&six_steps()), RECORDED_AT)
        .unwrap();
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["speakerId"], DELEGATING_AGENT);
    assert!(
        messages[1..]
            .iter()
            .all(|message| message["speakerId"].is_null())
    );
    assert_eq!(column(&messages, "parent"), ["conversation-0"; 6]);
    let batch = AntigravitySource(file)
        .normalize(&log(&six_steps()))
        .unwrap();
    assert_eq!(batch.records[0].speaker.as_deref(), Some(DELEGATING_AGENT));
    assert_eq!(batch.records[2].speaker.as_deref(), Some("assistant"));
}

/// What else the log states is kept under its own names, a type this reader does not know is kept
/// and is not speech, and no field of the log speaks for the import.
#[test]
fn other_fields_and_unknown_types_are_kept_and_the_log_never_speaks_for_the_import() {
    let messages = read(&[
        step(
            0,
            "PLANNER_RESPONSE",
            json!({"thinking": "Hm.", "signature": "c2ln", "cwd": "/work",
            "tool_calls": [{"name": "look", "args": {}, "note": "n", "kind": "text"}]}),
        ),
        step(1, "CHECKPOINT", json!({"content": {"kept": ["whole"]}})),
        step(
            2,
            "USER_INPUT",
            json!({"content": "Hello", "recordedAt": 1, "role": "system",
            "platformSource": "elsewhere", "parts": [], "speakerId": "ann"}),
        ),
    ]);
    assert_eq!(messages[0]["cwd"], "/work");
    assert_eq!(
        messages[0]["parts"],
        json!([
            {"kind": "reasoning", "text": "Hm.", "signature": "c2ln"},
            {"kind": "tool_call", "id": "conversation-1:0/0", "name": "look", "input": {},
                "note": "n"}
        ])
    );
    assert_eq!(
        (&messages[1]["type"], &messages[1]["content"]),
        (&json!("CHECKPOINT"), &json!(""))
    );
    assert_eq!(
        messages[1]["parts"][0]["output"],
        json!({"kept": ["whole"]})
    );
    assert_eq!(
        messages[2]["parts"],
        json!([{"kind": "text", "text": "Hello"}])
    );
    for (name, own) in [
        ("role", json!("user")),
        ("platformSource", json!(ANTIGRAVITY_SOURCE_ID)),
        ("recordedAt", json!(RECORDED_AT)),
        ("speakerId", Value::Null),
    ] {
        assert_eq!(messages[2][name], own, "{name}");
    }
}

/// What every made-up planner thinks.
const UNSAID: &str = "UNSAID";

/// Made-up logs in which planners call up to three times and returns come in runs of any length,
/// a few of the calls and returns with ids.
fn logs() -> impl Strategy<Value = Vec<Value>> {
    let kind = prop::sample::select(vec![
        "USER_INPUT",
        "SYSTEM_MESSAGE",
        "PLANNER_RESPONSE",
        "PLANNER_RESPONSE",
        "GENERIC",
        "GENERIC",
        "GENERIC",
        "GENERIC",
        "TOOL_CALL",
        "TOOL_RESULT",
    ]);
    let made = (
        kind,
        0..4_usize,
        prop::bool::weighted(0.1),
        "[a-z🦦\"\\\\\n]{0,6}",
    );
    prop::collection::vec(made, 0..24).prop_map(|steps| {
        let step = |(index, (kind, calls, named, words)): (usize, (&str, usize, bool, String))| {
            let mut held = json!({"content": words});
            if kind == "PLANNER_RESPONSE" {
                held["thinking"] = json!(UNSAID);
                held["tool_calls"] = (0..calls)
                    .map(|call| json!({"name": "look", "args": call}))
                    .collect();
                if named && calls > 0 {
                    held["tool_calls"][0]["id"] = json!(format!("given-{index}"));
                }
            } else if named {
                let id = if kind == "TOOL_CALL" {
                    "id"
                } else {
                    "tool_call_id"
                };
                held[id] = json!("given-0");
            }
            step(index, kind, held)
        };
        steps.into_iter().enumerate().map(step).collect()
    })
}

/// The planner's step and the place of the call that a return answers by position, told backwards
/// from the return: the run of nameless `GENERIC` steps it stands in, and the step before the run.
fn answered(steps: &[Value], at: usize) -> Option<(usize, usize)> {
    let nameless = |step: &Value| step["type"] == "GENERIC" && step.get("tool_call_id").is_none();
    let planner = steps[..at].iter().rposition(|step| !nameless(step))?;
    let calls = steps[planner].get("tool_calls")?.as_array()?.len();
    let run = steps[planner + 1..]
        .iter()
        .take_while(|step| nameless(step))
        .count();
    let place = at - planner - 1;
    (nameless(&steps[at]) && run >= calls && place < calls).then_some((planner, place))
}

/// What a read of the log gave, cut after any step or at any byte, stands in every later read:
/// each message and each known link. A link that was not known is all that can change.
fn stands_when_the_log_grows(steps: &[Value], cut: usize) -> Result<(), TestCaseError> {
    let (text, whole) = (log(steps), read(steps));
    let mut inside = cut % (text.len() + 1);
    while !text.is_char_boundary(inside) {
        inside -= 1;
    }
    let ends = text.match_indices('\n').map(|(at, _)| at + 1);
    for cut in ends.chain([inside]) {
        let early = file().antigravity_messages(&text[..cut], RECORDED_AT);
        prop_assert!(early.is_ok(), "{:?} reads: {early:?}", &text[..cut]);
        let early = early.unwrap();
        let whole_lines = text[..cut].matches('\n').count();
        prop_assert!(early.len() >= whole_lines, "a whole line went unread");
        for (early, later) in early.iter().zip(&whole) {
            let mut later = later.clone();
            if early["role"] == "tool" && early["parts"][0]["id"].is_null() {
                let part = later["parts"][0].as_object_mut().unwrap();
                part.insert("id".into(), Value::Null);
                part.remove("association");
            }
            prop_assert_eq!(early, &later);
        }
    }
    // A resumed session that writes its steps again, from any of them on, adds nothing.
    let again = &steps[cut % (steps.len() + 1)..];
    prop_assert_eq!(read(&[steps, again].concat()), whole);
    Ok(())
}

/// A return is matched by position to the call at its own place in the batch right before its
/// run, when that run is complete, and never otherwise. Speech holds no thinking.
fn is_linked_to_its_own_batch_or_none(steps: &[Value]) -> Result<(), TestCaseError> {
    let messages = read(steps);
    for (at, message) in messages.iter().enumerate() {
        prop_assert!(!message["content"].as_str().unwrap().contains(UNSAID));
        if message["role"] != "tool" {
            continue;
        }
        let call = answered(steps, at).map(|(planner, place)| {
            let parts = messages[planner]["parts"].as_array().unwrap().iter();
            let mut calls = parts.filter(|part| part["kind"] == "tool_call");
            calls.nth(place).unwrap()["id"].clone()
        });
        let part = &message["parts"][0];
        prop_assert_eq!(part.get("association").is_some(), call.is_some());
        let stated = steps[at].get("tool_call_id").cloned();
        prop_assert_eq!(&part["id"], &call.or(stated).unwrap_or_default());
    }
    Ok(())
}

proptest! {
    #[test]
    fn a_growing_log_moves_no_message_and_no_known_link(steps in logs(), cut in any::<usize>()) {
        stands_when_the_log_grows(&steps, cut)?;
    }

    #[test]
    fn a_link_by_position_is_the_runs_own_batch_or_none(steps in logs()) {
        is_linked_to_its_own_batch_or_none(&steps)?;
    }
}
