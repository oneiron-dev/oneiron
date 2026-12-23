//! The port `experiment.target` of the pack `experiment`, which this pack fills for a skill: its forms are those of the
//! crate `forms-experiment-loop`, written there once. Its names are spelt here, for that pack's code is not linked into
//! this one: a test of this crate holds them to that pack's own.
//!
//! A version of a skill as a campaign names it ([`VersionHash`]) is the 32 bytes of its content hash; the thing of a
//! request is one version of the skill the campaign is about, by its row; and its change is the fork that `skills.fork`
//! wrote, by its row.

use core_pack_api::base::register::Name;

pub use forms_experiment_loop::{
    CompareBytes, CompareRequest, Made, MakeRequest, Ran, RunMeasure, RunRequest, VersionHash,
};

pub const PORT: Name = Name::new("experiment.target");
pub const MAKE: Name = Name::new("experiment.target.make");
pub const RUN: Name = Name::new("experiment.target.run");
pub const COMPARE: Name = Name::new("experiment.target.compare");

/// The names of the six forms, as the port declares them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const MAKE_REQUEST: Name = Name::new("experiment.form.make_request");
    pub const MADE: Name = Name::new("experiment.form.made");
    pub const RUN_REQUEST: Name = Name::new("experiment.form.run_request");
    pub const RAN: Name = Name::new("experiment.form.ran");
    pub const COMPARE_REQUEST: Name = Name::new("experiment.form.compare_request");
    pub const COMPARE_BYTES: Name = Name::new("experiment.form.compare_bytes");
}

/// The axis on which a run reports what it cost: the time its machine was taken, as the training pack names it, on the
/// loop's scale, where the cheaper run stands higher.
pub const OCCUPIED_MS: &str = "occupied_ms";
