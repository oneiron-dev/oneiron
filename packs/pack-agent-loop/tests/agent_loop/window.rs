//! `loop.window`, the one builder of a person's window (the person-window design, section b): its parts come from
//! rows the act reads, and the seat sends exactly the window it builds.

use crate::stand_ins::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use pack_agent_definitions::forms::{Definition, SaveArgs, Saved};
use pack_agent_loop::forms::{ChildStart, Part, RunRef, SeatEnd, SeatRun, Window, WindowAsked, WindowPartName};
use pack_agent_loop::{verbs, words};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Part 6: what recall serves for the new turn rides as MEMORIES, by its words and with no row key; the row the
/// step is written from is not served back to the model as a memory.
#[test]
fn recall_serves_the_new_turns_memories_by_their_words_and_with_no_key() {
    let mut vault = vault_with(|| replies("const answer = 4271;"), &[Beside::Recall]);
    let memory = message_from(&mut vault, "the invoices of account 7731 are kept in the blue folder", home(), b"stand-in room message 0002");
    let cause = message(&mut vault, "where are the invoices of account 7731", home());
    let _ = drive(&mut vault, the_try(&cause));
    let sent = sent(&mut vault);
    assert_eq!(sent.len(), 1, "one request");
    let memories = sent[0].split("Memories:").nth(1).unwrap_or_else(|| panic!("a MEMORIES part rides: {:?}", sent[0]));
    assert!(memories.contains("kept in the blue folder"), "the memory's words: {memories:?}");
    assert!(!memories.contains("where are the invoices"), "the new turn is not its own memory: {memories:?}");
    assert!(!sent[0].contains(&hex(&memory.key)), "no row key is sent: {:?}", sent[0]);
}

/// On the opening turn the task precedes the board, then MEMORIES and the opener. Each part
/// names its source rows and the seat sends the same messages the verb returned.
#[test]
fn the_window_answers_prefix_new_turn_board_memories_opener_and_the_seat_sends_its_messages() {
    let mut vault = vault_with(|| replies("const answer = 4271;"), &[Beside::Recall, Beside::Board]);
    let memory = message_from(&mut vault, "the invoices of account 7731 are kept in the blue folder", home(), b"stand-in room message 0002");
    let pinned = message_from(&mut vault, "the quarterly close is on Friday", home(), b"stand-in room message 0003");
    let pin = pack_context_board::forms::PinArgs { row: pinned.clone(), reason: "the close".into() };
    proofs_host::done(vault.owner_answer(pack_context_board::verbs::PIN_PUT, &pin, home()), &pack_context_board::verbs::PIN_PUT);
    let cause = message(&mut vault, "where are the invoices of account 7731", home());
    let run = the_try(&cause);
    let window: Window = vault.owner(verbs::WINDOW, &WindowAsked { run: run.clone() }, home());
    let order: Vec<WindowPartName> = window.parts.iter().map(|part| part.part).collect();
    assert_eq!(
        order,
        [
            WindowPartName::Prefix,
            WindowPartName::NewTurn,
            WindowPartName::Board,
            WindowPartName::Memories,
            WindowPartName::Opener
        ]
    );
    assert_eq!(window.parts[1].rows, vec![cause.clone()]);
    assert!(
        window.parts[2].rows.contains(&pinned),
        "{:?}",
        window.parts[2].rows
    );
    assert!(window.parts[3].rows.contains(&memory), "{:?}", window.parts[3].rows);
    assert!(window.left_out.is_empty());
    let words: Vec<String> = window.messages.iter().flat_map(|message| message.parts.iter()).filter_map(|part| if let Part::Text { text, .. } = part { Some(text.clone()) } else { None }).collect();
    let joined = words.join("\n");
    let board_at = joined.find("part=\"state\"").unwrap_or_else(|| panic!("the board's state rides: {joined:?}"));
    let turn_at = joined.find("where are the invoices of account 7731").expect("the new turn rides");
    let memories_at = joined.find("Memories:").expect("MEMORIES ride");
    assert!(turn_at < board_at, "turn before board: {joined:?}");
    assert!(board_at < memories_at, "board before MEMORIES: {joined:?}");
    let _ = drive(&mut vault, run);
    assert_eq!(sent(&mut vault), vec![joined]);
}

