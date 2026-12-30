//! Authenticated local bridge: use the issuer's Owner door, never a seat door and
//! never a host-only fallback after a vault connection has been issued.
use super::store::{OAuthSeat, OAuthSeats, SessionLength, verify_seat_key_folder};
use host_door_client::{OwnKey, ask, door_in, fresh_name};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::{io, path::Path};

pub(crate) fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "OAuth authority unavailable or refused",
    )
}
fn call_raw(keys: &Path, verb: &str, args: Value) -> io::Result<Value> {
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
    Ok(result["result"]["output"].clone())
}
fn call(keys: &Path, verb: &str, args: Value) -> io::Result<Value> {
    let out = call_raw(keys, verb, args)?;
    if !out.is_object() {
        return Err(denied());
    }
    Ok(out)
}
pub(super) fn change(keys: &Path, args: Value) -> io::Result<Value> {
    call(keys, "mcp.issuer.change", args)
}
pub(super) fn status(keys: &Path, ticket: Option<&str>) -> io::Result<Value> {
    call(keys, "mcp.issuer.status", json!({"ticket":ticket}))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VaultConnectionState {
    Active,
    Expired,
    Revoked,
    SignedOut,
}

impl VaultConnectionState {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "active" => Some(Self::Active),
            "expired" => Some(Self::Expired),
            "revoked" => Some(Self::Revoked),
            "signed_out" => Some(Self::SignedOut),
            _ => None,
        }
    }

    pub(super) fn is_active(self) -> bool {
        match self {
            Self::Active => true,
            Self::Expired | Self::Revoked | Self::SignedOut => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct VaultConnection {
    pub(super) projects: Vec<String>,
    pub(super) state: VaultConnectionState,
}

/// Authoritative connection snapshot parsed strictly from a successful Owner-door
/// `mcp.oauth.list` reply. Reconciliation accepts only this type, so a missing, unreachable,
/// or malformed Owner door response can never trigger vault-driven revocations or purges.
#[derive(Clone, Debug)]
pub(super) struct VaultListing {
    connections: BTreeMap<String, VaultConnection>,
}

impl VaultListing {
    pub(super) fn get(&self, connection: &str) -> Option<&VaultConnection> {
        self.connections.get(connection)
    }

    pub(super) fn is_active(&self, connection: &str) -> bool {
        self.connections
            .get(connection)
            .is_some_and(|c| c.state.is_active())
    }
}

pub(super) fn list_connections(keys: &Path) -> io::Result<VaultListing> {
    let out = call(keys, "mcp.oauth.list", Value::Null)?;
    let rows = out
        .get("connections")
        .and_then(Value::as_array)
        .ok_or_else(denied)?;
    let mut connections = BTreeMap::new();
    for row in rows {
        let obj = row.as_object().ok_or_else(denied)?;
        let connection = obj
            .get("connection")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(denied)?
            .to_string();
        let state = obj
            .get("state")
            .and_then(Value::as_str)
            .and_then(VaultConnectionState::parse)
            .ok_or_else(denied)?;
        let _length = obj
            .get("length")
            .and_then(Value::as_str)
            .and_then(SessionLength::parse)
            .ok_or_else(denied)?;
        let projects = obj
            .get("projects")
            .and_then(Value::as_array)
            .ok_or_else(denied)?
            .iter()
            .map(|v| v.as_str().map(str::to_string).ok_or_else(denied))
            .collect::<io::Result<Vec<String>>>()?;
        match obj.get("expires_at") {
            None | Some(Value::Null) => {}
            Some(Value::Number(n)) if n.is_u64() => {}
            Some(_) => return Err(denied()),
        }
        if connections
            .insert(connection, VaultConnection { projects, state })
            .is_some()
        {
            return Err(denied());
        }
    }
    Ok(VaultListing { connections })
}

pub(super) fn update_connection(
    keys: &Path,
    connection: &str,
    projects: &[String],
    length: SessionLength,
) -> io::Result<()> {
    let out = call_raw(
        keys,
        "mcp.oauth.update",
        json!({
            "connection": connection,
            "projects": projects,
            "length": length.as_str(),
        }),
    )?;
    if !out.is_null() && !out.is_object() {
        return Err(denied());
    }
    Ok(())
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
