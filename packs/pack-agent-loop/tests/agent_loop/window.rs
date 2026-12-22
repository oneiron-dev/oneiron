//! `loop.window`, the one builder of a person's window (the person-window design, section b): its parts come from
//! rows the act reads, and the seat sends exactly the window it builds.

use crate::stand_ins::*;
use pack_agent_loop::forms::{Part, Window, WindowAsked, WindowPartName};
use pack_agent_loop::{verbs};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}


use core_pack_api::rows::store::RowKey;
use pack_agent_loop::body::{run::WIRE_TEACHING, window::WAKE_GRAMMAR};
use pack_agent_loop::declaration::LANGUAGE_DEFAULT;
use pack_agent_loop::forms::{Message, Role, WindowPart};
use pack_agent_loop::model_request;
use pack_agent_loop::steps::{Half, step_key};

// A retry keeps the step (program, console and feedback) and lets the seat send the next turn.
fn does_not_heal() -> pack_model_routing::forms::SlotAnswer {
    replies("<exec>\n<exec>\nconsole.log(\"MUST-NOT-RUN\");\n</exec>\n</exec>")
}

fn pin(vault: &mut proofs_host::Vault, row: &RowKey, reason: &str) {
    let args = pack_context_board::forms::PinArgs {
        row: row.clone(),
        reason: reason.to_owned(),
    };
    let _: pack_context_board::forms::Pinned =
        vault.owner(pack_context_board::verbs::PIN_PUT, &args, home());
}

fn part_names(window: &Window) -> Vec<WindowPartName> {
    window.parts.iter().map(|part| part.part).collect()
}

fn text_of(message: &Message) -> &str {
    match message.parts.as_slice() {
        [
            Part::Text {
                text,
                signature: None,
            },
        ] => text,
        other => panic!("expected one unsigned text part: {other:?}"),
    }
}

fn words_of(messages: &[Message]) -> String {
    messages.iter().map(text_of).collect::<Vec<_>>().join("\n")
}

fn said(role: Role, text: &str) -> Message {
    Message {
        role,
        parts: vec![Part::Text {
            text: text.to_owned(),
            signature: None,
        }],
    }
}

/// Changing just the reason on one pin must not invalidate the task or either retained step.
#[test]
fn board_change_keeps_prefix_and_kept_steps_byte_identical() {
    use WindowPartName::{Board, Log, Memories, NewTurn, Opener, Prefix};
    let mut vault = vault_with(does_not_heal, &[Beside::Recall, Beside::Board]);
    let memory = message_from(
        &mut vault,
        "the invoices of account 7731 are kept in the blue folder",
        home(),
        b"stand-in room message 0002",
    );
    let pinned = message_from(
        &mut vault,
        "the quarterly close is on Friday",
        home(),
        b"stand-in room message 0003",
    );
    pin(&mut vault, &pinned, "the close");
    let cause = message(&mut vault, "where are the invoices of account 7731", home());
    let run = the_try(&cause);
    let opening: Window = vault.owner(verbs::WINDOW, &WindowAsked { run: run.clone() }, home());
    assert_eq!(
        part_names(&opening),
        [Prefix, NewTurn, Board, Memories, Opener]
    );
    let task = said(Role::User, "Task:\nwhere are the invoices of account 7731");
    assert_eq!(opening.messages[1], task);
    assert!(text_of(&opening.messages[2]).contains("part=\"state\""));
    assert!(text_of(&opening.messages[3]).starts_with("Memories:\n"));
    assert_eq!(
        text_of(&opening.messages[4]),
        model_request::turn_instruction(0, WIRE_TEACHING)
    );
    assert_eq!(
        text_of(&opening.messages[5]),
        "<turn wake=\"room\" response=\"optional\"/>"
    );
    assert_eq!(opening.messages.len(), 6);

    let (_, run) = drive(&mut vault, run);
    let (_, run) = drive(&mut vault, run);
    let asked = WindowAsked { run: run.clone() };
    let before: Window = vault.owner(verbs::WINDOW, &asked, home());
    pin(&mut vault, &pinned, "the audit");
    let after: Window = vault.owner(verbs::WINDOW, &asked, home());

    let halves = |n| {
        [
            step_key(&run.id, n, Half::Opened),
            step_key(&run.id, n, Half::Closed),
        ]
    };
    let kept: Vec<RowKey> = (0..2).flat_map(halves).collect();
    let board_at = 8; // Prefix, task and two program/console/feedback triples.
    for (window, reason) in [(&before, "the close"), (&after, "the audit")] {
        assert_eq!(part_names(window), [Prefix, NewTurn, Log, Board, Memories]);
        assert_eq!(window.parts[1].rows, vec![cause.clone()]);
        assert_eq!(window.parts[2].rows, kept);
        assert_eq!(window.parts[3].rows, vec![pinned.clone()]);
        assert!(window.parts[4].rows.contains(&memory));
        assert!(window.left_out.is_empty());
        assert_eq!(window.messages[0].role, Role::System);
        assert_eq!(window.messages[1], task);
        for (step, at) in [(0, 2), (1, 5)] {
            assert_eq!(
                window.messages[at],
                said(Role::Assistant, &model_request::framed_program(""))
            );
            assert_eq!(
                window.messages[at + 1],
                said(Role::User, &model_request::framed_console(step, ""))
            );
            assert_eq!(
                text_of(&window.messages[at + 2]),
                "executor LLM response kept wire packaging after healing"
            );
        }
        let board = &window.messages[board_at];
        assert_eq!(board.role, Role::User);
        assert!(text_of(board).contains("part=\"state\""));
        assert!(text_of(board).contains(&format!("reason=\"{reason}\"")));
        assert!(!text_of(board).contains("part=\"query\""));
        assert!(text_of(&window.messages[board_at + 1]).starts_with("Memories:\n"));
        assert_eq!(
            window.messages[board_at + 2],
            said(
                Role::User,
                &model_request::turn_instruction(2, WIRE_TEACHING)
            )
        );
        assert_eq!(
            window.messages.len(),
            board_at + 3,
            "no continued wake line"
        );
    }
    assert_eq!(before.parts, after.parts);
    assert_ne!(before.messages[board_at], after.messages[board_at]);
    assert_eq!(
        before.messages[board_at + 1..],
        after.messages[board_at + 1..]
    );
    assert_eq!(before.messages[..board_at], after.messages[..board_at]);
    assert_eq!(
        postcard::to_allocvec(&before.messages[..board_at]).expect("plain data"),
        postcard::to_allocvec(&after.messages[..board_at]).expect("plain data"),
    );
    let _ = drive(&mut vault, run);
    let sent = sent(&mut vault);
    assert_eq!(sent.len(), 3, "one request a step");
    assert_eq!(sent[0], words_of(&opening.messages));
    assert_eq!(sent[2], words_of(&after.messages));
}

