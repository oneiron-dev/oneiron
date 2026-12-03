//! What a conversation's page text shows of a sent message (FIX 12329). A LinkedIn conversation read as page text
//! is one turn per sender, each headed by the sender's name and a time label, and names no message ids. Every match
//! compares whitespace-normalised lines ([`normalize_whitespace`]).
//!
//! COPY of old `linkedin_connector/page_text.rs`. Changed only at its edge: the old file read the page and its
//! conversation links out of the installed tool's JSON; here the caller hands the page's text and the names of the
//! links (`conversation::read_page` makes both from the box's look).

use crate::conversation::looks_like_linkedin_time;

/// One sender turn of a page: the name heading it, when the page shows one, and its lines after the time label.
struct SenderTurn {
    sender: Option<String>,
    lines: Vec<String>,
}

/// How often `page` shows `message` in a turn that is not the counterparty's. A turn headed by a name a conversation
/// link carries, other than the seat's own profile link (`counterparties` are the others), is the counterparty's,
/// however its words read: the recipient can write the same words.
pub fn page_text_occurrences(page: &str, counterparties: &[String], message: &str) -> usize {
    sender_turns(page)
        .into_iter()
        .filter(|turn| turn.sender.as_deref().is_none_or(|sender| !matches_any_name(counterparties, sender)))
        .map(|turn| conversation_message_occurrence_count(&turn.lines.join("\n"), message))
        .sum()
}

/// Whether `sender`, a turn's heading, is one of `names`.
pub fn matches_any_name(names: &[String], sender: &str) -> bool {
    let sender = normalize_whitespace(sender);
    names.iter().any(|name| name.eq_ignore_ascii_case(&sender))
}

/// A page's sender turns in page order. A line followed by a time label heads a turn; lines before the first
/// heading are a turn with no sender.
fn sender_turns(page: &str) -> Vec<SenderTurn> {
    let lines = page.lines().map(normalize_whitespace).filter(|line| !line.is_empty()).collect::<Vec<_>>();
    let mut turns = vec![SenderTurn { sender: None, lines: Vec::new() }];
    let mut index = 0;
    while index < lines.len() {
        if index + 1 < lines.len() && looks_like_linkedin_time(&lines[index + 1]) {
            turns.push(SenderTurn { sender: Some(lines[index].clone()), lines: Vec::new() });
            index += 2;
            continue;
        }
        if let Some(turn) = turns.last_mut() {
            turn.lines.push(lines[index].clone());
        }
        index += 1;
    }
    turns
}

/// How often the lines of `conversation_text` hold `message_text`, as a run of whole lines.
pub fn conversation_message_occurrence_count(conversation_text: &str, message_text: &str) -> usize {
    let message = normalize_whitespace(message_text);
    if message.is_empty() {
        return 0;
    }
    let conversation_lines = conversation_text.lines().map(normalize_whitespace).filter(|line| !line.is_empty()).collect::<Vec<_>>();
    if conversation_lines.is_empty() {
        return 0;
    }
    let message_line_count = message_text.lines().map(normalize_whitespace).filter(|line| !line.is_empty()).count().max(1);
    if message_line_count > conversation_lines.len() {
        return 0;
    }
    conversation_lines.windows(message_line_count).filter(|window| normalize_whitespace(&window.join(" ")) == message).count()
}

/// Whether the last lines of `conversation_text` are `message_text`.
pub fn conversation_ends_with_message(conversation_text: &str, message_text: &str) -> bool {
    let message = normalize_whitespace(message_text);
    if message.is_empty() {
        return false;
    }
    let conversation_lines = conversation_text.lines().map(normalize_whitespace).filter(|line| !line.is_empty()).collect::<Vec<_>>();
    let message_line_count = message_text.lines().map(normalize_whitespace).filter(|line| !line.is_empty()).count().max(1);
    if message_line_count > conversation_lines.len() {
        return false;
    }
    let tail = conversation_lines[conversation_lines.len() - message_line_count..].join(" ");
    normalize_whitespace(&tail) == message
}

/// Runs of whitespace folded to one space, the ends trimmed (old `verified_send.rs`, `normalize_whitespace`).
pub fn normalize_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}
