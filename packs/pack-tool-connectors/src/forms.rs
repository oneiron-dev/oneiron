//! Every form of the pack: the inputs and outputs of its verbs, its rows, and the forms of the port `tools.module`.
//! The forms another pack sends or reads (the catalogue's and the port's) are written once, in `forms-tools`, and keep
//! their path here.
//!
//! All are postcard-encoded serde values, fields in the order written, an enum's variants numbered from 0 in the
//! order written. A JSON value (a schema, a call's arguments, a reply) travels as its JSON TEXT in a `String`.
//! A row is written in the stored form by name (`Draft::in_form`), so a field with a default can be added later.

pub mod events;
pub mod mcp;

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

pub use forms_tools::{
    Catalog, CatalogArgs, DataClass, ModuleDescribe, ModuleDescribed, ModulePlan, ModulePlanned,
    ModuleReadBack, ModuleReadBackAnswer, ModuleRequestShape, ModuleTool, PlannedRequest,
    ServerSeen, ServerState, ToolClass, ToolSeen, ToolState, Transport,
};

/// The row of one server. No word of a tool's text; the name and the address are the Owner's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerRow {
    pub name: String,
    pub transport: Transport,
    /// The pinned revision of its protocol (a date for a tool server; the document's own revision for an API).
    pub revision: String,
    pub state: ServerState,
    /// The hash of its declaration as screened: its revision and each tool's hash, in the order of the names.
    pub declaration_hash: Id,
    /// The declaration hash its qualification receipt was made for; `None`: not qualified.
    pub qualified_for: Option<Id>,
    /// The slate of grant-slate that is accepted for it, when one is.
    pub slate: Option<Id>,
    /// The slate drafted for it that waits for the Owner's yes, when one does.
    pub slate_waiting: Option<Id>,
    /// The handle of the login kept with Secret that its requests name; never a value. `None`: no login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<Id>,
}

/// The row of one tool, as resolved and screened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolRow {
    pub name: String,
    pub description: String,
    /// The resolved input schema, canonical JSON text. Empty for a tool whose schema did not resolve.
    pub input_schema: String,
    pub output_schema: Option<String>,
    /// The arguments that travel in headers.
    pub header_parameters: Vec<String>,
    pub class: ToolClass,
    /// The widest class of data a call may show to the server.
    pub data_ceiling: DataClass,
    /// The tool's stated price for one call, in millionths of the line's unit.
    pub price_micros: Option<u64>,
    /// Where one call of it goes, as JSON text: the HTTP operation of a described API's tool; the request shapes
    /// a module's tool described (a list of `{host, method, path}`), to which its planned requests are held.
    pub http: Option<String>,
    /// The hash of everything above: what the screen saw.
    pub hash: Id,
    pub state: ToolState,
    /// The rule of the screen that tripped, for a flagged tool: the rule's name, never the text that tripped it.
    pub finding: Option<String>,
    /// The hash the Owner lifted the screen for (`tools.admit_flagged`): it admits exactly that shape.
    pub lifted_for: Option<Id>,
    /// A wider shape the server lists now, kept beside the shape in force until a slate's yes admits it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged: Option<ToolShape>,
    /// The tool's NAME trips the screen by itself: the catalog shows it to the Owner's own call only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub name_trips: bool,
    /// The lister STATED that the tool reaches no person and no public outside the vault (a module's
    /// `sends_outward: Some(false)`, a tool server's `openWorldHint: false`). Unset, a writing tool is a send.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stays_inside: bool,
    /// The rules of the screen that did NOT run when the tool was last screened, by their fixed words: the
    /// secret-shape rule until the core's scan is callable (the pack's need TOOLS-N2), every rule while
    /// `tools.screen.on` is off. The tool is clean of no rule named here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules_not_run: Vec<String>,
    /// The mode the accepted slate's row gave the tool (`None`: its row named none, and keeps the ask of its
    /// class). Only a tool whose row says "always allow" is called: under any other mode the pack cannot hold the
    /// call to it, and refuses (`tools.mode_not_honoured`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted_mode: Option<crate::slate_forms::Mode>,
}

/// The verb class a tool is called under: a writing tool that reaches a person or the public outside the vault, or
/// whose lister did not say, is a send and is called only as `Send` (`tools.call.send`, it asks every time).
pub fn called_as(class: ToolClass, stays_inside: bool) -> ToolClass {
    if class == ToolClass::Write && !stays_inside {
        ToolClass::Send
    } else {
        class
    }
}