/// With an installed but empty board, both turns keep the original messages and source rows.
#[test]
fn no_board_state_request_unchanged() {
    use WindowPartName::{Log, Memories, NewTurn, Opener, Prefix};
    let mut vault = vault_with(does_not_heal, &[Beside::Recall, Beside::Board]);
    let memory = message_from(
        &mut vault,
        "the invoices of account 7731 are kept in the blue folder",
        home(),
        b"stand-in room message 0002",
    );
    let cause = message(&mut vault, "where are the invoices of account 7731", home());
    let run = the_try(&cause);
    let opening: Window = vault.owner(verbs::WINDOW, &WindowAsked { run: run.clone() }, home());
    let (_, run) = drive(&mut vault, run);
    let next: Window = vault.owner(verbs::WINDOW, &WindowAsked { run: run.clone() }, home());
    let _ = drive(&mut vault, run.clone());
    let language = format!("{WIRE_TEACHING} Write the program in {LANGUAGE_DEFAULT}.");
    let prompt = model_request::system_prompt(&language, WAKE_GRAMMAR, "", "");
    let task = "Task:\nwhere are the invoices of account 7731";
    let memories = "Memories:\n- the invoices of account 7731 are kept in the blue folder";
    let opening_said = vec![
        said(Role::System, &prompt),
        said(Role::User, task),
        said(Role::User, memories),
        said(
            Role::User,
            &model_request::turn_instruction(0, WIRE_TEACHING),
        ),
        said(Role::User, "<turn wake=\"room\" response=\"optional\"/>"),
    ];
    let next_said = vec![
        said(Role::System, &prompt),
        said(Role::User, task),
        said(Role::Assistant, &model_request::framed_program("")),
        said(Role::User, &model_request::framed_console(0, "")),
        said(
            Role::User,
            "executor LLM response kept wire packaging after healing",
        ),
        said(Role::User, memories),
        said(
            Role::User,
            &model_request::turn_instruction(1, WIRE_TEACHING),
        ),
    ];
    let part = |part: WindowPartName, rows: Vec<RowKey>| WindowPart { part, rows };
    let kept = vec![
        step_key(&run.id, 0, Half::Opened),
        step_key(&run.id, 0, Half::Closed),
    ];
    let opening_parts = vec![
        part(Prefix, Vec::new()),
        part(NewTurn, vec![cause.clone()]),
        part(Memories, vec![memory.clone()]),
        part(Opener, Vec::new()),
    ];
    let next_parts = vec![
        part(Prefix, Vec::new()),
        part(NewTurn, vec![cause.clone()]),
        part(Log, kept),
        part(Memories, vec![memory.clone()]),
    ];
    for (window, messages, parts) in [
        (&opening, &opening_said, &opening_parts),
        (&next, &next_said, &next_parts),
    ] {
        assert_eq!(&window.messages, messages);
        assert_eq!(&window.parts, parts);
        assert!(window.left_out.is_empty());
        assert_eq!(
            postcard::to_allocvec(&(&window.messages, &window.parts)).expect("plain data"),
            postcard::to_allocvec(&(messages, parts)).expect("plain data"),
        );
    }
    assert_eq!(
        sent(&mut vault),
        vec![words_of(&opening_said), words_of(&next_said)]
    );
}
