//! How one import's answer is shown to the guest. A third argument, "model",
//! asks for the model view, and the projector the host hands the fence writes
//! it. The view selects display only: the verb, its arguments and the answer's
//! bytes are the same in both.

use core_base::register::Name;
use serde::Deserialize;
use serde_json::{Value, value::RawValue};

/// Writes a typed answer of a verb as the model reads it. `None`: the answer is
/// not one it types, and the guest gets its raw JSON or text; the form that an
/// ordinary call reads it by is not tried.
pub type Project = dyn Fn(&Name, &[u8]) -> Option<Value> + Send + Sync;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum View {
    /// A call that reaches the loader without a model request.
    #[default]
    Whole,
    Model,
}

/// Code Mode emits its view on the generated callers, before opening the
/// program's scope. A view requested inside the program is local to that call.
pub(super) fn model_ids(source: &str) -> bool {
    let Some((prelude, _)) = source.split_once("__codeModePreamble =") else {
        return false;
    };
    prelude.lines().any(|line| {
        line.split_once("__callVerb(")
            .is_some_and(|(_, call)| call.contains(r#", "model")"#) || call.contains(", 'model')"))
    })
}

/// What runnerCall carries in: `[verb, input]`, or `[verb, input, "model"]`.
#[derive(Deserialize)]
pub(super) struct Call<'a>(
    pub String,
    #[serde(borrow)] pub &'a RawValue,
    #[serde(default)] pub View,
);
