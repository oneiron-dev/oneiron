//! HIGH 2 of the reading, on two machines of one vault (the delete that travels, landing 127): `app.state.clear` is a
//! body's plain Delete of each key, so a cleared key is gone on both machines after the exchange and no exchange
//! brings it back; the same key written again later stands on both. What a cleared key leaves behind is looked for
//! in EVERY stored row of both machines (`c-deletetravels-3`: a row that goes with the deleted kind, or is derived
//! from it, is not yet marked with a bare Delete).

use super::*;

/// Every stored row of this machine, of any table, whose key or body holds `value`: its table and kind.
fn rows_holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    every_stored_row(vault).into_iter().filter(|(key, row)| holds(&key.key, value) || holds(&row.body, value)).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect()
}
