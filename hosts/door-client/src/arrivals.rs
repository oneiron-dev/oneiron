//! Room arrivals after a commit cursor, alone or on the same line as a batch of calls.

use crate::connection::{ask, ask_calls_with};
use serde_json::Value;
use std::io;
use std::path::Path;

/// Ask for the turns received after `after`. The params carry `room`, `after`, `place` and
/// the caller's proofs in `calls`. The result's `commit` is the next cursor.
pub fn arrived(door: &Path, params: &Value) -> io::Result<Value> {
    ask(door, "arrived", params)
}

/// Ask for arrivals after the calls. Older doors may omit the arrivals answer.
pub fn calls_with_arrivals(
    door: &Path,
    calls: &[String],
    params: &Value,
) -> io::Result<(Vec<Value>, Option<Value>)> {
    ask_calls_with(door, calls, Some(params))
}
