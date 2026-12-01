//! What is due while a rented attempt runs: checkpoint signals at 50, 80 and 95 percent of its maximum, a warning
//! at 95, a stop at the maximum; and the moment the next paid attempt of a long session is placed.
//!
//! Ported from the old `crates/oneiron/src/gpu_job/step.rs`: values in, values out.
#![allow(unused_variables)]

use core_pack_api::rows::scope::Moment;

/// One thing due at a step. Old: the chunk signals of `observe_gpu_chunk`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// A checkpoint signal at this percent of the maximum (50, 80, 95).
    Checkpoint(u8),
    /// The warning before the stop.
    Warning,
    /// The maximum is reached: stop.
    Stop,
}

/// What became due between `last_step` and `now` for an attempt started at `started_at` with the maximum
/// `maximum_ms`, each once and in order; a step that comes late gives every signal it passed.
/// Old: `gpu_job_step`, `observe_gpu_chunk`, `take_up_gpu_chunk`.
pub fn due(started_at: Moment, maximum_ms: u64, last_step: Moment, now: Moment) -> Vec<Due> {
    todo!("port gpu_job/step.rs: the signals of a step")
}

/// How far past its maximum an attempt ran, when it did. Old: `report_overrun`.
pub fn overrun_ms(maximum_ms: u64, occupied_ms: u64) -> Option<u64> {
    todo!("port gpu_job/step.rs: report_overrun")
}

/// True when the next paid attempt of a long session is due: the run time reached the maximum less
/// `renew_lead_ms` (`gpu.session.renew_lead_ms`).
pub fn renew_due(started_at: Moment, maximum_ms: u64, renew_lead_ms: u64, now: Moment) -> bool {
    todo!("the renewal of a long session, from the open pull request 10521")
}
