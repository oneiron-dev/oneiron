//! Secret's pending deposits (card T27): a value is deposited in the keystore before the act that
//! puts it is committed, and stays marked pending until a committed custody record names it. At
//! `open` and at every `tick` the Gate has Secret settle them (`custody::sweep_deposits`): a deposit
//! a committed record names is kept, one that nothing names is dropped with its key. The sweep
//! writes no row: it costs the tick no step and leaves no receipt.

use crate::Gate;
use core_base::register::Refusal;
use core_rows::store::{RowKey, View};
use core_secret::custody::{DepositsSwept, TABLE_CUSTODY};

/// Settles this keystore's pending deposits against the committed custody rows, each read by key. A
/// row that is there and cannot be read stops the sweep with nothing dropped (Secret's rule).
// TRIAL[join-T27-open-acts]: no act names a deposit while it waits (a put carries its value and is never held, `gate.value_never_held`; nothing runs between two entries), so the set of open acts is empty. When `secret.put_args` carries a pending handle, a held put's handle and a handle the host was given and has not called with yet belong in it.
pub(crate) fn sweep(gate: &mut Gate) -> Result<DepositsSwept, Refusal> {
    if gate.keystore.pending_deposits().is_empty() {
        return Ok(DepositsSwept::default());
    }
    let waiting = gate.renewed.pending_deposits();
    let view = gate.store.snapshot();
    let record_of = |secret: &core_secret::SecretId| match view.get(&RowKey::by_id(TABLE_CUSTODY, secret.0)) {
        None => Ok(None),
        // TRIAL[join-b05-3]: the core's verbs still write a custody row in the positional form and Secret's one reader reads the stored form; a row is read in either, and one that reads in neither is Secret's refusal.
        Some(row) => match row.read::<core_secret::CustodyRecord>() {
            Some(record) => Ok(Some(record)),
            None => core_secret::custody::read_custody_record(&row.body).map(Some),
        },
    };
    core_secret::custody::sweep_deposits(&mut gate.keystore, &waiting, &record_of)
}

#[cfg(test)]
mod tests {



    use crate::types::{Times};




    use core_rows::scope::Moment;


    fn at(ms: u64) -> Times {
        Times { recording: Moment(ms), authority: Moment(ms) }
    }
}
