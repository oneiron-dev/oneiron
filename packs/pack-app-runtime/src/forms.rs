//! The pack's input and output forms (postcard, fields in the order written): the `args` inside the core's frame,
//! the output of each verb, the guest's request and response, and the args and answers of the guest's imports.
//! An artifact is named by the key of its row, as `artifacts` names it.

use core_pack_api::base::register::Name;
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const ENABLE: Name = Name::new("app.form.enable");
    pub const APP_NAMED: Name = Name::new("app.form.app_named");
    pub const BACKEND_STATE: Name = Name::new("app.form.backend_state");
    pub const REQUEST: Name = Name::new("app.form.request");
    pub const RESPONSE: Name = Name::new("app.form.response");
    pub const STATES: Name = Name::new("app.form.states");
    pub const STATE_SWAP_ASKED: Name = Name::new("app.form.state_swap_asked");
    pub const STATE_WRITTEN: Name = Name::new("app.form.state_written");
    pub const STATE_CLEARED: Name = Name::new("app.form.state_cleared");
}

/// `app.enable`: the artifact, and the handler to set; `None` turns the server side there back on as it was
/// (the undo of `app.disable`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enable {
    pub artifact: RowKey,
    pub handler: Option<Handler>,
}

/// The handler as the manifest of the pinned tree names it: its path in the tree and its code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handler {
    pub path: String,
    pub code: Vec<u8>,
}

/// `app.disable`, `app.state.read`, `app.state.clear`: one app, by its artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppNamed {
    pub artifact: RowKey,
}

/// The answer of `app.enable` and `app.disable`: the state, never the handler's path or code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendState {
    pub artifact: RowKey,
    pub on: bool,
    pub code: BlobHash,
}

/// The stored form of an `app.backend` row (written by name).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendRow {
    pub on: bool,
    pub path: String,
    pub code: BlobHash,
    pub bytes: u64,
}

/// One header: its name as the caller wrote it and its value's bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub name: String,
    pub value: Vec<u8>,
}

/// `app.handle`: one request to the app of `artifact`. `path` is the path inside the app (from `/`); `query`
/// the query as the caller sent it, without `?`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRequest {
    pub artifact: RowKey,
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: Vec<Header>,
    pub body: Vec<u8>,
}

/// The guest's input: the request with every private header taken off ([`crate::request::guest_request`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestRequest {
    pub method: String,
    /// The path inside the app, then `?` and the app's own query when there is one.
    pub target: String,
    pub headers: Vec<Header>,
    pub body: Vec<u8>,
}

/// The guest's output, and the answer of `app.handle` (its `set-cookie` taken off).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppResponse {
    pub status: u16,
    pub headers: Vec<Header>,
    pub body: Vec<u8>,
}

/// One key of an app's state as `app.state.read` and the read import answer it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateSeen {
    pub key: String,
    pub revision: u64,
    pub value: Vec<u8>,
}

/// The stored form of an `app.state` row (written by name). Revision 0 is "no row".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateRow {
    pub revision: u64,
    pub value: Vec<u8>,
}

/// `app.state.compare_and_set`: the app, and the swap.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateSwapAsked {
    pub artifact: RowKey,
    pub swap: StateSwap,
}

/// A compare-and-set of one key: written only when the key's revision is `expected` (0: the key has no row).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateSwap {
    pub key: String,
    pub expected: u64,
    pub value: Vec<u8>,
}

/// The read import's args.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateKeyed {
    pub key: String,
}

/// The write import's args: the key is written whatever its revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateWrite {
    pub key: String,
    pub value: Vec<u8>,
}

/// A write's answer: the key's new revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateWritten {
    pub revision: u64,
}

/// `app.state.clear`'s answer: how many keys were deleted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateCleared {
    pub keys: u64,
}

/// The verb import's args: the verb and its args, as the guest names them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerbCalled {
    pub verb: Name,
    pub args: Vec<u8>,
}

/// The form these bytes are, read strictly: a byte after the form is refused.
pub fn read<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, [])) => Some(value),
        _ => None,
    }
}

pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of this pack is plain data")
}
