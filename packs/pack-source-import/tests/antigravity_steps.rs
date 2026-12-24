//! Antigravity CLI's full step log through `HistoryFile::antigravity_messages` and through the
//! import's source contract. Every log here is made up: no CLI runs and no sample of one is kept.

use pack_source_import::history::{DELEGATING_AGENT, HistoryFile};
use pack_source_import::normalized::{AntigravitySource, IngestSource};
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
    fn a_link_by_position_is_the_runs_own_batch_or_none(steps in logs()) {
        is_linked_to_its_own_batch_or_none(&steps)?;
    }
}

/// A block written out of place: the planner's step 67 calls twice, and the log holds the return
/// of its second call, step 69, before that of its first, step 68. Each answers its own call.
#[test]
fn returns_written_out_of_place_pair_by_step_index() {
    let calls = json!([{"name": "look", "args": 0}, {"name": "look", "args": 1}]);
    let steps = [
        planner(67, calls),
        generic(69, "the second's"),
        generic(68, "the first's"),
    ];
    let returns: Vec<_> = read(&steps)[1..]
        .iter()
        .map(|message| {
            let part = &message["parts"][0];
            json!([part["id"], part["output"], part["association"]])
        })
        .collect();
    assert_eq!(
        returns,
        [
            json!(["conversation-1:67/1", "the second's", "ordinal"]),
            json!(["conversation-1:67/0", "the first's", "ordinal"]),
        ]
    );
}
