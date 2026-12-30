//! Authenticated local bridge: use the issuer's Owner door, never a seat door and
//! never a host-only fallback after a vault connection has been issued.
use super::store::{OAuthSeat, OAuthSeats, verify_seat_key_folder};
use host_door_client::{OwnKey, ask, door_in, fresh_name};
use serde_json::{Value, json};
use std::{io, path::Path};

pub(crate) fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "OAuth authority unavailable or refused",
    )
}
fn call(keys: &Path, verb: &str, args: Value) -> io::Result<Value> {
    let result = ask(
        &door_in(keys),
        "call",
        &json!({
            "verb": verb, "args": args, "call": fresh_name(), "omit_raw": true,
        }),
    )?;
    if result["result"]["answer"] != "done" {
        return Err(denied());
    }
    let out = &result["result"]["output"];
    if !out.is_object() {
        return Err(denied());
    }
    Ok(out.clone())
}
pub(super) fn change(keys: &Path, args: Value) -> io::Result<Value> {
    call(keys, "mcp.issuer.change", args)
}
pub(super) fn status(keys: &Path, ticket: Option<&str>) -> io::Result<Value> {
    call(keys, "mcp.issuer.status", json!({"ticket":ticket}))
}

pub(crate) fn binding(subject: &str, key: &OwnKey, place: &str) -> io::Result<Value> {
    let place: Value = serde_json::from_str(place)?;
    Ok(json!({"subject":subject, "key":key.public().id().to_hex(), "place":place}))
}
pub(super) fn seat(keys: &Path, s: &OAuthSeat) -> io::Result<Value> {
    let folder = verify_seat_key_folder(&s.key_folder, keys, false)?;
    binding(
        &s.subject,
        &OwnKey::open(&folder).map_err(|_| denied())?,
        &s.place,
    )
}
pub(super) fn registration(keys: &Path, endpoint: &str, seats: &OAuthSeats) -> io::Result<Value> {
    let entries = seats
        .seats
        .values()
        .map(|s| seat(keys, s))
        .collect::<io::Result<Vec<_>>>()?;
    Ok(json!({"endpoint":endpoint,"seats":entries}))
}
pub(crate) fn token(keys: &Path, id: &str, seat: Value, event: &str) -> io::Result<Value> {
    change(
        keys,
        json!({"Token":{"connection":id,"seat":seat,"event":event}}),
    )
}
