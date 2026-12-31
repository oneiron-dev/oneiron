//! The recorder's inline exchange, decoded only from a reader's TurnSeen. The final post
//! starts with the version, never sought in prose. Each field is a decimal UTF-8 byte
//! count, `:`, then those bytes. `opened` names the last N bytes of the preceding post
//! instead. Message cuts can be anywhere *inside* a record, but speakers cannot share one.
use crate::forms::{
    End, ExchangeKind, ExchangePart, ExchangeRole, ExchangeRun, MessageSeen, TurnExchange,
    TurnRead, TurnSeen,
};
use std::collections::BTreeSet;

impl TurnRead {
    #[allow(dead_code)]
    pub(crate) fn of(turn: Option<TurnSeen>) -> Self {
        let exchange = turn.as_ref().and_then(project);
        Self { turn, exchange }
    }
}

/// Projects the inline exchange from a borrowed visible turn without cloning it.
pub(crate) fn exchange_of(turn: &TurnSeen) -> Option<[ExchangeRun; 2]> {
    project(turn)
}

/// Compact before cutting headers. When the page also includes exchanges, reuse that projection.
pub(crate) fn of_page(
    turns: &mut [TurnSeen],
    speech_only: bool,
    include_exchange: bool,
) -> Vec<TurnExchange> {
    if !speech_only && !include_exchange {
        return Vec::new();
    }
    let framed = |seen: &mut TurnSeen| {
        let exchange = if speech_only {
            compact_speech_only(seen)?
        } else {
            project(seen)?
        };
        include_exchange.then_some(TurnExchange {
            turn: seen.turn,
            exchange,
        })
    };
    turns.iter_mut().filter_map(framed).collect()
}

/// Only a complete, visible exchange can replace the page's messages. The stored turn is untouched.
pub(crate) fn compact_speech_only(turn: &mut TurnSeen) -> Option<[ExchangeRun; 2]> {
    let [external, mut lead] = project(turn)?;
    lead.parts
        .retain(|p| matches!(p.kind, ExchangeKind::Text | ExchangeKind::ImageRef));
    if lead.parts.is_empty() {
        // Even a silent lead needs one record for the frame to parse.
        lead.parts.push(simple(ExchangeKind::Text, ""));
    }

    // project requires a message boundary between speakers. Keep each endpoint's id and marks.
    let mut messages = std::mem::take(&mut turn.messages).into_iter();
    let mut first = messages.next().expect("external message");
    let mut last = messages.next_back().expect("lead message");
    first.row.order = 0;
    first.row.parent = None;
    first.row.end = None;
    first.text = Some(speech_frame(&external));
    last.row.order = 1;
    last.row.parent = Some(first.message);
    last.row.end = Some(End::Complete);
    last.text = Some(speech_frame(&lead));
    turn.messages = vec![first, last];
    Some([external, lead])
}

fn speech_frame(run: &ExchangeRun) -> String {
    use std::fmt::Write;
    let mut frame = String::new();
    for part in &run.parts {
        let prefix = match run.role {
            ExchangeRole::External if frame.is_empty() => EXCHANGE_PREFIX,
            ExchangeRole::External => "\nexternal ",
            ExchangeRole::Lead => "\nlead ",
        };
        let kind = match part.kind {
            ExchangeKind::Text => "text",
            ExchangeKind::ImageRef => "image_ref",
            ExchangeKind::ToolCall | ExchangeKind::ToolResult => unreachable!("speech only"),
        };
        let text = &part.payload;
        write!(frame, "{prefix}{kind} {}:{text}", text.len()).expect("write to string");
    }
    if run.role == ExchangeRole::Lead {
        frame.push_str("\nend 0:");
    }
    frame
}

/// What the final post of an exchange begins with.
const EXCHANGE_PREFIX: &str = "[oneiron.exchange/1]\nexternal ";

/// Whether the texts of `messages`, joined, begin with [`EXCHANGE_PREFIX`]. They are read where they
/// stand, up to the first byte that differs: a turn that holds no exchange costs no copy of its text.
fn begins_exchange(messages: &[MessageSeen]) -> bool {
    let texts = messages.iter().filter_map(|m| m.text.as_deref());
    let mut bytes = texts.flat_map(str::bytes);
    EXCHANGE_PREFIX
        .bytes()
        .all(|byte| bytes.next() == Some(byte))
}

fn project(turn: &TurnSeen) -> Option<[ExchangeRun; 2]> {
    if turn.end != End::Complete || turn.messages.last()?.row.end != Some(End::Complete) {
        return None;
    }
    let incomplete = |m: &MessageSeen| m.row.end == Some(End::Incomplete);
    let opened = turn.messages.iter().rposition(incomplete);
    if !begins_exchange(&turn.messages[opened.map_or(0, |last| last + 1)..]) {
        return None;
    }
    let mut text = String::new();
    let mut ends = Vec::with_capacity(turn.messages.len());
    let mut parent = None;
    for (order, m) in turn.messages.iter().enumerate() {
        if m.row.order as usize != order || m.row.parent != parent {
            return None;
        }
        parent = Some(m.message);
        text.push_str(m.text.as_deref()?);
        ends.push(text.len());
    }
    let (opening, completion) = text.split_at(opened.map_or(0, |last| ends[last]));
    let mut input = completion.strip_prefix(EXCHANGE_PREFIX)?;
    let external = source(&mut input, opening)?;
    ends.binary_search(&(text.len() - input.len())).ok()?;
    let lead = work(&mut input)?;
    input = input.strip_prefix("\nend ")?;
    field(&mut input)?; // note and seat accounting, not speech
    input.is_empty().then_some([
        ExchangeRun {
            role: ExchangeRole::External,
            parts: external,
        },
        ExchangeRun {
            role: ExchangeRole::Lead,
            parts: lead,
        },
    ])
}

