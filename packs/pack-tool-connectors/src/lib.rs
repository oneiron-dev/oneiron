//! The **tools** pack: tools that somebody else declares (a tool server, an API with a description file, a typed
//! module of a named platform) become things an agent of the vault can call.
//!
//! The one decision it hides: what of a server's own description is believed. A server is a row with a life
//! (`pending`, `stamped`, `active`, `disabled`, `removed`); each of its tools is a row as the screen resolved it,
//! with the hash of exactly that; a call names the hash it was planned against and is refused when the row has
//! moved on. The direction is outward only.
//!
//! A host adds the pack with two calls, [`declaration`] and [`body`], and reads its forms with [`forms()`]. Where to
//! look: [`kinds`], [`verbs`], [`keys`], [`ports`] and [`words`] are every name the pack declares; `declaration.rs` is
//! the declaration item by item; `forms.rs` is every input, output, row and port form; `body/` is one module per group
//! of verbs; the other modules are the pure parts (`PORTED.md` lists them with the old files they stand for).

mod body;
pub mod bounds;
mod declaration;
pub mod declaration_drift;
pub mod declaration_staging;
pub mod event_page;
pub mod forms;
pub mod http_call;
pub mod http_operation;
pub mod issuer_metadata;
pub mod merged_schema;
pub mod qualification_receipt;
pub mod reply_wire;
pub mod screening;
pub mod slate_forms;
pub mod tool_schema;
pub mod translate;
pub mod typescript;

#[cfg(test)]
mod tests;

pub use body::{ToolsBody, server_key, tool_key};
pub use declaration::{PACK_TEXT, VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("tools");

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> ToolsBody {
    ToolsBody::new()
}

/// Every form the declaration names, with its Rust type: the door reads the verbs' arguments as JSON through them.
/// `tools.ask.call` answers a [`forms::CallReply`] or, where the server asked back, a [`forms::mcp::AskNotice`]. Its
/// bytes do not say which, so they are given as they come.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    use body::modern::{FORM_MCP_STATUS, questions as ask};
    use form_names as names;
    use forms::{events, mcp};
    w.form::<()>(names::NOTHING);
    w.form::<forms::RegisterArgs>(names::REGISTER_ARGS);
    w.form::<forms::ServerRef>(names::SERVER_REF);
    w.form::<forms::ServerAnswer>(names::SERVER_ANSWER);
    w.form::<forms::AdmitArgs>(names::ADMIT_ARGS);
    w.form::<forms::AdmitFlaggedArgs>(names::ADMIT_FLAGGED_ARGS);
    w.form::<forms::ToolAnswer>(names::TOOL_ANSWER);
    w.form::<forms::AttestArgs>(names::ATTEST_ARGS);
    w.form::<forms::RefreshArgs>(names::REFRESH_ARGS);
    w.form::<forms::CallArgs>(names::CALL_ARGS);
    w.form::<forms::CallReply>(names::CALL_REPLY);
    w.form::<forms::CallAnswer>(names::CALL_ANSWER);
    w.form::<forms::CatalogArgs>(names::CATALOG_ARGS);
    w.form::<forms::Catalog>(names::CATALOG);
    w.form::<forms::ToolRef>(names::TOOL_REF);
    w.form::<forms::ToolDescribed>(names::TOOL_DESCRIBED);
    w.form::<forms::ModuleDescribe>(names::MODULE_DESCRIBE);
    w.form::<forms::ModuleDescribed>(names::MODULE_DESCRIBED);
    w.form::<forms::ModulePlan>(names::MODULE_PLAN);
    w.form::<forms::ModulePlanned>(names::MODULE_PLANNED);
    w.form::<forms::ModuleReadBack>(names::MODULE_READ_BACK);
    w.form::<forms::ModuleReadBackAnswer>(names::MODULE_READ_BACK_ANSWER);
    w.form::<core_pack_api::RequestFrame>(names::REQUEST_FRAME);
    w.form::<core_pack_api::FarAnswer>(names::FAR_ANSWER);
    w.form::<events::EventsRead>(events::STATUS);
    w.form::<events::BindArgs>(events::BIND_ARGS);
    w.form::<mcp::McpStatus>(FORM_MCP_STATUS);
    w.bytes(ask::FORM_ASK_CALL_REPLY);
    w.form::<mcp::AskReadArgs>(ask::FORM_ASK_READ_ARGS);
    w.form::<mcp::AskReview>(ask::FORM_ASK_REVIEW);
    w.form::<mcp::AskAdmitArgs>(ask::FORM_ASK_ADMIT_ARGS);
    w.form::<mcp::AskNotice>(ask::FORM_ASK_NOTICE);
}

