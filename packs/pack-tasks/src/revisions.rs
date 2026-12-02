//! The brief of a task as the TEXT DOCUMENT of its entity: one block for each revision, the newest last. The words
//! of a brief sit in that document and nowhere else, so Memory's erase of the task takes every revision; an earlier
//! brief is read back by its number from the same text. Pure: values in, values out.
// PORTED FROM crates/oneiron/src/task_verb/brief.rs and brief_history.rs @ fc850abbb26 (the rule "a brief is revised
// and the earlier ones are kept by revision"; the pins and the store of the old files are Memory's document now)

use crate::forms::Brief;

/// The line that opens a revision's block. No line of a brief's own starts with `#`: each starts with a field's name.
const OPENS: &str = "#revision ";

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r")
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next() {
            Some('n') => '\n',
            Some('r') => '\r',
            Some(other) => other,
            None => '\\',
        });
    }
    out
}

/// The block of one revision: its number, then one line for each part of the brief that holds something (a list
/// one line for each item). Appended to the document that holds the revisions before it.
pub fn block(number: u32, brief: &Brief) -> String {
    let mut out = format!("{OPENS}{number}\n");
    let mut line = |name: &str, value: &str| out.push_str(&format!("{name}\t{}\n", escaped(value)));
    for (name, value) in [("objective", &brief.objective), ("intent", &brief.intent)] {
        if !value.is_empty() {
            line(name, value);
        }
    }
    for (name, list) in [("limits", &brief.limits), ("read_first", &brief.read_first), ("done_means", &brief.done_means), ("ask_when", &brief.ask_when)] {
        for item in list {
            line(name, item);
        }
    }
    out
}

/// Every revision the document holds, the first one first. A line that is no part of a brief is skipped.
pub fn read(document: &str) -> Vec<Brief> {
    let mut briefs: Vec<Brief> = Vec::new();
    for line in document.lines() {
        if line.starts_with(OPENS) {
            briefs.push(Brief::default());
            continue;
        }
        let (Some(brief), Some((name, value))) = (briefs.last_mut(), line.split_once('\t')) else { continue };
        let value = unescaped(value);
        match name {
            "objective" => brief.objective = value,
            "intent" => brief.intent = value,
            "limits" => brief.limits.push(value),
            "read_first" => brief.read_first.push(value),
            "done_means" => brief.done_means.push(value),
            "ask_when" => brief.ask_when.push(value),
            _ => {}
        }
    }
    briefs
}
