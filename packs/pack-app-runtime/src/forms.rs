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
    pub const STATE_CLEARED: Name = Name::new("app.form.state_cleared");
}

/// `app.enable`: the artifact whose server side to turn on. The handler is the one the manifest of the tree that
/// the artifact's published pointer pins names; the enable pins that version and stores no handler of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enable {
    pub artifact: RowKey,
}

/// `app.disable`, `app.state.read`, `app.state.clear`: one app, by its artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppNamed {
    pub artifact: RowKey,
}

/// The answer of `app.enable` and `app.disable`: on or off, the version of the artifact's tree it pins (0: none),
/// and whether this act changed the stored row (a disable of a server side that is off writes nothing: `false`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendState {
    pub artifact: RowKey,
    pub on: bool,
    pub version: u64,
    pub changed: bool,
}

/// The stored form of an `app.backend` row (written by name; 0.2.0): on or off, and the PIN the enable took of the
/// tree the artifact's published pointer pinned: its version, the content hash of its manifest and the content hash
/// of the handler that manifest names. No handler of its own: its bytes are read from the published tree at each
/// request, and run only while all three still match. A row of the landed 0.1.0 form does not read as this one
/// (it has no `version`) and reads as OFF (NOTES.md, "A backend row of the landed form").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendRow {
    pub on: bool,
    pub version: u64,
    pub manifest: BlobHash,
    pub handler: BlobHash,
}

/// The manifest of an app's pinned tree, at [`crate::MANIFEST_PATH`], JSON: the path of the handler in the same
/// tree. Old `BackendManifest` named a command; a field it does not know is refused, as the old reader refused it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub handler: String,
}

/// The forms of `artifacts` this pack calls, spelled here as a caller spells them (the names of `artifacts`): one
/// request and one answer of each are compared byte for byte with the pack's own in the tests.
pub mod artifacts {
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::store::{BlobHash, RowKey};
    use serde::{Deserialize, Serialize};

    /// `artifacts.admits`: whether the pointer's tier lets the proved actor of the call through.
    pub const ADMITS: Name = Name::new("artifacts.admits");
    /// `artifacts.tree.read`: a stretch of one entry of a pinned tree, for a reader the pointer's tier lets through.
    pub const TREE_READ: Name = Name::new("artifacts.tree.read");

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Pointer {
        Published,
        Preview,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PointerNamed {
        pub artifact: RowKey,
        pub pointer: Pointer,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Admission {
        pub admitted: bool,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum TreeAt {
        Version(u64),
        Pointer(Pointer),
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TreeReadAsked {
        pub artifact: RowKey,
        pub at: TreeAt,
        pub path: String,
        pub from: u64,
        pub len: Option<u64>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct EntryRead {
        pub version: u64,
        pub path: String,
        pub hash: BlobHash,
        pub total: u64,
        pub bytes: Vec<u8>,
    }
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

/// The compare-and-set import's args: one key, written only when the key's revision is `expected` (0: the key has no row).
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
