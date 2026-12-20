//! Every form of the pack: the inputs and outputs of its verbs, its rows, and the forms of the port `tools.module`.
//!
//! All are postcard-encoded serde values, fields in the order written, an enum's variants numbered from 0 in the
//! order written. A JSON value (a schema, a call's arguments, a reply) travels as its JSON TEXT in a `String`.
//! A row is written in the stored form by name (`Draft::in_form`), so a field with a default can be added later.

pub mod events;
pub mod mcp;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use serde::{Deserialize, Serialize};

/// How a server is reached.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Transport {
    /// A tool server reached by requests: one POST of a JSON body to this address for each exchange.
    Requests { endpoint: String },
    /// An API with a description file (OpenAPI 3.0 or 3.1, or a Discovery document): its calls go to this address.
    Described { endpoint: String },
    /// A typed module of a named platform: the pack that fills the port `tools.module`.
    Module { pack: Name },
    /// A child process. Named, not built: it waits for the runner of fenced programs.
    ChildProcess,
}

/// The state of a server's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerState {
    /// Registered and screened; no slate of its tools is accepted yet.
    Pending,
    /// Its slate is accepted; neither the probes nor the Owner vouched for it yet.
    Stamped,
    /// Its slate is accepted and it is qualified for its declaration: its admitted tools are called.
    Active,
    /// Switched off; nothing is lost and nothing is called.
    Disabled,
    /// Removed; the row stays for the record and nothing is called.
    Removed,
}

/// The class a tool's admission gave it, and the class of one planned batch: which call verb runs it. A tool's row
/// holds `Read`, `Write` or `Destructive`; `Send` (added last, so stored forms keep their places) is the class of a
/// write that reaches a person or the public outside the vault. The enum has no order: no code ranks classes by the
/// place of a variant; `within` and `listed_under` say how two classes stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolClass {
    Read,
    Write,
    Destructive,
    Send,
}

impl ToolClass {
    /// A batch of this class stays within a tool described as `described`: Read < Write < Destructive and
    /// Read < Write < Send. A `Send` batch is within a `Destructive` tool only when that tool sends outward
    /// (`described_sends`: its lister said so, or did not say); a `Destructive` tool that stays inside admits no
    /// `Send` batch, and a `Send` tool admits no `Destructive` batch.
    pub fn within(self, described: ToolClass, described_sends: bool) -> bool {
        use ToolClass::*;
        self == described
            || matches!((self, described), (Read, _) | (Write, Destructive | Send))
            || (described_sends && matches!((self, described), (Send, Destructive)))
    }

    /// The classes a tool of this class is listed under in the compare of two declarations: each step of
    /// Read < Write < Destructive up to its own; a Destructive tool that sends outward (`sends`) under Send too; a
    /// Send tool under Send alone. So a sending Destructive tool re-described as Send narrows, and every other
    /// move between Send and another class waits for the Owner's yes.
    pub fn listed_under(self, sends: bool) -> &'static [ToolClass] {
        use ToolClass::*;
        match (self, sends) {
            (Read, _) => &[Read],
            (Write, _) => &[Read, Write],
            (Destructive, false) => &[Read, Write, Destructive],
            (Destructive, true) => &[Read, Write, Destructive, Send],
            (Send, _) => &[Send],
        }
    }
}

/// The class of data a tool may be shown: later is wider. The same four, in the same order, as the slate's rows.
// NAMES[grant-slate]: `DataClass` of its published names, spelled again (a pack's crate names no other pack's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DataClass {
    Public,
    Personal,
    Secret,
    Header,
}

/// The state of a tool's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolState {
    /// The screen tripped on it: it is in no slate and no text of it is given to a reader.
    Flagged,
    /// Screened clean (or lifted by the Owner); it waits for the yes of a slate.
    Staged,
    /// In force: the slate's yes admitted it with its class.
    Admitted,
    /// The issuer of the server's login changed: held until the Owner looks again.
    HeldIssuer,
    /// The server lists it no more.
    Dropped,
}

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

/// The input of `tools.catalog`: one server, or every server shown at the call's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogArgs {
    pub server: Option<Id>,
}

/// One server, as `tools.catalog` shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerSeen {
    pub server: Id,
    pub name: String,
    pub transport: Transport,
    pub revision: String,
    pub state: ServerState,
    pub declaration_hash: Id,
    pub qualified: bool,
    pub slate: Option<Id>,
    pub slate_waiting: Option<Id>,
}