/// Part 1 keeps the old opener's claim rule (old `context_board/turn_opener.rs`, `TURN_WAKE_GRAMMAR`): a room reply
/// takes the eligible claim first, and HeldBy or NotAddressed means no ordinary room reply; it names only the wakes
/// this pack opens (inbox, task, room), not review or channel, and no clock.
#[test]
fn the_prefix_keeps_the_claim_rule_and_names_only_the_wakes_that_exist() {
    let mut vault = vault(|| replies("const answer = 4271;"));
    let cause = message(&mut vault, "who answers this room", home());
    let _ = drive(&mut vault, the_try(&cause));
    let sent = sent(&mut vault);
    assert_eq!(sent.len(), 1);
    for kept in ["rooms.claim", "HeldBy or NotAddressed means no ordinary room reply", "inbox, task or room"] {
        assert!(sent[0].contains(kept), "{kept:?} in {:?}", sent[0]);
    }
    for dropped in ["review", "channel", "now=\""] {
        assert!(!sent[0].contains(dropped), "{dropped:?} not in {:?}", sent[0]);
    }
}

fn child_try(prompt: &core_pack_api::rows::store::RowKey, definition: Id, version: u32, n: &[u8]) -> SeatRun {
    let child = ChildStart { definition, version, need: Name::new("loop.tests_need"), prompt: prompt.clone(), narrowing: None, parent: None };
    let id = Id::of(Purpose::new("loop.tests"), &[b"child", n]);
    SeatRun { run: RunRef::Child { asker: agent(), child: id }, id, child: Some(child), ..the_try(prompt) }
}

/// Part 1: a child's run carries the instructions of the version of its definition, read by `agentdef.get`, at the
/// head of the stable prefix, before the wake grammar (the part names that version's row); a version the view does
/// not show makes no call.
#[test]
fn a_childs_instructions_lead_its_prefix_and_an_unseen_definition_makes_no_call() {
    let mut vault = vault_with(|| replies("const answer = 4271;"), &[Beside::Definitions]);
    let fields = Definition { name: "Invoice counter".into(), instructions: "Answer only with the count of the invoices of account 5521.".into(), ..Definition::default() };
    let saved: Saved = vault.owner(pack_agent_definitions::verbs::SAVE, &SaveArgs { definition: None, after: None, fields }, home());
    let prompt = message(&mut vault, "count them", home());
    let run = child_try(&prompt, saved.made.definition, saved.made.version, b"one");
    let window: Window = vault.owner(verbs::WINDOW, &WindowAsked { run: run.clone() }, home());
    assert_eq!(window.parts[0].part, WindowPartName::Prefix);
    assert_eq!(window.parts[0].rows, vec![pack_agent_definitions::version_key(&saved.made)]);
    let _ = drive(&mut vault, run);
    let sent = sent(&mut vault);
    assert_eq!(sent.len(), 1);
    let instructions_at = sent[0].find("Answer only with the count of the invoices of account 5521.").unwrap_or_else(|| panic!("the instructions ride: {:?}", sent[0]));
    let grammar_at = sent[0].find("A turn that an event started").expect("the wake grammar rides");
    assert!(instructions_at < grammar_at, "the instructions lead the prefix, before the wake grammar: {:?}", sent[0]);
    let unseen = child_try(&prompt, Id::of(Purpose::new("loop.tests"), &[b"no such definition"]), 1, b"two");
    let (ended, _) = drive(&mut vault, unseen);
    assert_eq!(ended.end, SeatEnd::Failed { word: words::DEFINITION_NOT_SHOWN });
    assert_eq!(requests(&mut vault), 1, "no call without the child's instructions");
}


/// Part 4: the board, state only, rides through `board.frame.peek` (a read that keeps no frame): a pin of the
/// Owner's here shows in it, and the part names the pinned row.
#[test]
fn the_boards_state_rides_and_names_the_rows_its_lines_show() {
    let mut vault = vault_with(|| replies("const answer = 4271;"), &[Beside::Board]);
    let pinned = message_from(&mut vault, "the quarterly close is on Friday", home(), b"stand-in room message 0003");
    let pin = pack_context_board::forms::PinArgs { row: pinned.clone(), reason: "the close".into() };
    proofs_host::done(vault.owner_answer(pack_context_board::verbs::PIN_PUT, &pin, home()), &pack_context_board::verbs::PIN_PUT);
    let cause = message(&mut vault, "what is due this week", home());
    let window: Window = vault.owner(verbs::WINDOW, &WindowAsked { run: the_try(&cause) }, home());
    let board = window.parts.iter().find(|part| part.part == WindowPartName::Board).unwrap_or_else(|| panic!("the board rides: {:?}", window.parts));
    assert!(board.rows.contains(&pinned), "{:?}", board.rows);
    let words: Vec<&str> = window.messages.iter().flat_map(|message| message.parts.iter()).filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect();
    assert!(words.iter().any(|text| text.contains("part=\"state\"") && text.contains("reason=\"the close\"")), "the board's state part is in the messages: {words:?}");
    assert!(!words.iter().any(|text| text.contains("part=\"query\"")), "the board rides its state part only");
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
