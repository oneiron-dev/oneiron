//! The write-off of a try whose end cannot be confirmed: an Owner may write it off after the bound.
//!
//! Ported from the old `crates/oneiron/src/gpu_job/write_off.rs`: values in, values out.
#![allow(unused_variables)]

use crate::forms::AttemptPhase;
use core_pack_api::rows::scope::Moment;

/// `Ok` when an attempt in `phase`, unconfirmed since `since`, may be written off at `now` under the wait
/// `wait_ms` (`gpu.write_off.wait_ms`); `Err` with the moment from which it may. An attempt that is not
/// unconfirmed is never written off (`Err(None)`). Old: `write_off_gpu_job`'s checks.
pub fn may_write_off(phase: AttemptPhase, since: Moment, wait_ms: u64, now: Moment) -> Result<(), Option<Moment>> {
    todo!("port gpu_job/write_off.rs: the bound of a write-off")
}
