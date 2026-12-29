//! What the JavaScript fence tells Code Mode, on an error and at each import.

#[path = "node_suite_e/code_run_answers.rs"]
mod code_run_answers;

use core_base::register::Name;
use core_pack_api::runner::{GuestStep, ImportAnswer, InProgramGuest};
use host_node::fenced_code::GUEST_TRAPPED;
use proofs_host::javascript::guest;

fn trapped(mut js: Box<dyn InProgramGuest>, answer: Option<ImportAnswer>) -> String {
    assert_eq!(
        js.step(answer, &mut 0),
        GuestStep::Trapped {
            word: GUEST_TRAPPED
        }
    );
    String::from_utf8(js.trap_text().unwrap().into_bytes()).unwrap()
}

#[test]
fn uncaught_type_error_reports_name_message_and_line() {
    let js = guest("const x = 1;\n\nthrow new TypeError('bad input');");
    let text = trapped(js, None);
    let column = text
        .strip_prefix("TypeError: bad input (at line 3:")
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| s.parse::<usize>().ok());
    assert!(column.is_some_and(|n| n > 0), "{text}");
}

#[test]
fn uncaught_denied_verb_reports_verb_name_and_refusal_word() {
    for call in [
        "await __callVerb('notes.archive', {});",
        "await oneiron.notes.archive({});",
    ] {
        let mut js = guest(call);
        assert_eq!(
            js.step(None, &mut 0),
            GuestStep::Import {
                import: Name::new("notes.archive"),
                args: b"{}".to_vec()
            }
        );
        let refused = ImportAnswer::Refused {
            word: Name::new("grant.missing_power"),
        };
        let text = trapped(js, Some(refused));
        assert!(
            text.starts_with(
                "Denied(grant.missing_power) on verb notes.archive: grant.missing_power (at line 1:"
            ),
            "{call}: {text}"
        );
    }
}

#[test]
fn syntax_error_reports_actionable_diagnostic_text() {
    let text = trapped(guest("const ok = 1;\nconst bad = ;"), None);
    let message = text.strip_prefix("SyntaxError: ").unwrap_or_default();
    assert!(
        message
            .split_once(" (at line 2:")
            .is_some_and(|(why, _)| !why.is_empty()),
        "{text}"
    );
}

#[test]
fn long_error_keeps_its_location_and_whole_utf8_characters() {
    let text = trapped(guest("throw new Error('雪'.repeat(30000));"), None);
    assert!(text.len() <= 64 * 1024);
    assert!(text.contains("雪… (at line 1:"));
}

#[test]
fn pages_sdk_facade_forwards_verbs_through_gate_call_verb() {
    let mut js = guest(
        r#"
        const calls = [pages.create, pages.revise, pages.preview, pages.publish,
            pages.comments, pages.data.set, pages.data.get, pages.data.list,
            pages.broadcast, pages.presence];
        let n = 0;
        for (const call of calls) n = await call({n});
        finish(Object.isFrozen(pages) && Object.isFrozen(pages.data) && n);
        "#,
    );
    let mut answer = None;
    for (n, verb) in [
        "artifacts.upload",
        "artifacts.revise",
        "artifacts.page.read",
        "artifacts.publish",
        "artifacts.threads",
        "artifacts.data.set",
        "artifacts.data.get",
        "artifacts.data.list",
        "artifacts.broadcast",
        "artifacts.presence",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            js.step(answer, &mut 0),
            GuestStep::Import {
                import: Name::new(verb),
                args: format!(r#"{{"n":{n}}}"#).into_bytes(),
            }
        );
        answer = Some(ImportAnswer::Answered {
            output: (n + 1).to_string().into_bytes(),
        });
    }
    assert_eq!(
        js.step(answer, &mut 0),
        GuestStep::Done {
            output: b"10".to_vec()
        }
    );
}