/// Its kinds of row. Each is a table of the pack's own, named as the kind.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One server: its transport, the pinned revision of its protocol, its state, the hash of its declaration as
    /// screened. Key: the server's id ([`crate::server_key`]), which `tools.register` answers.
    pub const SERVER: Name = Name::new("tools.server");
    /// One tool as resolved and screened. Key: the server's stored id, then `/tool/`, then the hex of the name's
    /// fingerprint ([`crate::tool_key`]). It goes with its server.
    pub const TOOL: Name = Name::new("tools.tool");
    /// The receipt of the Owner's attestation, or of a run of the probes: hashes, a revision, a moment. Key: the
    /// server's stored id, then `/qualification`. It goes with its server.
    pub const QUALIFICATION: Name = Name::new("tools.qualification");
    /// The Owner's attestation kept as evidence: a Record of Memory's written FROM the server's row by `tools.attest`
    /// (the receipt's suite, report hash, revision and declaration hash as its text). Read by the server row's readers,
    /// and an erase of the server's row takes it by its lineage.
    pub const EVIDENCE: Name = Name::new("tools.qualification_evidence");
    /// The forks a vault keeps of the screen's two lists of phrases: text documents with a tree beside them, written by
    /// the pack `documents`. Which words the screen reads is the Owners' alone to change.
    pub const TEXT: Name = Name::new("tools.text");
}

/// Its verbs. A verb's name is also the power its caller needs.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const REGISTER: Name = Name::new("tools.register");
    pub const ADMIT: Name = Name::new("tools.admit");
    pub const ADMIT_FLAGGED: Name = Name::new("tools.admit_flagged");
    pub const ATTEST: Name = Name::new("tools.attest");
    pub const REFRESH: Name = Name::new("tools.refresh");
    /// The job armed for one server: it lists that server again at the cadence `tools.refresh.every_s`. It runs
    /// as the pack's own act alone: a call by hand is refused.
    pub const REFRESH_DUE: Name = Name::new("tools.refresh.due");
    // CHOICE[call-class]: one verb for each class a slate can give, until a verb's class can be read from a row (G27).
    pub const CALL_READ: Name = Name::new("tools.call.read");
    pub const CALL_WRITE: Name = Name::new("tools.call.write");
    pub const CALL_DESTRUCTIVE: Name = Name::new("tools.call.destructive");
    /// A write that reaches a person or the public outside the vault (a tool whose lister did not say it stays
    /// inside, or a batch a module plans as `Send`): an outbound send, one way, asked every time.
    pub const CALL_SEND: Name = Name::new("tools.call.send");
    pub const DISABLE: Name = Name::new("tools.disable");
    pub const REMOVE: Name = Name::new("tools.remove");
    pub const CATALOG: Name = Name::new("tools.catalog");
    pub const DESCRIBE: Name = Name::new("tools.describe");
}

/// Its Settings.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// RISKY. False: a server is called only after its probes passed or the Owner attested it.
    pub const CALL_UNQUALIFIED: Name = Name::new("tools.call.unqualified");
    /// RISKY. True: a destructive tool shows what it would do and runs only on an explicit call.
    pub const DESTRUCTIVE_PREVIEW: Name = Name::new("tools.destructive.preview");
    /// RISKY. True: a server's text reaches no reader before the screen.
    pub const SCREEN_ON: Name = Name::new("tools.screen.on");
    /// RISKY. The Owner's known-bad patterns (a List of Text, each 1 to 256 bytes): a tool whose name, description
    /// or schema text holds one, compared lower-cased after NFKC, is flagged `known-bad pattern` (old
    /// `skill_hub/pack_catalog/screening.rs`, the pack install policy's `known_bad_patterns`).
    pub const SCREEN_KNOWN_BAD_PATTERNS: Name = Name::new("tools.screen.known_bad_patterns");
    /// NORMAL. Trust in a tool or server as a source of evidence, not permission to call it.
    pub const SOURCE_LEVEL: Name = Name::new("tools.source.level");
    /// NORMAL. Seconds between two listings of a server by the pack's own job; 0: listed again only when asked.
    pub const REFRESH_EVERY_S: Name = Name::new("tools.refresh.every_s");
    /// NORMAL. The bounds of the parsers, by name ([`crate::bounds::ParseBounds`]): three nesting depths until the
    /// Owner names a size or a count.
    pub const PARSE_BOUNDS: Name = Name::new("tools.parse.bounds");
}

