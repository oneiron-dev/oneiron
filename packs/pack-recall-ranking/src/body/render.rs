//! The reply's rows written in a form a reader takes. `txt`, `md` and `json` are written here; the other five
//! forms (`toon`, `yaml` and the three provider message forms) are not written by this build: asked for, the call
//! is refused and says so. A row served as a passage is marked as one; a whole row is written with no mark.

use super::refused;
use super::step::reference_of;
use crate::forms::{Served, ServedText};
use crate::reply_presentation::ReplyForm;
use crate::words;
use core_pack_api::base::register::Refusal;

pub fn rows_in_form(form: ReplyForm, rows: &[Served], texts: &[ServedText]) -> Result<String, Refusal> {
    let mut out = String::new();
    let rows = rows.iter().zip(texts);
    let mark = |text: &ServedText, passage| if *text == ServedText::Whole { "" } else { passage };
    match form {
        ReplyForm::Plaintext => {
            for (n, (row, text)) in rows.enumerate() {
                let mark = mark(text, ", passage");
                out.push_str(&format!("{}. [{}{mark}] {}\n", n + 1, row.kind, row.text));
            }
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
                if let serde_json::Value::Array(items) = group {
                    items.push(item.into());
                }
            }
            out = serde_json::Value::Object(by_kind).to_string();
        }
        other => return Err(refused(words::INPUT_REFUSED, format!("the form {other:?} is not written by this build of recall; ask for txt, md or json"))),
    }
    Ok(out)
}
