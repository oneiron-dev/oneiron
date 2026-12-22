//! The sources of `codemode.view` (`pack-code-mode`) in JSON: a question's arguments are written in the form of the
//! verb it names, and its rows are shown in that verb's form, as in a call of that verb by itself. What a block
//! ended with is shown as the text it is.

use super::{Forms, NotTheForm};
use core_base::register::Name;
use serde_json::{Value, json};

const VIEW: &str = "codemode.view";
/// Its input form.
const VIEW_FORM: &str = "codemode.form.view";

const SAYS: &str = "The `args` of a Question are the JSON that the verb it names takes when it is \
    called by itself, or the bytes of that verb's input form as a list of numbers.";

/// `schema`, the fields of the form `form`, with what is said of it here; any other form's as it came.
pub(super) fn annotated(form: &Name, mut schema: Value) -> Value {
    if form.as_str() == VIEW_FORM {
        schema["description"] = json!(SAYS);
    }
    schema
}

/// The sources in a call or an answer of `codemode.view`; none in any other verb's.
fn sources<'a>(verb: &Name, value: &'a mut Value) -> impl Iterator<Item = &'a mut Value> {
    let value = (verb.as_str() == VIEW).then_some(value);
    let sources = value.and_then(|value| value.get_mut("sources")?.as_array_mut());
    sources.into_iter().flatten()
}

fn verb_of(source: &Value) -> Option<Name> {
    Name::parse(source.get("verb")?.as_str()?).ok()
}

fn output_of(state: &Value) -> Option<Vec<u8>> {
    serde_json::from_value(state.get("output")?.clone()).ok()
}

impl Forms {
    /// Writes out the arguments of each question in `args`, the JSON of a call of `verb`, as the bytes of the
    /// question's own verb. A list stays: it is those bytes. So does what this host has no form line for, which the
    /// view's form then refuses.
    pub(super) fn questions_written_out(
        &self,
        verb: &Name,
        args: &mut Value,
        model: bool,
    ) -> Result<(), NotTheForm> {
        for source in sources(verb, args) {
            let Some(question) = source.get_mut("Question") else {
                continue;
            };
            let named = verb_of(question);
            let asked = question.get_mut("args").filter(|asked| !asked.is_array());
            let (Some(named), Some(asked)) = (named, asked) else {
                continue;
            };
            if let Some(bytes) = self.args_in_view(&named, &asked.to_string(), None, model) {
                *asked = bytes?.into();
            }
        }
        Ok(())
    }

    /// Shows each source in `answer`, the JSON of an answer of `verb`: rows as `shown` gives their verb's answer, a
    /// block's output as text. Bytes that are neither stay the list they are.
    pub(super) fn show_sources(
        &self,
        verb: &Name,
        answer: &mut Value,
        shown: fn(&Forms, &Name, &[u8]) -> Option<Value>,
    ) {
        for state in sources(verb, answer).filter_map(|source| source.get_mut("state")) {
            if let Some(rows) = state.get_mut("Rows") {
                let read = verb_of(rows).zip(output_of(rows));
                if let Some(typed) = read.and_then(|(verb, output)| shown(self, &verb, &output)) {
                    rows["output"] = typed;
                }
            } else if let Some(ran) = state.get_mut("Ran")
                && let Some(Ok(text)) = output_of(ran).map(String::from_utf8)
            {
                ran["output"] = text.into();
            }
        }
    }
}
