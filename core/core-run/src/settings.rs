//! Run declares the lease and Home policy keys. The Gate reads the values in force
//! at each decision; a change does not rewrite the lease of a running try.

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

pub const KEY_TAKEOVER_MODE: Name = Name::new("run.takeover_mode");
pub const KEY_AWAY_GAP_MS: Name = Name::new("run.away_gap_ms");
pub const KEY_CLOCK_MARGIN_MS: Name = Name::new("run.clock_margin_ms");

/// The deployed lease of a try, for both tick and send.
pub const LEASE_MS_DEFAULT: i64 = 60_000;
pub const AWAY_GAP_MS_DEFAULT: i64 = 300_000;
pub const CLOCK_MARGIN_MS_DEFAULT: i64 = 30_000;
/// Today's grace before a machine that is not the home takes a run over
/// (`crates/oneiron/src/agent_dispatch/run_placement.rs:150`, `AGENT_RUN_HANDOVER_GRACE_SECS = 5 * 60`).
pub const TAKE_OVER_WAIT_MS_DEFAULT: i64 = 5 * 60 * 1000;

/// No order: an explicit machine value overrides the vault value. An unreadable
/// takeover mode cannot enable an unwitnessed takeover.
pub fn keys() -> Vec<KeyDecl> {
    let at = [PlaceKind::Vault, PlaceKind::Machine];
    let duration = |key, ms| {
        KeyDecl::new(
            key,
            Value::Int(ms),
            Value::Int(ms),
            CompareRule::NotComparable,
        )
        .at(&at)
    };
    vec![
        duration(KEY_LEASE_MS, LEASE_MS_DEFAULT),
        duration(KEY_TAKE_OVER_WAIT_MS, TAKE_OVER_WAIT_MS_DEFAULT),
        duration(KEY_AWAY_GAP_MS, AWAY_GAP_MS_DEFAULT).risky(),
        duration(KEY_CLOCK_MARGIN_MS, CLOCK_MARGIN_MS_DEFAULT).risky(),
        KeyDecl::new(
            KEY_TAKEOVER_MODE,
            Value::Text("peer_or_owner".into()),
            Value::Text("strict_witness".into()),
            CompareRule::NotComparable,
        )
        .at(&at)
        .risky(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::{Id, Purpose};
    use core_setting::{Caller, KeyTable, MayChange, OwnerGrant, may_change};

    #[test]
    fn each_home_policy_needs_its_own_named_owner_grant() {
        let table = KeyTable::build(keys().into_iter().map(|k| (crate::NOTION, k))).unwrap();
        let grant = Id::of(Purpose::new("test.run.grant"), &[b"policy"]);
        for key in [KEY_TAKEOVER_MODE, KEY_AWAY_GAP_MS, KEY_CLOCK_MARGIN_MS] {
            let mark = table.get(&key).unwrap().set_by;
            let grants = [OwnerGrant {
                grant,
                keys: vec![key.clone()],
            }];
            let caller = Caller {
                is_owner: false,
                owner_grants: &grants,
            };
            assert_eq!(
                may_change(&key, mark, &caller),
                Ok(MayChange::UnderOwnerGrant(grant))
            );
            let revoked = Caller {
                is_owner: false,
                owner_grants: &[],
            };
            let refusal = may_change(&key, mark, &revoked).unwrap_err();
            assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER);
            assert!(refusal.why.contains(key.as_str()));
        }
    }
}
