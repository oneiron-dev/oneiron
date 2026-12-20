//! Companion state, redacted status, and quarantined ask forms for verified MCP `2026-07-28`
//! servers.
//!
//! Kept in their own tables (`tools.mcp.server`, `tools.ask.question`, both erased with
//! `tools.server`) so every legacy row and wire form in `forms.rs` stays byte-identical.

use crate::forms::{ServerState, Transport};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::Place;
use serde::{Deserialize, Serialize};

/// Why a verified MCP `2026-07-28` server entered a disabled protocol-drift hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriftReason {
    /// Discovery omitted the pinned revision or selected a conflicting revision.
    DiscoveryConflict,
    /// The far side returned `UnsupportedProtocolVersionError` (`-32022`).
    UnsupportedProtocolVersion,
}

/// Safe, redacted protocol-drift evidence stored when a verified July server is placed on hold.
/// Carries only validated revision identifiers and fixed metadata — never URLs, discovery addresses,
/// login material, or raw remote failure texts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriftHold {
    pub pinned_revision: String,
    pub observed_revisions: Vec<String>,
    pub reason: DriftReason,
    pub detected_at_ms: u64,
    pub generation: u64,
}

/// Companion row binding a verified MCP `2026-07-28` registration (or post-drift recovery guard)
/// to its server, place, registration act, pin, transport, endpoint, and login handle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerRow {
    pub server: Id,
    pub place: Place,
    pub registration_act: Id,
    pub pin: String,
    pub transport: Transport,
    pub endpoint: String,
    pub login: Option<Id>,
    pub generation: u64,
    /// True only when live discovery confirmed `2026-07-28` and no drift hold stands.
    pub verified: bool,
    pub capabilities_tools: bool,
    pub verified_at_ms: u64,
    /// Last refresh attempt moment (ms) for July cadence enforcement under a slower Owner setting.
    pub last_refresh_attempt_ms: Option<u64>,
    /// Present when protocol drift placed this server in a disabled hold.
    pub hold: Option<DriftHold>,
    /// True after drift until fresh Owner registration, consent, and `tools.attest` complete.
    pub requalification_required: bool,
}

/// Safe old/new revision evidence surfaced by `tools.mcp.status` while held.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpDriftEvidence {
    pub pinned_revision: String,
    pub observed_revisions: Vec<String>,
    pub reason: DriftReason,
    pub detected_at_ms: u64,
}

/// Redacted status answered by direct Owner `tools.mcp.status` read.
/// Carries no endpoint, host, discovery address, login handle/value, or raw remote error text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpStatus {
    pub server: Id,
    pub state: ServerState,
    pub pin: String,
    pub generation: u64,
    pub verified: bool,
    pub held: bool,
    pub drift: Option<McpDriftEvidence>,
}

/// Opaque pending/flagged notice returned by the July local writer when a call yields a valid
/// `InputRequiredResult`. Carries exact postcard fields `(handle, digest, flagged)` and no
/// foreign text, login, arguments, or headers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskNotice {
    pub handle: Id,
    pub digest: Id,
    pub flagged: bool,
}

/// Direct human Owner input for `tools.ask.read` (`(server, handle)`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskReadArgs {
    pub server: Id,
    pub handle: Id,
}

/// One inert labelled foreign-data question returned by `tools.ask.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskQuestionView {
    pub label: String,
    pub message: String,
    pub schema_json: String,
}

/// Output of direct human Owner `tools.ask.read`: exact postcard fields
/// `(digest, fixed_rules, questions)`. Flagged questions leave `questions` empty until admitted
/// by exact digest with unchanged screening findings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskReview {
    pub digest: Id,
    pub fixed_rules: Vec<String>,
    pub questions: Vec<AskQuestionView>,
}

/// Direct human Owner input for `tools.ask.admit` (`(server, handle, digest)`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskAdmitArgs {
    pub server: Id,
    pub handle: Id,
    pub digest: Id,
}

/// One resolved, screened MCP `elicitation/create` form question inside a quarantined batch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpAskQuestion {
    pub request_id: String,
    pub message: String,
    pub raw_schema_json: String,
    pub resolved_schema_json: String,
    pub extra_params_json: Option<String>,
}

/// Private server-child row holding a quarantined MCP `InputRequiredResult` batch as inert
/// foreign data (never memory text, instructions, answer history, or a Check-in prompt).
/// Carries no login handle/value, no raw caller arguments, and no request headers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpAskRow {
    pub handle: Id,
    pub digest: Id,
    pub server: Id,
    pub place: Place,
    pub generation: u64,
    pub pin: String,
    pub caller: Holder,
    pub act: Id,
    pub tool: String,
    pub tool_hash: Id,
    pub original_request_digest: Id,
    pub questions_state_digest: Id,
    pub request_state: Option<String>,
    pub result_meta_json: Option<String>,
    pub questions: Vec<McpAskQuestion>,
    pub findings: Vec<String>,
    pub matched_patterns_digest: Id,
    pub admitted_digest: Option<Id>,
    pub admitted_findings: Option<Vec<String>>,
    pub created_at_ms: u64,
}