/// One tool, as `tools.catalog` shows it. A flagged tool shows its name, its hash and the rule that tripped; its
/// description is empty, and so is a name that trips the screen by itself, for every reader but the Owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSeen {
    pub server: Id,
    pub name: String,
    pub description: String,
    pub class: ToolClass,
    pub data_ceiling: DataClass,
    pub price_micros: Option<u64>,
    pub hash: Id,
    pub state: ToolState,
    pub finding: Option<String>,
    /// The tool reaches a person or the public outside the vault, or its lister did not say: it is called under
    /// `tools.call.destructive` alone.
    pub sends_outward: bool,
    /// The rules of the screen that did NOT run when the tool was last screened (`ToolRow::rules_not_run`): the
    /// tool is clean of no rule named here.
    pub rules_not_run: Vec<String>,
    /// The bounds the slate shows for the tool that nothing enforces yet, each in one line ([`not_enforced_yet`]).
    pub not_enforced_yet: Vec<String>,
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

/// What `tools.catalog` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub servers: Vec<ServerSeen>,
    pub tools: Vec<ToolSeen>,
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

// The forms of the port `tools.module`. A module pack spells them again from the published names.

/// The request of `tools.module.describe`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleDescribe {
    /// The revision pinned at the registration, when the server is listed again; `None` at a first listing.
    pub pinned_revision: Option<String>,
}

/// One request shape of a module's tool: where a call of it goes. The module pack declares the same row in its own
/// table of outside requests. A path fits segment by segment, the Gate's rule for a declared request: a segment `*`
/// stands for one segment anywhere, the last one too; a segment `*<end>` (`*:batchUpdate`) for one segment ending in
/// `<end>`; a last segment `**` for one or more; no `*` crosses a `/`, and the query is not part of the path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleRequestShape {
    pub host: String,
    pub method: String,
    pub path: String,
}

/// One tool, as a module describes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleTool {
    pub name: String,
    pub description: String,
    /// JSON text of the input schema.
    pub input_schema: String,
    pub output_schema: Option<String>,
    pub class: ToolClass,
    pub data_ceiling: DataClass,
    pub header_parameters: Vec<String>,
    pub price_micros: Option<u64>,
    pub requests: Vec<ModuleRequestShape>,
    /// Whether a call of the tool reaches a person or the public outside the vault (a message, a post, a share,
    /// an invitation): `Some(false)` only when it does not. `None` is read as `Some(true)`.
    pub sends_outward: Option<bool>,
}

/// The answer of `tools.module.describe`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleDescribed {
    pub revision: String,
    pub tools: Vec<ModuleTool>,
}

/// The request of `tools.module.plan`: one call of one tool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModulePlan {
    pub tool: String,
    /// JSON text of the arguments.
    pub arguments: String,
    /// The key a repeat of this call carries again: the act's id.
    pub repeat_safe_key: Id,
}

/// One request of a planned call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedRequest {
    pub host: String,
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// The answer of `tools.module.plan`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModulePlanned {
    pub requests: Vec<PlannedRequest>,
    /// What the call would do, in the module's words, for a destructive tool's preview.
    pub preview: Option<String>,
    /// The class THIS batch holds, the strictest of its requests (`Read` < `Write` < `Send` or `Destructive`; a
    /// batch that both sends and destroys is `Destructive`). Unset, it is the strictest the tool describes. A class
    /// not within the one the tool describes (`ToolClass::within`: Send and Destructive are each their own class,
    /// neither within the other) is refused; the call runs
    /// only under the verb of this class, any other is refused `tools.wrong_class` naming it. The form is
    /// positional (postcard): a module spells both fields.
    pub class: Option<ToolClass>,
    /// Where `class` is stricter than `Read`: the index in `requests` of the request that made it so, for the preview.
    pub class_set_by: Option<u32>,
}

/// The request of `tools.module.read_back`: the call and the server's answer to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleReadBack {
    pub tool: String,
    pub arguments: String,
    pub status: u16,
    pub reply: Vec<u8>,
}

/// The answer of `tools.module.read_back`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModuleReadBackAnswer {
    /// The write is there.
    Taken,
    /// The provider documents this answer as proof that nothing was written.
    NotThere,
    CannotTell,
    /// The write went and what stands differs from what the batch asked: the names of the places that differ (a
    /// cell range, a field), at most `READ_BACK_DIFFERS_BYTES`, never their content. A longer text is cut.
    Differs(String),
}

/// The bound of the text of `ModuleReadBackAnswer::Differs` the pack carries to a caller.
pub const READ_BACK_DIFFERS_BYTES: usize = 512;

impl ModuleReadBackAnswer {
    /// The answer as the pack carries it to a caller: a `Differs` text cut at `READ_BACK_DIFFERS_BYTES` on a
    /// character's edge. Its caller waits for an outcome entry of the exit's effect (`tools.module.read_back` has none).
    pub fn bounded(self) -> Self {
        match self {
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
}
