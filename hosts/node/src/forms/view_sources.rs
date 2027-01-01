//! The sources of `codemode.view` (`pack-code-mode`) in JSON: a question's arguments are written in the form of the
//! verb it names, and its rows are shown in that verb's form, as in a call of that verb by itself. What a block
//! ended with is shown as the text it is.
//!
//! The questions of a start in an answer of `board.frame.peek` (`pack-context-board`) are shown the same way: what a
//! read answered in that read's own form, the words of a block and of its program as text.
//!
//! So are the reads of a view in an answer of `lens.render` (`pack-lens`): what each read answered the viewer, in the
//! form of that read's own verb. A read that has no output (refused, or waiting) stays as it is.

use super::{Forms, NotTheForm};
use core_base::register::Name;
use serde_json::{Value, json};

const VIEW: &str = "codemode.view";
/// Its input form.
const VIEW_FORM: &str = "codemode.form.view";
const PEEK: &str = "board.frame.peek";
const RENDER: &str = "lens.render";

pub(super) fn has_sources(verb: &Name) -> bool {
    matches!(verb.as_str(), VIEW | PEEK | RENDER)
}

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

/// The questions of a start in an answer of `board.frame.peek`; none in any other verb's.
fn slots<'a>(verb: &Name, answer: &'a mut Value) -> impl Iterator<Item = &'a mut Value> {
    let answer = (verb.as_str() == PEEK).then_some(answer);
    let slots = answer.and_then(|answer| answer.pointer_mut("/view/start/slots")?.as_array_mut());
    slots.into_iter().flatten()
}

/// The reads of a view in an answer of `lens.render`; none in any other verb's.
fn reads<'a>(verb: &Name, answer: &'a mut Value) -> impl Iterator<Item = &'a mut Value> {
    let answer = (verb.as_str() == RENDER).then_some(answer);
    let reads = answer.and_then(|answer| answer.get_mut("reads")?.as_array_mut());
    reads.into_iter().flatten()
}

fn verb_of(source: &Value) -> Option<Name> {
    Name::parse(source.get("verb")?.as_str()?).ok()
}

fn output_of(state: &Value) -> Option<Vec<u8>> {
    let items = state.get("output")?.as_array()?;
    let mut bytes = Vec::with_capacity(items.len());
    for item in items {
        bytes.push(u8::try_from(item.as_u64()?).ok()?);
    }
    Some(bytes)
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

    /// Shows each source in `answer`, the JSON of an answer of `verb`, each question of a start and each read of a
    /// view: rows as `shown` gives their verb's answer, a block's output as text. Bytes that are neither stay the list
    /// they are.
    pub(super) fn show_sources(
        &self,
        verb: &Name,
        answer: &mut Value,
        shown: fn(&Forms, &Name, &[u8]) -> Option<Value>,
    ) {
        for state in sources(verb, answer).filter_map(|source| source.get_mut("state")) {
            if let Some(rows) = state.get_mut("Rows") {
                self.show_read(rows, shown);
            } else if let Some(ran) = state.get_mut("Ran")
                && let Some(Ok(text)) = output_of(ran).map(String::from_utf8)
            {
                ran["output"] = text.into();
            }
        }
        for read in reads(verb, answer) {
            self.show_read(read, shown);
        }
        for slot in slots(verb, answer) {
            // A question that was not answered has no bytes at all, and stays so.
            let Some(output) = output_of(slot).filter(|output| !output.is_empty()) else {
                continue;
            };
            let written = match slot["read"].as_str().map(Name::parse) {
                None => String::from_utf8(output).ok().map(Value::from),
                Some(Ok(read)) => shown(self, &read, &output),
                Some(Err(_)) => None,
            };
            if let Some(written) = written {
                slot["output"] = written;
            }
        }
    }

    /// Writes the `output` of `read`, the bytes that the verb it names answered, as `shown` gives that verb's answer.
    /// Bytes that `shown` gives nothing for stay the list they are, and a read with no output stays as it is.
    fn show_read(&self, read: &mut Value, shown: fn(&Forms, &Name, &[u8]) -> Option<Value>) {
        let Some(verb) = verb_of(read) else {
            return;
        };
        let Some(output) = output_of(read) else {
            return;
        };
        if let Some(typed) = shown(self, &verb, &output) {
            read["output"] = typed;
        }
    }
}
