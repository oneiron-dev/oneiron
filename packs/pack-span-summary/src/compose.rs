//! The pure rules of the composing. Port of the old `dreamer_consolidation/scope_summary_attempt/output.rs` and
//! `durable_labels.rs`: the records are shown under call-local labels `T1`, `T2`, ... minted for the call; the reply
//! is `{lines: [{text, turn_refs}], keep}`, each line citing the records it came from by those labels, read back
//! through the call's labels and never by an id the model wrote; a label written inside a line's words becomes the
//! durable name of its record before the text lands (the old FIX 10359).

use serde::Deserialize;
use std::collections::BTreeSet;

/// The most bytes of a reply this pack reads: a ceiling in code over what the writer answered, no policy.
pub const REPLY_CEILING: usize = 16 * 1024 * 1024;

/// The most bytes of records one call of the writer is shown: a ceiling in code that keeps a span from going whole
/// into one paid call, no policy. A span past it is refused until a span is read in parts (NOT DONE).
pub const SPAN_TEXT_CEILING: usize = 4 * 1024 * 1024;

/// True when the records' words together pass [`SPAN_TEXT_CEILING`].
pub fn passes_text_ceiling<'a>(texts: impl IntoIterator<Item = &'a str>) -> bool {
    texts.into_iter().map(str::len).sum::<usize>() > SPAN_TEXT_CEILING
}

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
    /// Read so that the reply is the whole contract; the writer's own keep line is not stored (NOT DONE).
    #[allow(dead_code)]
    keep: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyLine {
    text: String,
    turn_refs: Vec<String>,
}

/// `text` with every label of this call that it writes as a whole word replaced by the durable name of the record
/// the label stood for (`names`, in the order shown); every other byte stays as the writer wrote it. A label means
/// nothing once its call is over: none reaches a stored text (the old FIX 10359).
pub fn durable(text: &str, names: &[String]) -> String {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let word = &rest[..rest.find(|c: char| !is_word(c)).unwrap_or(rest.len())];
        if word.is_empty() {
            out.push(first);
            rest = &rest[first.len_utf8()..];
        } else {
            out.push_str(resolve(word, names.len()).map_or(word, |i| names[i].as_str()));
            rest = &rest[word.len()..];
        }
    }
    out
}

/// The reply's summary as it lands, or the reason it is none. Each line is one line of words that are not blank,
/// citing at least one record, each once, by a label of this call; its words are written in durable names
/// ([`durable`]; `names` holds one per record shown). The lines join with a newline. An empty summary is none.
pub fn read_reply(reply: &str, names: &[String]) -> Result<String, &'static str> {
    if reply.len() > REPLY_CEILING {
        return Err("the writer's reply is longer than the ceiling this pack reads");
    }
    let reply: Reply = serde_json::from_str(reply.trim()).map_err(|_| "the writer wrote an invalid summary/keep result")?;
    let mut text = String::new();
    for line in &reply.lines {
        let words = line.text.trim();
        if words.is_empty() {
            return Err("the writer wrote a blank summary line");
        }
        if words.chars().any(is_line_break) {
            return Err("the writer wrote a summary line that breaks");
        }
        cited(&line.turn_refs, names.len())?;
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&durable(words, names));
    }
    if text.is_empty() {
        return Err("the writer wrote an empty summary");
    }
    Ok(text)
}

/// The records one line cites: at least one, each once, each by a label its call showed. The writer chose how
/// many: each is looked up in a set, not in a list.
fn cited(labels: &[String], shown: usize) -> Result<(), &'static str> {
    if labels.is_empty() {
        return Err("a summary line cites no record");
    }
    let mut cited = BTreeSet::new();
    for label in labels {
        let index = resolve(label, shown).ok_or("a summary line cites a record its call did not show")?;
        if !cited.insert(index) {
            return Err("a summary line cites a record twice");
        }
    }
    Ok(())
}

/// A line break as the old check counted it: every char Unicode calls a line or paragraph break.
fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}
