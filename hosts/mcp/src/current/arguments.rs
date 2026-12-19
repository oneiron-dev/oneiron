//! The raw call of revision 2026-07-28: `params.name` a text and `params.arguments`, when given, an object, read off
//! the line byte for byte, so that the one call path gets the args exactly as the client wrote them (their keys in
//! their order, their numbers as written), as the legacy server gives them.

use super::{Refusal, Request};
use crate::{CallParams, kind};
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

/// A request's line, its params as they came.
#[derive(Deserialize)]
struct Line<'a> {
    #[serde(borrow)]
    params: &'a RawValue,
}

/// A call's params, its arguments as they came.
#[derive(Deserialize)]
struct Params<'a> {
    #[serde(borrow, default)]
    arguments: Option<&'a RawValue>,
}

/// The call `request` makes: the tool's name and its arguments as they came on the line. Params that are no call of
/// this revision are -32602, naming the field: a name that is no text, arguments that are no object.
pub(super) fn prepared(request: &Request) -> Result<CallParams, Refusal> {
    let name = match request.params.get("name") {
        Some(Value::String(name)) => name.clone(),
        Some(other) => {
            return Err(Refusal::Params(format!(
                "params.name is {}: a tool's name is a text",
                kind(other)
            )));
        }
        None => {
            return Err(Refusal::Params(
                "params.name is missing: tools/call names the tool it calls".into(),
            ));
        }
    };
    match request.params.get("arguments") {
        None | Some(Value::Object(_)) => {}
        Some(other) => {
            let why = format!(
                "params.arguments is {}: in revision 2026-07-28 the arguments are an object",
                kind(other)
            );
            return Err(Refusal::Params(why));
        }
    }
    let raw = serde_json::from_str::<Line>(request.line)
        .and_then(|line| serde_json::from_str::<Params>(line.params.get()));
    let arguments = raw
        .map_err(|e| Refusal::Params(format!("the params of tools/call do not read: {e}")))?
        .arguments;
    Ok(CallParams {
        name,
        arguments: arguments.map(|raw| raw.to_owned()),
    })
}
