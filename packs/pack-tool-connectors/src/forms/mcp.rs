//! Companion state and redacted status forms for verified MCP `2026-07-28` servers.
//!
//! Kept in their own table (`tools.mcp.server`, erased with `tools.server`) so every legacy row and
//! wire form in `forms.rs` stays byte-identical.

use crate::forms::{ServerState, Transport};
use core_pack_api::base::fingerprint::Id;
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
