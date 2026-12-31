//! A team starts from a recipe, not a message. A slip can only narrow a start;
//! the caller supplies its bounds separately and the dispatcher resolves every seat.

use super::Narrowing;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TeamDecisionMode {
    Lead,
    Board,
    Committee,
    Vote,
    Market,
    Referee,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TeamConvergence {
    Converge,
    Diverge,
    Phased,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamRoleSlip {
    pub narrowing: Narrowing,
    pub budget_ceiling: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamRoleSpec {
    pub role: String,
    pub definition: Id,
    pub version: Option<u32>,
    pub need: Name,
    pub prompt: RowKey,
    pub slip: TeamRoleSlip,
    pub turn_order: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamPromise {
    pub name: String,
    pub holder_role: String,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamRecipe {
    pub name: String,
    pub roles: Vec<TeamRoleSpec>,
    pub who_decides: TeamDecisionMode,
    pub convergence: TeamConvergence,
    pub promises: Vec<TeamPromise>,
    pub budget_ceiling: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamCallerBounds {
    pub allowed_verbs: Vec<Name>,
    pub allowed_places: Vec<Place>,
    pub budget_ceiling: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamValidateArgs {
    pub recipe: TeamRecipe,
    pub bounds: TeamCallerBounds,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamRoleCard {
    pub role: String,
    pub definition: Id,
    pub resolved_version: u32,
    pub agent: Id,
    pub seat: Name,
    pub slip: TeamRoleSlip,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamApprovalCard {
    pub recipe_name: String,
    pub recipe_hash: [u8; 32],
    pub who_decides: TeamDecisionMode,
    pub convergence: TeamConvergence,
    /// Sum of the role ceilings, or none when any role has no ceiling.
    pub total_budget_ceiling: Option<u64>,
    pub roles: Vec<TeamRoleCard>,
    pub promises: Vec<TeamPromise>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamValidationReport {
    pub valid: bool,
    pub card: TeamApprovalCard,
    pub requires_approval: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamLaunchArgs {
    pub recipe: TeamRecipe,
    pub bounds: TeamCallerBounds,
    pub approved_card_hash: Option<[u8; 32]>,
    pub auto_proceed: bool,
    pub id: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamRoleSpawned {
    pub role: String,
    pub agent: Id,
    pub child: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamLaunched {
    pub team_run: Id,
    pub card: TeamApprovalCard,
    pub spawned: Vec<TeamRoleSpawned>,
}

/// Either a reference to an external verdict or the Owner's own act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TeamOutcomeAnchor {
    HeldOutVerdict(Id),
    OwnerVerdict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamOutcomeArgs {
    pub team_run: Id,
    pub anchor: TeamOutcomeAnchor,
    pub reliability: u32,
    pub edit_cost: u32,
    pub succeeded: bool,
}

/// The outcome verb also accepts an Owner's short note. Without it the wire form is
/// exactly `TeamOutcomeArgs`; the receipt binds the note without copying its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamOutcomeInput {
    pub team_run: Id,
    pub anchor: TeamOutcomeAnchor,
    pub reliability: u32,
    pub edit_cost: u32,
    pub succeeded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "core_pack_api::room_binding::read_tail")]
    pub owner_note: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamOutcomeRecorded {
    pub outcome: Id,
    pub team_run: Id,
    pub reliability: u32,
    pub edit_cost: u32,
    pub succeeded: bool,
}
