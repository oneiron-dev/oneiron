//! A KEPT TURN IS SHOWN BY ITS END (row a-fresh-session-start-shows-carried-parts-until-seen): what a start's line says
//! of a turn the hooks kept. Its moment is a date and a time. Its words are what was asked, in short, and the last text
//! its harness said, read out of the record the end made ([`exchange`]) by that record's own counts, so nothing of the
//! record's form stands in the line. A turn said in the room otherwise is shown as it was posted.
//!
//! The room's own reading of a record (`talk.read.turn`'s `exchange`) is of a turn read by its id. A start finds most
//! of the turns it shows on a page cut to size, which has none, and reads whole only those the page cut. A later text
//! may stand behind the cut, so of a turn that was not read whole the line says that what was said last is not known.

use super::{
    ASKED, DONE, OPENED, WROTE, exchange, kept_by_hooks, one_line, opened_of, scored_text, text_of,
    utc_text,
};
use serde_json::Value;

/// How many characters of what was asked a line shows.
const ASKED_SHOWN: usize = 100;
/// What stands before the last text the harness said, in its place when it said none, and when that is not known.
const SAID_LAST: &str = "said last: ";
const SAID_NOTHING: &str = "said nothing";
const NOT_KNOWN: &str = "what was said last is not known: the turn was not read whole";
/// The parts of a record that are passed over, each by its first words and the fields after them.
const PASSED: [(&str, usize); 4] = [
    ("\nexternal image_ref ", 1),
    ("\nlead image_ref ", 1),
    ("\nlead tool_call ", 3),
    ("\nlead tool_result ", 2),
];

/// What the harness said last in a turn.
enum Said {
    Last(String),
    Nothing,
    /// The page cut the turn: a later text may stand behind the cut.
    NotKnown,
}

impl Said {
    /// The `last` text found in `messages`, when the page gave them whole (each is its text, as much of it as the page
    /// gave, and its bytes).
    fn found(last: Option<String>, messages: &[(&str, usize)]) -> Said {
        if messages.iter().any(|(text, bytes)| text.len() < *bytes) {
            return Said::NotKnown;
        }
        last.map_or(Said::Nothing, Said::Last)
    }
}

/// When the turn `t` was, as its line says it.
pub(super) fn moment(t: &Value) -> String {
    let at = &t["row"]["at"];
    match at.as_u64().filter(|_| kept_by_hooks(t)) {
        Some(ms) => utc_text(ms / 1000),
        None => text_of(at),
    }
}

/// The text of the line of the turn `t`: at most `most` characters, then `...` when it is cut there.
pub(super) fn words(t: &Value, most: usize) -> String {
    let Some((asked, said)) = ending(t) else {
        return one_line(&scored_text(t), most);
    };
    let asked = one_line(&asked, ASKED_SHOWN);
    let mut line = match &*asked {
        "" => String::new(),
        asked => format!("{ASKED}{asked}; "),
    };
    let said = match said {
        Said::Last(said) => said,
        Said::Nothing => return line + SAID_NOTHING,
        Said::NotKnown => return line + NOT_KNOWN,
    };
    line.push_str(SAID_LAST);
    let left = most.saturating_sub(line.chars().count());
    line + &one_line(&said, left)
}

/// What a turn the hooks kept was asked, and what its harness said last. None for a turn said in the room otherwise,
/// and for one whose end kept neither form.
fn ending(t: &Value) -> Option<(String, Said)> {
    if !kept_by_hooks(t) {
        return None;
    }
    // A page that cuts a message says how many bytes it has.
    let messages: Vec<(&str, usize)> = t["messages"]
        .as_array()?
        .iter()
        .map(|m| {
            let text = m["text"].as_str().unwrap_or_default();
            let bytes = m["bytes"].as_u64().map_or(0, |n| n as usize);
            (text, bytes.max(text.len()))
        })
        .collect();
    let opening = messages
        .first()
        .filter(|(text, _)| text.starts_with(OPENED));
    let opened = opening.and_then(|(text, _)| opened_of(text).1);
    if let Some(at) = messages
        .iter()
        .position(|(text, _)| text.starts_with(exchange::HEADER))
    {
        let record = Record {
            messages: &messages[at..],
            at: 0,
            byte: 0,
        };
        return Some(record.read(opened));
    }
    // An end of before the record: all that was said is one text, then the notes the turn wrote.
    let text = scored_text(t);
    let (asked, said) = match text.strip_prefix(DONE) {
        Some(said) => (opened.unwrap_or_default(), said),
        None => {
            let asked = text.strip_prefix(ASKED)?;
            let (asked, said) = asked.split_once(&format!("\n{DONE}"))?;
            (asked.to_owned(), said)
        }
    };
    let said = said
        .rsplit_once(&format!("\n{WROTE}"))
        .map_or(said, |(said, _)| said);
    let end = &messages[usize::from(opening.is_some())..];
    Some((asked, Said::found(spoken(said.to_owned()), end)))
}