/// True when a call of a tool of this class reaches, or may reach, a person or the public outside the vault.
/// The class is read first: a `Send` tool sends whatever else its lister said (a listing that says both is refused,
/// `tools.class_contradiction`).
pub fn sends_outward(class: ToolClass, stays_inside: bool) -> bool {
    class == ToolClass::Send || (class != ToolClass::Read && !stays_inside)
}

/// One shape of a tool: everything the screen saw of it, and the hash of that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolShape {
    pub description: String,
    pub input_schema: String,
    pub output_schema: Option<String>,
    pub header_parameters: Vec<String>,
    pub class: ToolClass,
    pub data_ceiling: DataClass,
    pub price_micros: Option<u64>,
    pub http: Option<String>,
    pub hash: Id,
    /// The lister STATED that the tool reaches no person and no public outside the vault (a module's
    /// `sends_outward: Some(false)`, a tool server's `openWorldHint: false`). Unset, a writing tool is a send.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stays_inside: bool,
}

/// The row of one qualification: the Owner's attestation, or a run of the probes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualificationRow {
    /// The suite the receipt names (`oneiron.connector.owner_attested.v1` for an attestation).
    pub suite: String,
    pub report_hash: String,
    pub revision: String,
    /// The declaration hash it was made for.
    pub declaration_hash: Id,
    /// Milliseconds since the epoch.
    pub qualified_at_ms: u64,
    /// The tool shapes (their hashes) it qualifies: the newest shape of every tool of that declaration, and the
    /// shapes in force that the receipt before it qualified. A tool runs only in a shape named here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<Id>,
    /// The delegated caller who attested the server, when `suite` is delegated attestation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attested_by: Option<Id>,
    /// The act id of the delegated attestation, bound into `report_hash`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supporting_act: Option<Id>,
}

/// The input of `tools.register`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterArgs {
    /// The server's name at this place: 1 to 128 bytes. A second registration of the name is refused.
    pub name: String,
    pub transport: Transport,
    /// The revision of the protocol to pin. For a described API: empty (the document's own revision is pinned).
    pub revision: String,
    /// The description file's bytes, for `Transport::Described`; empty otherwise.
    pub document: Vec<u8>,
    /// The handle of a login kept with Secret for the server's host, when its requests need one. The broker
    /// places the value; this pack holds the handle alone.
    pub login: Option<Id>,
}

/// A server, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerRef {
    pub server: Id,
}

/// What a write about a server answers: ids, counts and states.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerAnswer {
    pub server: Id,
    pub state: ServerState,
    pub declaration_hash: Id,
    /// Tools in force.
    pub admitted: u32,
    /// Tools that wait for a slate's yes.
    pub staged: u32,
    /// Tools the screen kept out.
    pub flagged: u32,
    /// Tools the server lists no more.
    pub dropped: u32,
    /// The slate drafted for the staged tools, when one waits.
    pub slate_waiting: Option<Id>,
    /// The rules of the screen that did not run on some tool of the server (`ToolRow::rules_not_run`, all tools
    /// together): no tool is clean of them.
    pub rules_not_run: Vec<String>,
    /// How many operations of the description file the translator made no tool for, at this listing (0 for any
    /// other move): a count, never their text.
    pub skipped: u32,
}

/// The input of `tools.admit`: the accepted slate of this server, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmitArgs {
    pub server: Id,
    pub slate: Id,
}

/// The input of `tools.admit_flagged`: the tool exactly as the Owner saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmitFlaggedArgs {
    pub server: Id,
    pub tool: String,
    /// The tool's hash as `tools.catalog` showed it.
    pub hash: Id,
}

/// What a write about one tool answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolAnswer {
    pub server: Id,
    pub hash: Id,
    pub state: ToolState,
}

/// The input of `tools.attest`: the declaration the Owner vouches for, by its hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttestArgs {
    pub server: Id,
    pub declaration_hash: Id,
}

/// The input of `tools.refresh`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefreshArgs {
    pub server: Id,
    /// The description file as it reads now, for a described API; empty otherwise.
    pub document: Vec<u8>,
}

/// The input of the three call verbs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallArgs {
    pub server: Id,
    pub tool: String,
    /// The tool's hash the call was planned against.
    pub hash: Id,
    /// The arguments, as JSON text of one object.
    pub arguments: String,
    /// For a destructive tool: true runs it; false asks for what it would do.
    pub explicit: bool,
}

