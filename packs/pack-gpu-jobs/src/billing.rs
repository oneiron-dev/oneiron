//! What a rented attempt is billed: the least of the quote's maximum, the machine's own measure and the placing
//! side's bracket (from the moment the launch was sent to the moment its end was seen).
//!
//! Ported from the old `crates/oneiron-server/src/gpu_execution_node/issuer/billing.rs`: values in, values out.
#![allow(unused_variables)]

use core_pack_api::rows::scope::Moment;

/// The longest the attempt can have occupied the machine, as the placing side saw it. Old: `Bracket`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bracket {
    pub at_most_ms: u64,
}

/// The bracket from the moment the launch was sent to the moment the end was seen. Old: `bracket`.
pub fn bracket(sent_at: Moment, end_seen_at: Moment) -> Bracket {
    todo!("port issuer/billing.rs: bracket")
}

/// The billed time: the least of `maximum_ms`, the machine's `measured_ms` and the bracket; a measure that is
/// absent limits nothing. Old: `billing`.
pub fn billed_ms(maximum_ms: u64, measured_ms: Option<u64>, bracket: Option<Bracket>) -> u64 {
    todo!("port issuer/billing.rs: billing")
}