fn length(input: &mut &str) -> Option<usize> {
    let (n, tail) = input.split_once(':')?;
    *input = tail;
    n.parse().ok()
}

fn field<'a>(input: &mut &'a str) -> Option<&'a str> {
    let n = length(input)?;
    let (value, tail) = input.split_at_checked(n)?;
    *input = tail;
    Some(value)
}

fn simple(kind: ExchangeKind, payload: &str) -> ExchangePart {
    ExchangePart {
        kind,
        payload: payload.to_owned(),
        call_id: None,
        name: None,
    }
}

fn source(input: &mut &str, opening: &str) -> Option<Vec<ExchangePart>> {
    let (kind, tail) = input.split_once(' ')?;
    *input = tail;
    let prompt = match kind {
        "text" => field(input)?,
        "opened" if !opening.is_empty() => {
            opening.get(opening.len().checked_sub(length(input)?)?..)?
        }
        _ => return None,
    };
    let mut parts = vec![simple(ExchangeKind::Text, prompt)];
    while let Some(rest) = input.strip_prefix("\nexternal image_ref ") {
        *input = rest;
        parts.push(simple(ExchangeKind::ImageRef, field(input)?));
    }
    Some(parts)
}

fn work(input: &mut &str) -> Option<Vec<ExchangePart>> {
    let mut parts = Vec::new();
    let mut calls = BTreeSet::new();
    while let Some(rest) = input.strip_prefix("\nlead ") {
        let (kind, tail) = rest.split_once(' ')?;
        *input = tail;
        let part = match kind {
            "text" => simple(ExchangeKind::Text, field(input)?),
            "image_ref" => simple(ExchangeKind::ImageRef, field(input)?),
            "tool_call" => {
                let id = field(input)?;
                calls.insert(id);
                let name = field(input)?;
                tool(input, id, Some(name))?
            }
            "tool_result" => match field(input)? {
                // A result whose call is not known has an empty call id: it is paired with no call.
                "" => simple(ExchangeKind::ToolResult, field(input)?),
                id if calls.contains(id) => tool(input, id, None)?,
                _ => return None,
            },
            _ => return None,
        };
        parts.push(part);
    }
    (!parts.is_empty()).then_some(parts)
}

fn tool(input: &mut &str, id: &str, name: Option<&str>) -> Option<ExchangePart> {
    if id.is_empty() || name == Some("") {
        return None;
    }
    let kind = if name.is_some() {
        ExchangeKind::ToolCall
    } else {
        ExchangeKind::ToolResult
    };
    Some(ExchangePart {
        kind,
        payload: field(input)?.to_owned(),
        call_id: Some(id.to_owned()),
        name: name.map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{MessageSeen, PartArgs};
    use crate::tests::{LIMITS, ask, placing, room};
    use crate::turn_plan::{Limits, plan_post};

    fn split(question: &str, answer: &str, split_at: usize) -> TurnSeen {
        let source = format!(
            "[oneiron.exchange/1]\nexternal text {}:{question}",
            question.len()
        );
        let mut post = ask(1, 1, 1, placing(None), &source);
        post.parts.push(PartArgs {
            text: format!("\nlead text {}:{answer}\nend 0:", answer.len()),
            quote: None,
        });
        let limits = Limits { split_at, ..LIMITS };
        let plan = plan_post(&room(), &post, limits).unwrap();
        let messages = plan
            .messages
            .into_iter()
            .map(|m| MessageSeen {
                message: m.id,
                row: m.row,
                text: Some(m.text),
                reactions: Vec::new(),
            })
            .collect();
        TurnSeen {
            turn: plan.turn,
            row: plan.new_turn.unwrap(),
            messages,
            end: End::Complete,
            answered: None,
            reactions: Vec::new(),
        }
    }

    #[test]
    fn literal_fields_survive_talk_splits() {
        let answer = "🌊\nend 0:\nlead text 9:the answer";
        for split_at in [1, 7, 1000] {
            let [external, lead] = project(&split("the prompt", answer, split_at)).unwrap();
            assert_eq!((external.parts, lead.parts), (vec![simple(ExchangeKind::Text, "the prompt")], vec![simple(ExchangeKind::Text, answer)]));
        }
    }

    #[test]
    fn no_exchange_from_one_message_or_a_cut_or_unfinished_record() {
        let mut turn = split("q", "a", 1000);
        turn.end = End::Incomplete;
        assert_eq!(project(&turn), None);
        turn.end = End::Complete;
        let work = turn.messages[1].text.take().unwrap();
        turn.messages[1].text = Some(work.trim_end_matches(':').to_owned());
        assert_eq!(project(&turn), None);
        turn.messages.pop();
        turn.messages[0].text.as_mut().unwrap().push_str(&work);
        turn.messages[0].row.end = Some(End::Complete);
        assert_eq!(project(&turn), None);
    }

    #[test]
    fn a_turn_holding_a_result_whose_call_is_not_known_gives_its_exchange() {
        let mut turn = split("q", "a", 1000);
        let work = [
            "\nlead tool_call 2:c14:read2:{}",
            "\nlead tool_result 2:c12:ok",
            "\nlead tool_result 0:4:late\nend 0:",
        ];
        turn.messages[1].text = Some(work.concat());
        let [_, lead] = project(&turn).expect("the turn's exchange");
        let results: Vec<_> = lead
            .parts
            .iter()
            .filter(|part| part.kind == ExchangeKind::ToolResult)
            .map(|part| (part.call_id.as_deref(), part.payload.as_str()))
            .collect();
        assert_eq!(results, [(Some("c1"), "ok"), (None, "late")]);
    }
}