/// What `tools.call.read` answers: the server's reply. A read's answer is not kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallReply {
    /// The reply's content, as JSON text.
    pub content: String,
    /// The reply's structured content, as JSON text, when the tool gave one.
    pub structured_content: Option<String>,
    pub is_error: bool,
}

/// How far a writing call has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallState {
    /// The request would wait for the act's commit. Kept for G19's wiring: no call is journalled now.
    Journalled,
    /// Nothing left: the answer names what the call would do.
    Previewed,
}

/// What `tools.call.write` and `tools.call.destructive` answer: an id and a state, never the reply's words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallAnswer {
    pub call: Id,
    pub state: CallState,
    /// For a `Previewed` call: each request it would send, as `METHOD host path`, the path as the tool was ADMITTED
    /// with it (an operation's `{name}` places unfilled, a module's request shape): no argument of the caller, no
    /// header, no body, no login. A write's answer is kept, and an erase does not reach kept answers. Empty for
    /// every other state.
    pub would_send: Vec<String>,
}

/// The words for a bound the slate shows that is NOT ENFORCED YET. What the pack sees of a call's data is its
/// header arguments (class `Header`): a tool that takes one is admitted with that ceiling, so no call of it shows
/// more than the slate says. What a calling run read before it calls is seen by the Gate alone (G8). A stated price
/// cannot be held on a payer's line yet (TOOLS-N1): a call of a priced tool is refused, and the answer says why.
pub const CEILING_NOT_ENFORCED: &str = "data ceiling: NOT ENFORCED YET for what a calling run read (G8); only header arguments are held to it: every call of the tool is refused";
pub const PRICE_NOT_ENFORCED: &str = "price: no payer's line can hold it before a call yet (TOOLS-N1): every call of the tool is refused";

/// True where a tool's data ceiling would bind: below the widest class there is data a call must not show the
/// server, and what a calling run read is seen by the Gate alone (G8). A call of such a tool is refused.
pub fn ceiling_binds(data_ceiling: DataClass) -> bool {
    data_ceiling < DataClass::Header
}

/// The bounds the slate shows for this tool that nothing enforces yet.
pub fn not_enforced_yet(data_ceiling: DataClass, price_micros: Option<u64>) -> Vec<String> {
    let ceiling = ceiling_binds(data_ceiling).then_some(CEILING_NOT_ENFORCED);
    ceiling
        .into_iter()
        .chain(price_micros.map(|_| PRICE_NOT_ENFORCED))
        .map(str::to_owned)
        .collect()
}

/// One tool of one server, by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolRef {
    pub server: Id,
    pub tool: String,
}

/// What `tools.describe` answers: the typed shape of one tool. A flagged tool is not described.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDescribed {
    pub hash: Id,
    pub class: ToolClass,
    pub state: ToolState,
    /// The tool's own description. For a flagged tool only the Owner's own call is answered.
    pub description: String,
    /// The arguments, as a TypeScript type.
    pub input_typescript: String,
    pub output_typescript: Option<String>,
    /// As `ToolSeen::sends_outward`.
    pub sends_outward: bool,
    /// As `ToolSeen::rules_not_run`.
    pub rules_not_run: Vec<String>,
    /// As `ToolSeen::not_enforced_yet`.
    pub not_enforced_yet: Vec<String>,
    /// The header names its arguments travel in, as admitted (no value, no credential).
    pub header_parameters: Vec<String>,
    /// Where one call of it goes, as admitted (`ToolRow::http`): a described API's operation (method, path), or the
    /// request shapes a module's tool described (host, method, path). The server's endpoint is its `Transport`.
    pub requests: Option<String>,
}

/// The bound of the text of `ModuleReadBackAnswer::Differs` the pack carries to a caller.
pub const READ_BACK_DIFFERS_BYTES: usize = 512;

/// A module's answer to a read back as the pack carries it to a caller: a `Differs` text cut at
/// `READ_BACK_DIFFERS_BYTES` on a character's edge. Its caller waits for an outcome entry of the exit's effect
/// (`tools.module.read_back` has none).
pub fn read_back_bounded(answer: ModuleReadBackAnswer) -> ModuleReadBackAnswer {
    match answer {
        ModuleReadBackAnswer::Differs(mut text) => {
            let mut end = text.len().min(READ_BACK_DIFFERS_BYTES);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
            ModuleReadBackAnswer::Differs(text)
        }
        other => other,
    }
}
