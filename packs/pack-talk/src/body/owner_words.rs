//! Direct attribution on the turns already served to this act, before any header cut.

use super::Call;
use crate::forms::{End, TurnSeen, WordSource};
use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeSet;

/// Only the Gate can identify an Owner. If it cannot tell us, the page still reads,
/// but nothing on it is attributed.
pub(crate) fn sources(call: &Call<'_>, lead: Id, turns: &[TurnSeen]) -> Vec<WordSource> {
    let Ok(owners) = call.core.owners() else {
        return Vec::new();
    };
    let mut seen = BTreeSet::new();
    turns
        .iter()
        .filter(|t| t.row.author != lead && owners.contains(&t.row.author))
        .filter(|t| t.row.addressed_to.is_empty() || t.row.addressed_to.contains(&lead))
        .filter(|t| t.end == End::Complete && t.row.mark.is_none() && t.row.asks_again.is_none())
        .filter(|t| has_words(t) && seen.insert(t.turn))
        .map(|t| WordSource {
            turn: t.turn,
            relayed: false,
        })
        .collect()
}

fn has_words(turn: &TurnSeen) -> bool {
    let mut texts = turn.messages.iter().filter_map(|m| m.text.as_deref());
    if !texts.clone().any(|text| !text.trim().is_empty()) {
        return false;
    }
    // A mover posts one part, which Talk can split between messages. Read only its
    // title and blank line, never search the body for a mention of the move.
    // Ordinary single-line posts need no copy, however long they are.
    if !texts.clone().any(|text| text.contains('\n')) {
        return true;
    }
    let mut title = String::new();
    while let Some(text) = texts.next() {
        if let Some((line, rest)) = text.split_once('\n') {
            title.push_str(line);
            let next = rest.chars().next().or_else(|| texts.next()?.chars().next());
            return !(next == Some('\n') && moved(&title));
        }
        title.push_str(text);
    }
    true
}

/// The file headings of move_resident_in.sh and move_company_in.sh. Their
/// optional record and piece annotations precede the final colon.
fn moved(title: &str) -> bool {
    let Some((record, note)) = title
        .strip_suffix(':')
        .and_then(|line| line.rsplit_once(", carried in at the move"))
    else {
        return false;
    };
    if !(note.is_empty() || note.starts_with(" (a record: ") || note.starts_with(", piece ")) {
        return false;
    }
    if let Some((letter, _date)) = record.rsplit_once(", dated ") {
        return resident_letter(letter);
    }
    if record.starts_with("ORDER-") || record.starts_with("FROM-") {
        return record.ends_with(".md");
    }
    let (file, detail) = record.rsplit_once(", ").unwrap_or((record, ""));
    match file {
        "loop.log" | "turns.log" => detail.starts_with("its bytes "),
        "REQUEST-ANSWERS.md" | "TURN-CONTEXT.md" => {
            detail == "the answers of the loop's scripts to the turn's requests"
        }
        "ASK-THE-OWNER.md" => detail == "the company's asks to the Owner",
        _ => {
            file.starts_with("turns/")
                && detail == "the answer of the loop's scripts to the turn's request"
        }
    }
}

fn resident_letter(letter: &str) -> bool {
    // Resident filenames are case insensitive and may themselves contain commas.
    [
        ", an ask to you from ",
        ", the open asks between you and ",
        ", a letter to you from ",
        ", an order to you",
        ", the resident's asks to the Owner",
        ", your ask to ",
        ", your letter to ",
    ]
    .iter()
    .filter_map(|marker| letter.rsplit_once(marker))
    .any(|(file, _)| file.to_ascii_uppercase().ends_with(".MD"))
}
