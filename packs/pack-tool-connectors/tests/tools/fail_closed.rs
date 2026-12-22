//! What the pack refuses because it cannot honour it yet, each with a word of its own that says what it waits
//! for, and each ALSO WITH A BOUND LOGIN (a kept login the broker would place): an asking slate mode, a data
//! ceiling that binds (G8), a write's outcome (G19). Nothing reaches the stand-in server in any of them. Then the
//! class rule of a module's batch, the screen's findings kept whole, and the preview's kept answer.

use core_pack_api::base::register::{Name};
use serde_json::json;

fn get(id: &str, description: &str, parameters: serde_json::Value) -> serde_json::Value {
    json!({"get": {"operationId": id, "description": description, "parameters": parameters, "responses": {"200": {"description": "ok"}}}})
}

const DESCRIBE: Name = Name::new("classmodule.describe");
const PLAN: Name = Name::new("classmodule.plan");
const READ_BACK: Name = Name::new("classmodule.read_back");
const UNREADABLE: Name = Name::new("classmodule.unreadable");
