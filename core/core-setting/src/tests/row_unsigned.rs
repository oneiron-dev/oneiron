//! Need G80, the path a pack's key takes: a value at a row with no making (a row of the pack's own kind, which
//! travels by the replica's merge). It is stored unsigned on the machine where it was set, no signed act reaches
//! it, and it leaves by hand with its row, by whatever commit the row leaves this machine's view.

use super::row_place::{ACCOUNT, key_of};
use super::*;

/// The slot of `key` at the account `name`, a row with no making, as the Gate makes it from the row its view holds.
fn at_account(store: &Store, keys: &KeyTable, key: &Name, name: &str) -> (RowPlace, SettingPlace) {
    let row = key_of(&ACCOUNT, name);
    slot_at_row(keys, key, &ACCOUNT, &row, store.snapshot().get(&row).as_ref(), None, None).expect("the account stands")
}