/// The ports: the one it offers to module packs, the one a request leaves the vault through, and the names of its
/// forms.
pub mod ports {
    use core_pack_api::base::register::Name;
    /// A typed module of a named platform: a pack fills it, named by the server's row.
    pub const MODULE: Name = Name::new("tools.module");
    /// The module's tools with their shapes, classes and request shapes.
    pub const MODULE_DESCRIBE: Name = Name::new("tools.module.describe");
    /// One call of one tool, as the requests that make it.
    pub const MODULE_PLAN: Name = Name::new("tools.module.plan");
    /// The check after a write: what became of it. WAITS FOR its caller: an outcome entry of the exit's effect.
    pub const MODULE_READ_BACK: Name = Name::new("tools.module.read_back");
    /// The host's transport: a request to a server leaves through it.
    pub const EXIT: Name = Name::new("tools.exit");
    /// A call of a reading tool: the answer arrives inside the act.
    pub const EXIT_READ: Name = Name::new("tools.exit.read");
    /// A call of a writing or destructive tool. Declared for the outcome entry the brief's G19 names; no call is made
    /// through it now: such a call is refused `tools.outcome_not_taken` before its plan is asked.
    pub const EXIT_EFFECT: Name = Name::new("tools.exit.effect");
}

/// The names of the forms (`forms.rs` holds the types).
pub mod form_names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("tools.form.nothing");
    pub const REGISTER_ARGS: Name = Name::new("tools.form.register_args");
    pub const SERVER_REF: Name = Name::new("tools.form.server_ref");
    pub const SERVER_ANSWER: Name = Name::new("tools.form.server_answer");
    pub const ADMIT_ARGS: Name = Name::new("tools.form.admit_args");
    pub const ADMIT_FLAGGED_ARGS: Name = Name::new("tools.form.admit_flagged_args");
    pub const TOOL_ANSWER: Name = Name::new("tools.form.tool_answer");
    pub const ATTEST_ARGS: Name = Name::new("tools.form.attest_args");
    pub const REFRESH_ARGS: Name = Name::new("tools.form.refresh_args");
    pub const CALL_ARGS: Name = Name::new("tools.form.call_args");
    pub const CALL_REPLY: Name = Name::new("tools.form.call_reply");
    pub const CALL_ANSWER: Name = Name::new("tools.form.call_answer");
    pub const CATALOG_ARGS: Name = Name::new("tools.form.catalog_args");
    pub const CATALOG: Name = Name::new("tools.form.catalog");
    pub const TOOL_REF: Name = Name::new("tools.form.tool_ref");
    pub const TOOL_DESCRIBED: Name = Name::new("tools.form.tool_described");
    pub const MODULE_DESCRIBE: Name = Name::new("tools.form.module_describe");
    pub const MODULE_DESCRIBED: Name = Name::new("tools.form.module_described");
    pub const MODULE_PLAN: Name = Name::new("tools.form.module_plan");
    pub const MODULE_PLANNED: Name = Name::new("tools.form.module_planned");
    pub const MODULE_READ_BACK: Name = Name::new("tools.form.module_read_back");
    pub const MODULE_READ_BACK_ANSWER: Name = Name::new("tools.form.module_read_back_answer");
    pub const REQUEST_FRAME: Name = Name::new("tools.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("tools.form.far_answer");
}

/// Its effects, by declared name.
pub mod effects {
    use core_pack_api::base::register::Name;
    /// The rows of a server, its tools and its receipt.
    pub const SERVER_ROWS: Name = Name::new("tools.server_rows");
    /// The call of a tool that changes something at the server.
    pub const CALL: Name = Name::new("tools.call");
}

/// The purposes of its fingerprints.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// A server's id: the act that registered it.
    pub const SERVER: Purpose = Purpose::new("tools.server_id");
    /// The part of a tool's key that stands for its name.
    pub const TOOL_NAME: Purpose = Purpose::new("tools.tool_name");
    /// A tool's hash: everything the screen saw of it.
    pub const TOOL_HASH: Purpose = Purpose::new("tools.tool_hash");
    /// A server's declaration hash: its revision and the hashes of its tools.
    pub const DECLARATION: Purpose = Purpose::new("tools.declaration_hash");
    pub const ALL: [Purpose; 4] = [SERVER, TOOL_NAME, TOOL_HASH, DECLARATION];
}

