//! The reply's rows written in a form a reader takes. `txt`, `md` and `json` are written here; the other five
//! forms (`toon`, `yaml` and the three provider message forms) are not written by this build: asked for, the call
//! is refused and says so.

use super::refused;
use crate::forms::Served;
use crate::reply_presentation::ReplyForm;
use crate::words;
use core_pack_api::base::register::Refusal;

pub fn rows_in_form(form: ReplyForm, rows: &[Served]) -> Result<String, Refusal> {
    let mut out = String::new();
    match form {
        ReplyForm::Plaintext => {
            for (n, row) in rows.iter().enumerate() {
                out.push_str(&format!("{}. [{}] {}\n", n + 1, row.kind, row.text));
            }
        }
        ReplyForm::Markdown => {
            for row in rows {
                out.push_str(&format!("- **{}** {}\n", row.kind, row.text.replace('\n', " ")));
            }
        }
        // Old `serialize/json_format.rs`: one array of rows by kind, each row its id, score and words.
        ReplyForm::Json => {
            let mut by_kind = serde_json::Map::new();
            for row in rows {
                let id: String = row.key.key.iter().map(|byte| format!("{byte:02x}")).collect();
                let mut item = serde_json::Map::new();
                item.insert("id".into(), format!("{}/{id}", row.key.table).into());
                if let Some(score) = serde_json::Number::from_f64(f64::from(row.score)) {
                    item.insert("score".into(), score.into());
                }
                item.insert("text".into(), row.text.clone().into());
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
