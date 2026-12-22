//! The booking pack in a real, rooted vault through the base host and the Gate: install, call and tick only. Each
//! sentence of the pack's gate (its brief, section 6) that this version can prove is one test, named as the
//! sentence. Every test runs with the REAL pack `calendar` installed beside this one.

mod arrange;
mod deposits;
mod doors;
mod hearing;
mod invite;
mod moves;
mod readers;
mod real_calendar;
// The far side's own acts (authorise, the mood, the ledger) stand for the run that opens the money path (G58).
#[allow(dead_code)]
mod teller;

pub use arrange::*;
