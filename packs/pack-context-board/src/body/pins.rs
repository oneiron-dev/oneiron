//! Pins: a row an agent pinned to its board, with the reason. A pin names its row as its source, so it is shown
//! only to a reader of that row and goes with it on an erase: a pin admits nothing.

use super::{Call, unreadable};
use crate::forms::{PinArgs, PinRef, Pinned};
use crate::kinds;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};
use serde::{Deserialize, Serialize};

/// The most bytes of a pin's reason: a ceiling in code.
pub const REASON_MAX_BYTES: usize = 512;
/// The most pins of one reader a frame shows: a ceiling in code.
pub const PINS_SHOWN_MAX: usize = 64;

const PURPOSE_PIN: Purpose = Purpose::new("board.pin");

/// The stored form of a `board.pin` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PinRow {
    pub row: RowKey,
    pub reason: String,
}

/// A pin's key: the pinner, then `/`, then the fingerprint of the place and of the pinned row's key. One pin of
/// one row by one reader at one place.
fn key(call: &Call<'_>, row: &RowKey) -> RowKey {
    let place = postcard::to_allocvec(&call.cx.place).expect("plain data");
    let of_row = Id::of(PURPOSE_PIN, &[&place, row.table.as_str().as_bytes(), &row.key]);
    RowKey::new(kinds::PIN, [call.cx.for_whom.id.to_stored().as_slice(), b"/", of_row.to_stored().as_slice()].concat())
}

pub(crate) fn put(call: &Call<'_>, pin: PinArgs) -> Result<(Pinned, Batch), Refusal> {
    if pin.reason.len() > REASON_MAX_BYTES {
        return Err(unreadable("a pin's reason of more than 512 bytes"));
    }
    let key = key(call, &pin.row);
    let draft = Draft::in_form(key, kinds::PIN, call.cx.place, &PinRow { row: pin.row.clone(), reason: pin.reason }).map_err(|_| unreadable("the pin row"))?;
    // Memory refuses a source the act is not shown: a pin is put only on a row the caller may already read.
    let batch = call.core.memory().put_table_row(call.view, call.kind(&kinds::PIN), &call.writer(), draft, std::slice::from_ref(&pin.row))?;
    Ok((Pinned { row: pin.row }, batch))
}

pub(crate) fn drop(call: &Call<'_>, pin: PinRef) -> (Pinned, Batch) {
    let key = key(call, &pin.row);
    let batch = if call.own_row(&key).is_some() { Batch::new().delete(key) } else { Batch::new() };
    (Pinned { row: pin.row }, batch)
}

/// The reader's pins at the call's place whose rows today's view gives, in key order: the pin and its row.
pub(crate) fn shown(call: &Call<'_>) -> Vec<(PinRow, Row)> {
    let prefix = [call.cx.for_whom.id.to_stored().as_slice(), b"/"].concat();
    call.own_rows(&kinds::PIN, &prefix).into_iter().filter_map(|(_, row)| row.read_in_form::<PinRow>().ok()).filter_map(|pin| call.view.get(&pin.row).map(|row| (pin, row))).take(PINS_SHOWN_MAX).collect()
}
