//! The reply's rows written in a form a reader takes. `txt` and `md` are written here; the other six forms
//! (`toon`, `json`, `yaml` and the three provider message forms) are not written by this build: asked for, the
//! call is refused and says so.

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
        other => return Err(refused(words::INPUT_REFUSED, format!("the form {other:?} is not written by this build of recall; ask for txt or md"))),
    }
    Ok(out)
}
