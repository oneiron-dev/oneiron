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

/// The verb answers its parts in today's order, the board BEFORE the new turn (the person-window design, section b:
/// prefix, board, new turn, the run's own steps, MEMORIES, opener), with the rows each was read from; the messages
/// carry the board's state before the new turn's words, and they are the very words the seat sent to the model.
#[test]
fn the_window_answers_prefix_board_new_turn_memories_opener_and_the_seat_sends_its_messages() {
    let mut vault = vault_with(|| replies("const answer = 4271;"), &[Beside::Recall, Beside::Board]);
    let memory = message_from(&mut vault, "the invoices of account 7731 are kept in the blue folder", home(), b"stand-in room message 0002");
    let pinned = message_from(&mut vault, "the quarterly close is on Friday", home(), b"stand-in room message 0003");
    let pin = pack_context_board::forms::PinArgs { row: pinned.clone(), reason: "the close".into() };
    proofs_host::done(vault.owner_answer(pack_context_board::verbs::PIN_PUT, &pin, home()), &pack_context_board::verbs::PIN_PUT);
    let cause = message(&mut vault, "where are the invoices of account 7731", home());
    let run = the_try(&cause);
    let window: Window = vault.owner(verbs::WINDOW, &WindowAsked { run: run.clone() }, home());
    let order: Vec<WindowPartName> = window.parts.iter().map(|part| part.part).collect();
    assert_eq!(order, [WindowPartName::Prefix, WindowPartName::Board, WindowPartName::NewTurn, WindowPartName::Memories, WindowPartName::Opener]);
    assert!(window.parts[1].rows.contains(&pinned), "{:?}", window.parts[1].rows);
    assert_eq!(window.parts[2].rows, vec![cause.clone()]);
    assert!(window.parts[3].rows.contains(&memory), "{:?}", window.parts[3].rows);
    assert!(window.left_out.is_empty());
    let words: Vec<String> = window.messages.iter().flat_map(|message| message.parts.iter()).filter_map(|part| if let Part::Text { text, .. } = part { Some(text.clone()) } else { None }).collect();
    let joined = words.join("\n");
    let board_at = joined.find("part=\"state\"").unwrap_or_else(|| panic!("the board's state rides: {joined:?}"));
    let turn_at = joined.find("where are the invoices of account 7731").expect("the new turn rides");
    assert!(board_at < turn_at, "the board comes before the new turn: {joined:?}");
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

