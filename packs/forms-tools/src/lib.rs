//! The forms of `tools`' catalogue of servers and tools, and of the port `tools.module` a pack with tools of its own
//! fills. Every other crate that sends or reads one names this crate: `pack-tool-connectors` is the publisher, and no
//! other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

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

/// The class of data a tool may be shown: later is wider. The same four, in the same order, as the slate's rows.
// NAMES[grant-slate]: `DataClass` of its published names, spelled again (a pack's crate names no other pack's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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
    /// The bounds the slate shows for the tool that nothing enforces yet, each in one line (`not_enforced_yet`).
    pub not_enforced_yet: Vec<String>,
}

/// What `tools.catalog` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub servers: Vec<ServerSeen>,
    pub tools: Vec<ToolSeen>,
}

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
