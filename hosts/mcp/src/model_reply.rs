//! THE MODEL VIEW OF A TOOL'S REPLY (row mcp-shows-vault-ids-for-models): a model reads and copies the vault's short
//! IDs (`pr12`) where a reply would hold full ones. The door alone knows them. A call told with `id_view` gets, beside
//! its `output`, the same output as a model reads it (`model_output`), written from the types of the verb's own form;
//! nothing here looks for an ID in a text, and an ID in a call goes to the door as the caller wrote it.
//!
//! A session has the model's view with nothing set (row mcp-and-start-show-the-model-view). Full IDs are for whoever
//! asks for them, by one of [`FULL_VIEWS`]: on the session's command line (`--reply-view`), else in
//! [`host_node::hook::REPLY_VIEW_VAR`]; one call names its own view in [`VIEW_FIELD`], beside its args.
//!
//! [`View::shown`] is the one place where a reply takes its view. It stands after the session's note of what the call
//! wrote, which needs the full ID, and before the reply's text, its structured copy and its parts, which are all made
//! of the one output it leaves.

use host_node::hook::FULL_VIEWS;
use serde_json::{Value, json};

/// The field of a tool's arguments, beside `args`, that names the view of this one reply. A field of that name inside
/// `args` is the verb's own.
pub(super) const VIEW_FIELD: &str = "view";

pub(super) const VIEW_HELP: &str = "IDs in replies are the vault's short IDs (like pr12): pass \
    them back as they are. \"view\": \"whole\" beside args gives full IDs in that one reply; \
    --reply-view whole gives them to the session.";

/// How a reply shows the vault's IDs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum View {
    /// Full IDs, for whoever asks for them.
    Whole,
    /// The door's short ID wherever a thing has one: what a session has when nothing names its view.
    #[default]
    Model,
}

impl View {
    /// The view that `word` names, on the command line, in the environment and in a call alike.
    pub(super) fn named(word: &str) -> Option<View> {
        if FULL_VIEWS.contains(&word) {
            return Some(View::Whole);
        }
        (word == View::Model.word()).then_some(View::Model)
    }

    pub(super) fn word(self) -> &'static str {
        match self {
            // Also what the start this server runs is told, so it is a word that start reads as full IDs.
            View::Whole => FULL_VIEWS[0],
            View::Model => "model",
        }
    }

    /// What a tool's schema says of [`VIEW_FIELD`].
    pub(super) fn schema() -> Value {
        json!({
            "type": "string",
            "enum": [View::Model.word(), FULL_VIEWS[0], FULL_VIEWS[1]],
            "description": VIEW_HELP,
        })
    }

    /// Only an omitted or null view inherits the session's choice.
    pub(super) fn of_call(self, named: Option<&Value>) -> Result<View, crate::Failed> {
        let Some(value) = named.filter(|value| !value.is_null()) else {
            return Ok(self);
        };
        value.as_str().and_then(View::named).ok_or_else(|| {
            let model = View::Model.word();
            let [whole, full] = FULL_VIEWS;
            (
                -32602,
                format!("`{VIEW_FIELD}` must be {model}, {whole} or {full}"),
            )
        })
    }

    /// What the params of a call say of the view: nothing for full IDs, so such a call is told as it always was.
    pub(super) fn asked(self) -> &'static str {
        match self {
            View::Whole => "",
            View::Model => ",\"id_view\":\"model\"",
        }
    }

    /// Only a model projection replaces `output` and names the `view` beside it. No reply keeps
    /// `model_output`. An answer with no projection (a held call or refusal) is shown as it came.
    pub(super) fn shown(self, mut answer: Value) -> Value {
        if let Some(result) = answer.get_mut("result").and_then(Value::as_object_mut) {
            let projected = result.remove("model_output").filter(|out| !out.is_null());
            if let (View::Model, Some(projected)) = (self, projected) {
                result.insert("output".into(), projected);
                result.insert(VIEW_FIELD.into(), View::Model.word().into());
            }
        }
        answer
    }
}

#[test]
fn mcp_reply_names_model_view_only_when_projected() {
    let whole = json!({"result": {"output": "original", "receipt": {"written": 0}}});
    let mut answer = whole.clone();
    answer["result"]["model_output"] = json!("nt5");
    let shown = View::Model.shown(answer.clone());
    let result = &shown["result"];
    assert_eq!(result["output"], "nt5");
    assert_eq!(result["view"], "model");
    assert!(result.get("model_output").is_none());

    let unchanged = whole.to_string();
    assert_eq!(View::Whole.shown(answer.clone()).to_string(), unchanged);
    answer["result"]["model_output"] = Value::Null;
    for view in [View::Whole, View::Model] {
        assert_eq!(view.shown(whole.clone()).to_string(), unchanged);
        assert_eq!(view.shown(answer.clone()).to_string(), unchanged);
    }
}
