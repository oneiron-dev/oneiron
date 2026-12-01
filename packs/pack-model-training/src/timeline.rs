//! A run's data timeline: where a run changed its data mixture or restarted from an earlier checkpoint, so its record
//! says which mixture trained which interval (a final hash of the set alone cannot). Planned phases stay apart from
//! executed ones, and a failed or aborted attempt stays on the record.
//!
//! COPY of old `crates/oneiron/src/training_pack/timeline.rs` with the record types of old
//! `crates/oneiron-records/src/training_pack/timeline.rs`. Changed: the error type (a sentence, not the engine's
//! error), the hashes are plain bytes in postcard (no hex text), and the read of the trainer's JSON receipt is not
//! carried: a returned timeline arrives in the port's own form. Every rule of `validate` is kept, in its order.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A point inside one run: the optimizer step and the tokens trained so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingBoundary {
    pub step: u64,
    pub tokens: u64,
}

impl TrainingBoundary {
    /// The run's start, at its starting checkpoint.
    pub const START: Self = Self { step: 0, tokens: 0 };
}

/// The earlier checkpoint a phase restarted from, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentCheckpoint {
    pub step: u64,
    pub hash: [u8; 32],
    pub reason: String,
}

/// How an executed phase ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhaseOutcome {
    Completed,
    Failed,
    Aborted,
}

/// A data mixture, pinned by the hash of its definition, with the weight of each source in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixturePin {
    pub definition: [u8; 32],
    pub weights: BTreeMap<String, f64>,
}

/// One phase of the recipe's schedule: from this boundary on, this mixture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedPhase {
    pub from: TrainingBoundary,
    pub mixture: MixturePin,
}

/// One phase as it ran, a failed or aborted attempt included.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutedPhase {
    pub from: TrainingBoundary,
    pub to: TrainingBoundary,
    pub mixture: MixturePin,
    /// The earlier checkpoint this phase restarted from; none when it went on from where the phase before it ended.
    pub parent: Option<ParentCheckpoint>,
    pub outcome: PhaseOutcome,
}

/// The phases the recipe planned, and apart from them the phases that ran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataTimeline {
    pub planned: Vec<PlannedPhase>,
    pub executed: Vec<ExecutedPhase>,
}

impl DataTimeline {
    /// At least one executed phase; planned phases start at rising steps; every phase checked against the one before.
    pub fn validate(&self) -> Result<(), String> {
        if self.executed.is_empty() {
            return Err("the training receipt's data timeline names no executed phase".into());
        }
        let mut last_step = None;
        for phase in &self.planned {
            phase.mixture.validate()?;
            if last_step.is_some_and(|step| phase.from.step <= step) {
                return Err("the training receipt's planned phases must start at rising steps".into());
            }
            last_step = Some(phase.from.step);
        }
        let mut previous = None;
        for phase in &self.executed {
            phase.validate(previous)?;
            previous = Some(phase);
        }
        Ok(())
    }
}

impl ExecutedPhase {
    /// A phase ends at or after its start. A restart names a non-blank reason and a checkpoint at or before its
    /// start; a phase that goes on starts where a completed phase before it ended (the first at the run's start),
    /// never after a failed or aborted one.
    fn validate(&self, previous: Option<&Self>) -> Result<(), String> {
        self.mixture.validate()?;
        if self.to.step < self.from.step || self.to.tokens < self.from.tokens {
            return Err("a phase in the training receipt's data timeline ends before it starts".into());
        }
        if let Some(parent) = &self.parent {
            if parent.reason.trim().is_empty() || parent.step > self.from.step {
                return Err("a restart in the training receipt's data timeline names its reason and an earlier checkpoint".into());
            }
            return Ok(());
        }
        let went_on = match previous {
            None => self.from == TrainingBoundary::START,
            Some(previous) => previous.outcome == PhaseOutcome::Completed && self.from == previous.to,
        };
        if !went_on {
            return Err("a phase in the training receipt's data timeline that names no parent checkpoint goes on from where a completed phase ended".into());
        }
        Ok(())
    }
}

impl MixturePin {
    /// Every source is named, every weight finite and nonnegative, and not all of them zero.
    fn validate(&self) -> Result<(), String> {
        let named = self.weights.keys().all(|source| !source.trim().is_empty());
        let finite = self.weights.values().all(|weight| weight.is_finite() && *weight >= 0.0);
        if !named || !finite || !self.weights.values().any(|weight| *weight > 0.0) {
            return Err("a mixture in the training receipt's data timeline names each source with a finite, nonnegative weight, not all zero".into());
        }
        Ok(())
    }
}
