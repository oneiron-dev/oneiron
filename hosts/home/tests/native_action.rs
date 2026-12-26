//! One action a model may propose in the phase its host chose: exactly its form, or nothing.
#[path = "../src/native/action.rs"]
mod action;

use action::{Action, Phase, decode};
use serde_json::json;

#[test]
fn native_action() {
    use Phase::{Check, Claim, Edit, End, HandIn, Plan};
    let phases = [Claim, Plan, Edit, Check, HandIn, End];
    let actions = [
        r#"{"op":"claim"}"#,
        r#" {"text":"  plan\t ","op":"plan"} "#,
        r#"{"op":"edit","after":" new\n","before":"  old "}"#,
        r#"{"op":"check"}"#,
        r#"{"op":"hand_in","text":" ready "}"#,
        r#"{"op":"end","text":""}"#,
    ];
    for (of, action) in actions.iter().enumerate() {
        for (at, phase) in phases.into_iter().enumerate() {
            assert_eq!(
                decode(phase, action).is_some(),
                of == at,
                "{phase:?}: {action}"
            );
        }
    }
    let plan = Action::Plan {
        text: "  plan\t ".into(),
    };
    assert_eq!(decode(Plan, actions[1]), Some(plan));
    let say = Action::Say {
        text: " hello ".into(),
    };
    assert!(
        phases
            .iter()
            .all(|phase| decode(*phase, r#"{"op":"say","text":" hello "}"#).as_ref() == Some(&say))
    );

    let none = json!({"of": ["", "null", "[{\"op\":\"claim\"}]", "[\"claim\"]", "{}", "x{\"op\":\"claim\"}", "{\"op\":\"claim\"}{\"op\":\"claim\"}",
        "{\"op\":\"Claim\"}", "{\"op\":\"claim\",\"\\u006fp\":\"claim\"}", "{\"op\":\"claim\",\"text\":\"extra\"}", "{\"op\":\"say\"}", "{\"op\":\"say\",\"text\":1}"]});
    for input in none["of"].as_array().unwrap() {
        assert_eq!(decode(Claim, input.as_str().unwrap()), None, "{input}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn native_builder_blank_say_leaves_phase_unchanged_without_parking_turn() {
    use super::native_builder_program::serves;
    use proofs_host::seats::native_seat::NativeSeat;

    let mut turn = NativeSeat::open(serves, "", "", &[]).begins();
    turn.asked();
    turn.says(r#"{"op":"claim"}"#);
    let phase = "THE PHASE NOW: plan.";
    assert!(turn.asked().told.contains(phase));
    for text in ["", " \t\n"] {
        turn.says(&json!({"op": "say", "text": text}).to_string());
        let next = turn.asked().told;
        assert!(next.contains(phase), "{next}");
        assert!(next.contains("there were no words: nothing was said"));
        assert!(!next.contains("said in the room:"));
    }
    let events = turn.seat.home.clock_events("native");
    assert!(events.iter().any(|e| e["step"]["operation"] == "model"));
    assert!(!events.iter().any(|e| e["step"]["operation"] == "say"));
}
