//! The plan of checks of a repository: a checked-in file read from the BASE commit, never from the tree it checks,
//! so a change cannot edit its own checks.
//! Rules over values: no row, no view, no clock and no Setting inside.
// PURE MODULE B: signatures only; the port stands for the old `merge_queue/plan.rs`.
#![allow(unused_variables)]

use crate::check_inputs::CheckCommand;
use crate::contract_oracle::ContractSpec;
use crate::forms::CheckPhase;
use std::collections::BTreeMap;

/// The path of the plan in a repository's tree, as the old records name it.
pub const PLAN_PATH: &str = ".oneiron/checks.json";
/// The one schema version a plan may name.
pub const PLAN_SCHEMA: u8 = 1;

/// A repository's declared checks: the ordered fast and slow commands, and the shared contract-output commands
/// both phases also run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckPlan {
    pub schema_version: u8,
    pub fast: Vec<CheckCommand>,
    pub slow: Vec<CheckCommand>,
    /// Contract name to the command whose output is that contract's observation: exactly `contracts.outputs`.
    pub contract_outputs: BTreeMap<String, CheckCommand>,
    pub contracts: ContractSpec,
}

/// Decodes plan bytes (JSON; an unknown field is refused). A plan that does not decode is a configuration need
/// (`CheckOutcome::CouldNotRun`), never a red verdict. The error names the line and the column.
pub fn decode(bytes: &[u8]) -> Result<CheckPlan, String> {
    todo!()
}

/// The plan's shape rules, the first broken one as a configuration reason: schema 1; a nonempty fast and slow
/// list (an empty list is a configuration need, never an implicit pass); a command for all and only the declared
/// contract outputs; a program in every argv; no NUL in an argv or environment entry, no empty name and no `=` in
/// a name; every declared output a safe relative path, none under git administration; no secret named.
pub fn validate(plan: &CheckPlan) -> Result<(), String> {
    todo!()
}

/// The ordered commands of one phase.
pub fn phase(plan: &CheckPlan, phase: CheckPhase) -> &[CheckCommand] {
    todo!()
}

/// The plan as it was frozen: the exact bytes read from the base commit, and their digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrozenPlan {
    pub bytes: Vec<u8>,
    pub digest: [u8; 32],
}

/// Freezes exact plan bytes (the digest is the core's `fingerprint::file_hash`).
pub fn freeze(bytes: Vec<u8>) -> FrozenPlan {
    todo!()
}

/// The frozen plan, decoded and validated, after its bytes are checked against the frozen digest.
pub fn thaw(frozen: &FrozenPlan) -> Result<CheckPlan, String> {
    todo!()
}
