//! The pure rules of the composing. Port of the old `dreamer_consolidation/scope_summary_attempt/output.rs`: the
//! records are shown under call-local labels `T1`, `T2`, ... minted for the call; the reply is
//! `{lines: [{text, turn_refs}], keep}`, each line citing the records it came from by those labels, read back
//! through the call's labels and never by an id the model wrote.

use serde::Deserialize;

/// The most bytes of a reply this pack reads: a ceiling in code over what the writer answered, no policy.
pub const REPLY_CEILING: usize = 16 * 1024 * 1024;

/// The label a call shows the record at `index` under.
pub fn label(index: usize) -> String {
    format!("T{}", index + 1)
}

/// The record a label stands for, among `shown` records: only a label this call minted.
pub fn resolve(label: &str, shown: usize) -> Option<usize> {
    let number = label.strip_prefix('T')?;
    if number.is_empty() || number.starts_with('0') || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: usize = number.parse().ok()?;
    (1..=shown).contains(&n).then(|| n - 1)
}

/// The typed output contract of a summary call (JSON schema text).
pub fn schema() -> String {
    r#"{"type":"object","additionalProperties":false,"required":["lines","keep"],"properties":{"lines":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["text","turn_refs"],"properties":{"text":{"type":"string"},"turn_refs":{"type":"array","items":{"type":"string"}}}}},"keep":{"type":"string"}}}"#.to_string()
}

/// The user part of a call: the purpose, the keep line first when there is one, then each record under its label.
pub fn user_text(purpose: &str, keep: &str, records: &[&str]) -> String {
    let mut text = format!("Purpose: {purpose}\n");
    if !keep.trim().is_empty() {
        text.push_str(&format!("Keep first: {keep}\n"));
    }
    for (i, record) in records.iter().enumerate() {
        text.push_str(&format!("\n[{}] {}\n", label(i), record));
    }
    text
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    lines: Vec<ReplyLine>,
    keep: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyLine {
    text: String,
    turn_refs: Vec<String>,
}

/// One line of a composed summary: its range in the text (Unicode scalars) and the records it cites, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub cited: Vec<usize>,
}

/// A summary as composed: its text, rendered once from its lines, the writer's keep, and each line's sources.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Composition {
    pub text: String,
    pub keep: String,
    pub lines: Vec<Line>,
}

/// The reply's summary, or the reason it is none. Each line is one line of words that are not blank, citing at
/// least one record, each once, by a label of this call. The lines join with a newline; each one's range counts
/// Unicode scalars in the text so joined. An empty summary is none.
pub fn read_reply(reply: &str, shown: usize) -> Result<Composition, &'static str> {
    if reply.len() > REPLY_CEILING {
        return Err("the writer's reply is longer than the ceiling this pack reads");
    }
    let reply: Reply = serde_json::from_str(reply.trim()).map_err(|_| "the writer wrote an invalid summary/keep result")?;
    let mut text = String::new();
    let mut scalars = 0usize;
    let mut lines = Vec::with_capacity(reply.lines.len());
    for line in &reply.lines {
        let words = line.text.trim();
        if words.is_empty() {
            return Err("the writer wrote a blank summary line");
        }
        if words.chars().any(is_line_break) {
            return Err("the writer wrote a summary line that breaks");
        }
        let cited = cited(&line.turn_refs, shown)?;
        if !text.is_empty() {
            text.push('\n');
            scalars += 1;
        }
        let start = scalars;
        text.push_str(words);
        scalars += words.chars().count();
        lines.push(Line { start, end: scalars, cited });
    }
    if text.is_empty() {
        return Err("the writer wrote an empty summary");
    }
    Ok(Composition { text, keep: reply.keep, lines })
}

/// The records one line cites: at least one, each once, each by a label its call showed.
fn cited(labels: &[String], shown: usize) -> Result<Vec<usize>, &'static str> {
    if labels.is_empty() {
        return Err("a summary line cites no record");
    }
    let mut cited = Vec::with_capacity(labels.len());
    for label in labels {
        let index = resolve(label, shown).ok_or("a summary line cites a record its call did not show")?;
        if cited.contains(&index) {
            return Err("a summary line cites a record twice");
        }
        cited.push(index);
    }
    Ok(cited)
}

/// A line break as the old check counted it: every char Unicode calls a line or paragraph break.
fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}
