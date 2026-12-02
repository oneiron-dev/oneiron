//! The exact inputs one check runs on and their ONE canonical digest. Nothing hashes these inputs a second way.
//! Rules over values: no row, no view, no clock and no Setting inside.
// PORTED FROM crates/oneiron/src/merge_queue/check_inputs.rs @ fc850abbb26

use crate::forms::CheckPhase;
use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeMap;

/// One declared command of a repository: an exact argv with an explicit environment. No shell.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CheckCommand {
    pub argv: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// The toolchain and platform the command is pinned to, as the plan declares them: what the fence is asked for.
    pub platform: BTreeMap<String, String>,
    pub declared_outputs: Vec<String>,
    /// The names of the secrets the command asks for. A plan that names one does not validate.
    pub secrets: Vec<String>,
}

/// The effective values a check runs under, inherited defaults included.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CheckEnvironment {
    /// The name of the fence (`sandbox-runner`'s), and whether the machine proved it.
    pub fence: String,
    pub fence_proved: bool,
    /// The value of `queue.check.network`.
    pub network: String,
    /// The sorted names of the environment, and one digest of the whole map. No value.
    pub names: Vec<String>,
    pub digest: [u8; 32],
    /// The check reads the live world.
    pub reads_world: bool,
}

/// Everything one check's result depends on.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CheckInputs {
    pub repository: Id,
    /// The staged commit whose tree is checked.
    pub tree: Id,
    /// The commit the tree was staged on: the plan is read from it.
    pub base: Id,
    /// The contract baseline the verdict compares to; `None` while the baseline itself is checked.
    pub baseline: Option<Id>,
    /// The digest of the frozen plan's bytes.
    pub plan_digest: [u8; 32],
    /// The check's item, as the repository's list spells it.
    pub item: String,
    pub phase: CheckPhase,
    /// The phase's ordered commands, exactly as the plan froze them.
    pub commands: Vec<CheckCommand>,
    /// The shared contract-output commands, by contract name.
    pub contract_outputs: BTreeMap<String, CheckCommand>,
    pub environment: CheckEnvironment,
    /// THE CANDIDATE the check was asked for (the old inputs' target named its batch): the batch of the request,
    /// which a batch of survivors shares with the quarantined batch it came from. A verdict the queue asked for is
    /// bound to it: it stands for that request's paths (the halving and the survivors ask for no tree twice) and
    /// is found again for no other request's landing, though the tree is the same. `None` for a check a run
    /// recorded in its own work area, which no landing counts.
    pub asked_for: Option<Id>,
}

/// The one domain-separated canonical digest of these inputs (the core's fingerprint under
/// `purposes::CHECK_INPUTS`). Equal inputs give an equal digest on every machine; a difference in any field gives
/// another.
pub fn digest(inputs: &CheckInputs) -> Id {
    Id::of_record(crate::purposes::CHECK_INPUTS, inputs).expect("the inputs of a check are plain data: ids, names, numbers and bytes")
}

/// Whether a verdict on the same digest may stand for a new run. A check whose fence was not proved depends on
/// its machine's own state and is never reused. A check that could reach a network or that reads the live world
/// is reused only when `reuse_world_checks` (the value of `queue.reuse.world_checks`) is on. No freshness window
/// exists.
pub fn reusable(inputs: &CheckInputs, reuse_world_checks: bool) -> bool {
    let sealed_from_the_world = inputs.environment.network == crate::declaration::NETWORK_NONE && !inputs.environment.reads_world;
    inputs.environment.fence_proved && (sealed_from_the_world || reuse_world_checks)
}
