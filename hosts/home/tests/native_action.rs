#[path = "../src/native/action.rs"]
mod action;

use action::{Action, Phase, decode};

#[test]
fn native_action() {
    use Phase::{Check, Claim, Edit, End, HandIn, Plan};

    let cases = [
        (Some(Claim), r#"{"op":"claim"}"#, Action::Claim {}),
        (
            Some(Plan),
            r#" {"text":"  plan\t ","op":"plan"} "#,
            Action::Plan {
                text: "  plan\t ".into(),
            },
        ),
        (
            Some(Edit),
            r#"{"op":"edit","after":" new\n","before":"  old "}"#,
            Action::Edit {
                before: "  old ".into(),
                after: " new\n".into(),
            },
        ),
        (Some(Check), r#"{"op":"check"}"#, Action::Check {}),
        (
            Some(HandIn),
            r#"{"op":"hand_in","text":" ready "}"#,
            Action::HandIn {
                text: " ready ".into(),
            },
        ),
        (
            None,
            r#"{"op":"say","text":" hello "}"#,
            Action::Say {
                text: " hello ".into(),
            },
        ),
        (
            Some(End),
            r#"{"op":"end","text":" done "}"#,
            Action::End {
                text: " done ".into(),
            },
        ),
    ];
    for (only, input, expected) in cases {
        for phase in [Claim, Plan, Edit, Check, HandIn, End] {
            let allowed = only.is_none() || only == Some(phase);
            assert_eq!(
                decode(phase, input).as_ref(),
                allowed.then_some(&expected),
                "{phase:?}: {input}"
            );
        }
    }

    assert_eq!(
        decode(End, r#"{"\u006fp":"say","text":""}"#),
        Some(Action::Say { text: "".into() })
    );
    for (phase, input) in [
        (Claim, ""),
        (Claim, "null"),
        (Claim, r#""claim""#),
        (Claim, r#"["claim"]"#),
        (Claim, r#"[{"op":"claim"}]"#),
        (Claim, r#"x{"op":"claim"}"#),
        (Claim, r#"{"op":"claim"}x"#),
        (Claim, r#"{"op":"claim"}{"op":"claim"}"#),
        (Claim, r#"{}"#),
        (Claim, r#"{"op":0}"#),
        (Claim, r#"{"op":"Claim"}"#),
        (Claim, r#"{"op":"run"}"#),
        (Claim, r#"{"op":"claim","op":"claim"}"#),
        (Claim, r#"{"op":"claim","\u006fp":"claim"}"#),
        (Plan, r#"{"op":"plan","text":"a","te\u0078t":"b"}"#),
        (
            Edit,
            r#"{"op":"edit","before":"a","before":"b","after":"c"}"#,
        ),
        (
            Edit,
            r#"{"op":"edit","before":"a","after":"b","after":"c"}"#,
        ),
        (Claim, r#"{"op":"claim","text":"extra"}"#),
        (Plan, r#"{"op":"plan","text":"x","extra":null}"#),
        (Check, r#"{"op":"check","command":"run"}"#),
        (
            Edit,
            r#"{"op":"edit","before":"a","after":"b","target":"file"}"#,
        ),
        (Edit, r#"{"op":"edit","after":"b"}"#),
        (Edit, r#"{"op":"edit","before":"a"}"#),
        (Edit, r#"{"op":"edit","before":null,"after":"b"}"#),
        (Edit, r#"{"op":"edit","before":"a","after":1}"#),
        (Plan, r#"{"op":"plan","text":false}"#),
        (HandIn, r#"{"op":"hand_in"}"#),
        (Check, r#"{"op":"say"}"#),
        (End, r#"{"op":"end","text":[]}"#),
    ] {
        assert_eq!(decode(phase, input), None, "{phase:?}: {input}");
    }
}