/// The words its acts end in, and the words its refusals name.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const REGISTERED: Name = Name::new("tools.registered");
    pub const FLAGGED: Name = Name::new("tools.flagged");
    pub const ADMITTED: Name = Name::new("tools.admitted");
    pub const OWNER_ATTESTED: Name = Name::new("tools.owner_attested");
    pub const DELEGATED_ATTESTED: Name = Name::new("tools.delegated_attested");
    pub const STAGED: Name = Name::new("tools.staged");
    pub const CALLED: Name = Name::new("tools.called");
    pub const RECEIPT_WORDS: [Name; 7] = [
        REGISTERED,
        FLAGGED,
        ADMITTED,
        OWNER_ATTESTED,
        DELEGATED_ATTESTED,
        STAGED,
        CALLED,
    ];

    /// The server is not active, its tool is not admitted, or neither the probes nor the Owner vouched for it
    /// (the Setting `tools.call.unqualified` lets a call through without).
    pub const NOT_ADMITTED: Name = Name::new("tools.not_admitted");
    /// The call names another hash than the tool's row holds: the text names the current one.
    pub const STALE_HASH: Name = Name::new("tools.stale_hash");
    /// A schema that does not resolve cannot be built into a call; it is never lifted.
    pub const UNRESOLVED_SCHEMA: Name = Name::new("tools.unresolved_schema");
    pub const INPUT_UNREADABLE: Name = Name::new("tools.input_unreadable");
    pub const NO_SUCH_SERVER: Name = Name::new("tools.no_such_server");
    pub const NO_SUCH_TOOL: Name = Name::new("tools.no_such_tool");
    pub const NO_SUCH_ENTRY: Name = Name::new("tools.no_such_entry");
    /// The tool's row gives another class than the verb called: the text names the verb to call.
    pub const WRONG_CLASS: Name = Name::new("tools.wrong_class");
    /// Only the Owner, by his own call, attests a server or admits a flagged tool.
    pub const OWNER_ONLY: Name = Name::new("tools.owner_only");
    /// The whole listing is refused: a name listed twice, every tool tripped, a document that does not translate.
    pub const LISTING_REFUSED: Name = Name::new("tools.listing_refused");
    /// The transport is named and not built (a child process waits for the runner of fenced programs).
    pub const TRANSPORT_NOT_BUILT: Name = Name::new("tools.transport_not_built");
    /// The slate named is not the accepted slate of this server.
    pub const SLATE_NOT_ACCEPTED: Name = Name::new("tools.slate_not_accepted");
    /// A server of that name stands at this place.
    pub const ALREADY_REGISTERED: Name = Name::new("tools.already_registered");
    /// `tools.admit_flagged` names a tool the screen did not keep out.
    pub const NOT_FLAGGED: Name = Name::new("tools.not_flagged");
    /// The server answered in a way that is no tool reply.
    pub const REPLY_UNREADABLE: Name = Name::new("tools.reply_unreadable");
    /// The server asked something of its own inside its reply (an elicitation, a sampling) that this build does not
    /// answer: the read is refused and nothing is sent for it.
    pub const SERVER_ASKED: Name = Name::new("tools.server_asked");
    /// The server refused the call for its rate (a 429): the text names the wait it gave. The pack sends nothing
    /// again.
    pub const RATE_REFUSED: Name = Name::new("tools.rate_refused");
    /// The tool was accepted under a slate mode (always ask, ask when unsure, or no mode: the ask of its class) that
    /// no call of one tool can be held to yet: the text names the mode and what it waits for. Nothing is planned
    /// and nothing is sent. Only a tool whose row says "always allow" is called.
    pub const MODE_NOT_HONOURED: Name = Name::new("tools.mode_not_honoured");
    /// The tool's data ceiling would bind and nothing can enforce it for what a calling run read (the brief's G8):
    /// no call that could leave is made.
    pub const CEILING_NOT_ENFORCED: Name = Name::new("tools.ceiling_not_enforced");
    /// A write, a send or a destructive call whose outcome no entry of the pack can take (the brief's G19): it is
    /// not journalled and nothing leaves.
    pub const OUTCOME_NOT_TAKEN: Name = Name::new("tools.outcome_not_taken");
    /// A listed tool is described as `Send` and as reaching nobody outside the vault: the listing is refused.
    pub const CLASS_CONTRADICTION: Name = Name::new("tools.class_contradiction");
    pub const ERROR_WORDS: [Name; 21] = [
        MODE_NOT_HONOURED,
        CEILING_NOT_ENFORCED,
        OUTCOME_NOT_TAKEN,
        CLASS_CONTRADICTION,
        NOT_ADMITTED,
        STALE_HASH,
        UNRESOLVED_SCHEMA,
        INPUT_UNREADABLE,
        NO_SUCH_SERVER,
        NO_SUCH_TOOL,
        NO_SUCH_ENTRY,
        WRONG_CLASS,
        OWNER_ONLY,
        LISTING_REFUSED,
        TRANSPORT_NOT_BUILT,
        SLATE_NOT_ACCEPTED,
        ALREADY_REGISTERED,
        NOT_FLAGGED,
        REPLY_UNREADABLE,
        SERVER_ASKED,
        RATE_REFUSED,
    ];
}