/// A text that says a word.
fn spoken(text: String) -> Option<String> {
    (!text.trim().is_empty()).then_some(text)
}

/// The record of an exchange over the messages that hold it (each its text, as much of it as the page gave, and its
/// bytes), read from the `byte`th of the `at`th. Only its counts tell where a field ends: whatever a field holds is no
/// word of the record.
#[derive(Clone)]
struct Record<'a> {
    messages: &'a [(&'a str, usize)],
    at: usize,
    byte: usize,
}

impl Record<'_> {
    /// What was asked (`opened`: what the turn's opening says, which the record does not say again) and what the
    /// harness said last.
    fn read(mut self, opened: Option<String>) -> (String, Said) {
        self.begins(exchange::HEADER);
        let asked = if self.begins("\nexternal text ") {
            self.field()
        } else {
            if self.begins("\nexternal opened ") {
                self.count();
            }
            opened
        };
        let mut said = None;
        loop {
            if self.begins("\nlead text ") {
                let Some(text) = self.field() else { break };
                said = spoken(text).or(said);
            } else if let Some((_, fields)) = PASSED.iter().find(|(words, _)| self.begins(words)) {
                for _ in 0..*fields {
                    let count = self.count().unwrap_or_default();
                    self.pass(count, None);
                }
            } else {
                break;
            }
        }
        (asked.unwrap_or_default(), Said::found(said, self.messages))
    }

    /// Goes on by `n` bytes, those of them the page gave put into `out`.
    fn pass(&mut self, mut n: usize, mut out: Option<&mut Vec<u8>>) {
        while let Some((text, bytes)) = self.messages.get(self.at).filter(|_| n > 0) {
            let here = n.min(bytes - self.byte);
            if let Some(out) = &mut out {
                let given = self.byte.min(text.len())..(self.byte + here).min(text.len());
                out.extend_from_slice(&text.as_bytes()[given]);
            }
            n -= here;
            self.byte += here;
            if self.byte == *bytes {
                (self.at, self.byte) = (self.at + 1, 0);
            }
        }
    }

    /// Goes past `words` when they come next.
    fn begins(&mut self, words: &str) -> bool {
        let (mut ahead, mut next) = (self.clone(), Vec::new());
        ahead.pass(words.len(), Some(&mut next));
        let begins = next == words.as_bytes();
        if begins {
            *self = ahead;
        }
        begins
    }

    /// The count before a field.
    fn count(&mut self) -> Option<usize> {
        let mut count = 0usize;
        loop {
            let mut next = Vec::new();
            self.pass(1, Some(&mut next));
            match next.first()? {
                b':' => return Some(count),
                digit if digit.is_ascii_digit() => {
                    count = count.checked_mul(10)?.checked_add((digit - b'0').into())?;
                }
                _ => return None,
            }
        }
    }

    fn field(&mut self) -> Option<String> {
        let (count, mut field) = (self.count()?, Vec::new());
        self.pass(count, Some(&mut field));
        Some(String::from_utf8_lossy(&field).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Handed, OPENED, SCORE_BYTES};
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    /// Any text a harness hands, with the record's own words among them.
    fn text() -> impl Strategy<Value = String> {
        prop_oneof![
            "\\PC{0,30}",
            Just("[oneiron.exchange/1]\nexternal opened 3:".to_owned()),
            Just("\nlead text 4:done\nend 0:".to_owned()),
            Just(" \n".to_owned()),
            "[a-z見 ]{300,700}",
        ]
    }

    /// One thing the harness did: said a text, ran a tool, or was answered by it.
    fn part() -> impl Strategy<Value = Value> {
        let text = || text().prop_filter("a field", |text| !text.is_empty());
        prop_oneof![
            text().prop_map(|text| json!({"type": "text", "text": text})),
            text().prop_map(|text| {
                json!({"type": "tool_call", "id": "c", "name": "read", "input": {"x": text}})
            }),
            text().prop_map(|text| {
                json!({"type": "tool_result", "tool_call_id": "c", "content": text})
            }),
        ]
    }

    /// A turn of these texts as a page gives it that cuts each message to `limit` bytes.
    fn page(texts: &[String], limit: Option<usize>) -> Value {
        let messages = texts.iter().map(|text| {
            let mut shown = limit.map_or(text.len(), |limit| limit.min(text.len()));
            while !text.is_char_boundary(shown) {
                shown -= 1;
            }
            json!({"text": text[..shown], "bytes": text.len(), "shown": shown})
        });
        let messages: Vec<Value> = messages.collect();
        json!({"row": {"at": 1_798_000_000_123u64}, "messages": messages})
    }

    proptest! {
        /// Whatever a turn was asked and did, and however its record was split over the room's messages, its line gives
        /// the asks in short and the last text said, and no more than it may hold. Where a page cut the record, it says
        /// that the last text is not known.
        #[test]
        fn the_line_gives_the_asks_and_the_last_text_of_any_record(
            asked in text(),
            parts in prop::collection::vec(part(), 0..6),
            opened in any::<bool>(),
            piece in 60usize..900,
            limit in prop::option::of(1500usize..2500),
        ) {
            let event = json!({"asked": asked, "exchange_parts": parts}).to_string();
            let opening = format!("{OPENED}: 0 lines\nsession: s\n{ASKED}{asked}");
            let opening = opened.then_some(opening);
            let record = Handed::of(&event).recording(opening.as_deref(), "", "h / m");
            let mut texts: Vec<String> = opening.into_iter().collect();
            for part in &record {
                let letters: Vec<char> = part.chars().collect();
                texts.extend(letters.chunks(piece).map(|piece| piece.iter().collect::<String>()));
            }
            let turn = page(&texts, limit);
            let mut end = texts[usize::from(opened)..].iter();
            let cut = end.any(|text| limit.is_some_and(|limit| text.len() > limit));
            let last = parts.iter().filter_map(|part| part["text"].as_str());
            let last = last.filter(|text| !text.trim().is_empty()).next_back();
            let asks = match one_line(&asked, ASKED_SHOWN) {
                asks if asks.is_empty() => asks,
                asks => format!("{ASKED}{asks}; "),
            };
            let line = words(&turn, 400);
            let (head, said) = line.split_at(asks.len());
            prop_assert_eq!(head, asks);
            match last {
                _ if cut => prop_assert_eq!(said, NOT_KNOWN),
                None => prop_assert_eq!(said, SAID_NOTHING),
                Some(last) => {
                    let last = one_line(last, 1000);
                    let said = said.strip_prefix(SAID_LAST).unwrap();
                    let cut = said.strip_suffix("...").unwrap_or(said);
                    prop_assert!(said == last || (cut != said && last.starts_with(cut)));
                }
            }
            prop_assert!(line.chars().count() <= 403);
            prop_assert_eq!(moment(&turn), "2026-12-23T04:26:40Z");
        }

        /// All that the harness did stands in one message longer than the page's cut, in ASCII or in other letters:
        /// what it did first, a long result, then its last text. Of the turn as it was cut the line names no earlier
        /// text as the last, and does not say that there was none; of the turn read whole it gives the last. An end of
        /// before the record is one text: where it was cut, the line says the same.
        #[test]
        fn a_record_cut_before_its_last_text_never_names_an_earlier_text_as_said_last(
            first in prop::collection::vec(part(), 0..3),
            letter in prop_oneof![Just("a"), Just("見")],
            last in "[a-z見]{1,30}",
            opened in any::<bool>(),
            limit in 1500..=SCORE_BYTES,
        ) {
            let long = letter.repeat(SCORE_BYTES);
            let mut parts = first;
            parts.extend([
                json!({"type": "tool_call", "id": "c", "name": "read", "input": {}}),
                json!({"type": "tool_result", "tool_call_id": "c", "content": long}),
                json!({"type": "text", "text": last}),
            ]);
            let event = json!({"asked": "fold the ledger", "exchange_parts": parts}).to_string();
            let opening = format!("{OPENED}: 0 lines\nsession: s\n{ASKED}fold the ledger");
            let record = Handed::of(&event).recording(opened.then_some(&*opening), "", "h / m");
            let mut texts: Vec<String> = opened.then(|| opening.clone()).into_iter().collect();
            texts.extend([record[0].clone(), record[1..].concat()]);
            let known = format!("{ASKED}fold the ledger; {SAID_LAST}{last}");
            prop_assert_eq!(words(&page(&texts, None), 400), known);
            let not_known = format!("{ASKED}fold the ledger; {NOT_KNOWN}");
            prop_assert_eq!(words(&page(&texts, Some(limit)), 400), &*not_known);
            let older = [opening, format!("{DONE}{last} {long}")];
            prop_assert_eq!(words(&page(&older, Some(limit)), 400), not_known);
        }
    }

    /// A turn an end kept before there was a record gives the same, without the lines an end adds; a turn said in the
    /// room otherwise is shown as it was posted, its moment the vault's count.
    #[test]
    fn an_older_end_gives_the_same_and_the_rooms_talk_is_as_it_was_posted() {
        let turn = |texts: &[&str]| {
            let messages: Vec<Value> = texts.iter().map(|text| json!({"text": text})).collect();
            json!({"row": {"at": 60_000}, "messages": messages})
        };
        let seat = "\nwrote: plan n1\nseat end: h / m";
        let opening = format!("{OPENED}: 0 lines\nsession: s\n{ASKED}fold the ledger");
        let older = [
            turn(&[&opening, &format!("{DONE}Folded it.{seat}")]),
            turn(&[&format!("{ASKED}fold the ledger\n{DONE}Folded it.{seat}")]),
        ];
        for turn in older {
            assert_eq!(
                words(&turn, 400),
                "asked: fold the ledger; said last: Folded it."
            );
            assert_eq!(moment(&turn), "1970-01-01T00:01:00Z");
        }
        let talk = turn(&["The stones lie\nby the gate."]);
        assert_eq!(words(&talk, 400), "The stones lie by the gate.");
        assert_eq!(moment(&talk), "60000");
    }
}
