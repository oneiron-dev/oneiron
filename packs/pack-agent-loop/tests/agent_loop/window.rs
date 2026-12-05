//! `loop.window`, the one builder of a person's window (the person-window design, section b): its parts come from
//! rows the act reads, and the seat sends exactly the window it builds.

use crate::stand_ins::*;
use pack_agent_loop::forms::{Part, Window, WindowAsked, WindowPartName};
use pack_agent_loop::verbs;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Part 6: what recall serves for the new turn rides as MEMORIES, by its words and with no row key; the row the
/// step is written from is not served back to the model as a memory.
#[test]
fn recall_serves_the_new_turns_memories_by_their_words_and_with_no_key() {
    let mut vault = vault_with_recall(|| replies("const answer = 4271;"));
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

/// The verb answers the parts in the design's order with the rows each was read from, and its messages are the
/// very words the seat sent to the model.
#[test]
fn the_window_answers_its_parts_in_order_and_the_seat_sends_its_messages() {
    let mut vault = vault_with_recall(|| replies("const answer = 4271;"));
    let memory = message_from(&mut vault, "the invoices of account 7731 are kept in the blue folder", home(), b"stand-in room message 0002");
    let cause = message(&mut vault, "where are the invoices of account 7731", home());
    let run = the_try(&cause);
    let window: Window = vault.owner(verbs::WINDOW, &WindowAsked { run: run.clone() }, home());
    let order: Vec<WindowPartName> = window.parts.iter().map(|part| part.part).collect();
    assert_eq!(order, [WindowPartName::Prefix, WindowPartName::NewTurn, WindowPartName::Memories, WindowPartName::Opener]);
    assert_eq!(window.parts[1].rows, vec![cause.clone()]);
    assert_eq!(window.parts[2].rows, vec![memory]);
    assert!(window.left_out.is_empty());
    let _ = drive(&mut vault, run);
    let words: Vec<String> = window.messages.iter().flat_map(|message| message.parts.iter()).filter_map(|part| if let Part::Text { text, .. } = part { Some(text.clone()) } else { None }).collect();
    assert_eq!(sent(&mut vault), vec![words.join("\n")]);
}


