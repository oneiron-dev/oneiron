//! The reply's rows written in the reader's form. A row served as a passage is marked as one.
//! Provider messages carry the same numbered text as `txt`, as user data, never instructions.

use super::step::reference_of;
use crate::forms::{Served, ServedText};
use crate::reply_presentation::ReplyForm;
use serde_json::json;
use std::fmt::Write;

pub fn rows_in_form(form: ReplyForm, rows: &[Served], texts: &[ServedText]) -> String {
    let mut out = String::new();
    let rows = rows.iter().zip(texts);
    let mark = |text: &ServedText, passage| if *text == ServedText::Whole { "" } else { passage };
    match form {
        ReplyForm::Plaintext
        | ReplyForm::OpenaiCompat
        | ReplyForm::AnthropicMessages
        | ReplyForm::Gemini => {
            for (n, (row, text)) in rows.enumerate() {
                let mark = mark(text, ", passage");
                out.push_str(&format!("{}. [{}{mark}] {}\n", n + 1, row.kind, row.text));
            }
            return match form {
                ReplyForm::OpenaiCompat => {
                    json!({"messages": [{"role": "user", "content": out}]}).to_string()
                }
                ReplyForm::AnthropicMessages => {
                    let content = json!([{"type": "text", "text": out}]);
                    json!({"messages": [{"role": "user", "content": content}]}).to_string()
                }
                ReplyForm::Gemini => {
                    json!({"contents": [{"role": "user", "parts": [{"text": out}]}]}).to_string()
                }
                _ => out,
            };
        }
        ReplyForm::Markdown => {
            for (row, text) in rows {
                let (mark, words) = (mark(text, " (passage)"), row.text.replace('\n', " "));
                out.push_str(&format!("- **{}**{mark} {words}\n", row.kind));
            }
        }
        // Old `serialize/json_format.rs`: one array of rows by kind, each row its id, score and words; a passage also
        // names what opens the whole.
        ReplyForm::Json => {
            let mut by_kind = serde_json::Map::new();
            for (row, text) in rows {
                let mut item = serde_json::Map::new();
                item.insert("id".into(), reference_of(&row.key).into());
                if let Some(score) = serde_json::Number::from_f64(f64::from(row.score)) {
                    item.insert("score".into(), score.into());
                }
                item.insert("text".into(), row.text.clone().into());
                if let ServedText::Passage { whole } = text {
                    item.insert("whole".into(), whole.clone().into());
                }
                let group = by_kind.entry(row.kind.as_str().to_owned()).or_insert_with(|| serde_json::Value::Array(Vec::new()));
                group.as_array_mut().expect("groups are arrays").push(item.into());
            }
            out = serde_json::Value::Object(by_kind).to_string();
        }
        ReplyForm::Toon | ReplyForm::Yaml => {
            let toon = form == ReplyForm::Toon;
            if rows.len() == 0 {
                return String::from(if toon { "rows[0]:\n" } else { "rows: []\n" });
            }
            if toon {
                writeln!(out, "rows[{}]{{id,kind,score,whole,text}}:", rows.len()).unwrap();
            } else {
                out.push_str("rows:\n");
            }
            for (row, text) in rows {
                let id = quoted(&reference_of(&row.key), form);
                let kind = quoted(row.kind.as_str(), form);
                let score = serde_json::Value::from(row.score);
                let whole = match text {
                    ServedText::Whole => None,
                    ServedText::Passage { whole } => Some(quoted(whole, form)),
                };
                let words = quoted(&row.text, form);
                if toon {
                    let whole = whole.as_deref().unwrap_or("null");
                    writeln!(out, "  {id},{kind},{score},{whole},{words}").unwrap();
                } else {
                    writeln!(out, "  - id: {id}\n    kind: {kind}\n    score: {score}").unwrap();
                    if let Some(whole) = whole {
                        writeln!(out, "    whole: {whole}").unwrap();
                    }
                    writeln!(out, "    text: {words}").unwrap();
                }
            }
        }
    }
    out
}

/// Quote even strings that look like numbers, booleans or null. TOON uses the five short
/// escapes; YAML's double-quoted scalars must also escape controls and Unicode line breaks.
fn quoted(text: &str, form: ReplyForm) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ if form == ReplyForm::Yaml
                && (ch.is_control()
                    || matches!(
                        ch,
                        '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}'
                    )) =>
            {
                write!(out, "\\u{:04x}", ch as u32).unwrap();
            }
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}
