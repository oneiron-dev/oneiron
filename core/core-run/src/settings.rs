//! The Setting keys Run reads (gate-g7-tick-6, gate-g7-7: "no Setting holds a try's lease").
//! Run sits above Setting: it declares the keys ([`keys`]); the Gate's tables take them, the Gate
//! reads the value in force (`core_setting::value_in_force`) and hands Run the number. Neither key
//! refuses work: no loss of DESIGN.md part 2 rests on how long a lease runs (`NOTES.md`, trial
//! point 2 of the first pass).

use crate::words;
use core_base::register::{Name, Refusal};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};

/// How long a claim's lease and the executor's lease run from a claim or a renewal, in
/// milliseconds (step 3 1.14; one key for both leases, as one renewal moves both: run-11).
pub const KEY_LEASE_MS: Name = Name::new("run.lease_ms");
/// How long a machine that is not the first in the order waits after the executor's lease end
/// before it takes the work over, in milliseconds ("The order of who goes first, and how long the
/// others wait, are Settings", step 3 1.14, the row "take over").
pub const KEY_TAKE_OVER_WAIT_MS: Name = Name::new("run.take_over_wait_ms");

/// Today's executor lease of a send (`crates/oneiron/src/outbound/connector_task.rs:154`,
/// `SEND_EXECUTOR_LEASE_HOLD_SECS = 15 * 60`).
pub const LEASE_MS_DEFAULT: i64 = 15 * 60 * 1000;
/// Today's grace before a machine that is not the home takes a run over
/// (`crates/oneiron/src/agent_dispatch/run_placement.rs:150`, `AGENT_RUN_HANDOVER_GRACE_SECS = 5 * 60`).
pub const TAKE_OVER_WAIT_MS_DEFAULT: i64 = 5 * 60 * 1000;

/// The declarations of Run's keys. Both may sit at the vault and at a machine: a lease and a wait
/// are about how fast one machine's process and network are, so the narrowest row decides, and
/// no row is stricter than another (a longer lease delays a take-over, a shorter one makes more
/// lapses; neither stands before one of the four losses).
// TRIAL[run-17]: the design names the lease and the order as Settings and gives no key, no default and no order; built: two keys with no order, at the vault and a machine, defaults lifted from today's code.
pub fn keys() -> Vec<KeyDecl> {
    let at = [PlaceKind::Vault, PlaceKind::Machine];
    vec![
        KeyDecl::new(KEY_LEASE_MS, Value::Int(LEASE_MS_DEFAULT), Value::Int(LEASE_MS_DEFAULT), CompareRule::NotComparable).at(&at),
        KeyDecl::new(
            KEY_TAKE_OVER_WAIT_MS,
            Value::Int(TAKE_OVER_WAIT_MS_DEFAULT),
            Value::Int(TAKE_OVER_WAIT_MS_DEFAULT),
            CompareRule::NotComparable,
        )
        .at(&at),
    ]
}

fn milliseconds(key: Name, value: &Value, least: i64) -> Result<u64, Refusal> {
    match value.as_int() {
        Some(ms) if ms >= least => Ok(ms as u64),
        _ => Err(Refusal::new(words::NOT_A_DURATION, format!("{key} holds {value:?}, not a number of milliseconds of at least {least}"))),
    }
}

/// The lease in force as the `lease_ms` the moves take: at least one millisecond, so that a claim
/// is never born lapsed.
pub fn lease_ms_of(value: &Value) -> Result<u64, Refusal> {
    milliseconds(KEY_LEASE_MS, value, 1)
}

/// The wait in force, as milliseconds.
pub fn take_over_wait_ms_of(value: &Value) -> Result<u64, Refusal> {
    milliseconds(KEY_TAKE_OVER_WAIT_MS, value, 0)
}

/// The `wait_ms` [`take_over`](crate::take_over) takes on this machine: the home machine goes
/// first, at the lease end; every other machine waits `others_wait_ms` after it (today's order,
/// `crates/oneiron/src/agent_dispatch/run_handover.rs:13-15`: "at expiry when it is the vault's
/// elected home node, else a grace later"). `home` is the Gate's one answer (card T13), the value
/// a claim of a due item takes: with no home in force every machine waits.
// TRIAL[join-run-take-over-wait]: not joined. No step of the Gate's tick takes a lapsed try over: its step "lapsed" closes this machine's own tries (`lease_over`) and nothing calls `take_over` or `take_over_as` or reads `run.take_over_wait_ms`, so "the home goes first" is held by Run's own tests alone. The step that takes work over on a machine named for it hands this function the tick's answer to "is this the home" and the key's value in force.
pub fn take_over_wait(home: crate::Home, others_wait_ms: u64) -> u64 {
    if home == crate::Home::ThisMachine { 0 } else { others_wait_ms }
}
