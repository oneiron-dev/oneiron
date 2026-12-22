//! Need G37: the text operations of a document, made apart on two machines, meet through `receive` as ordinary
//! rows: each machine takes the other's in, and both read one text and index one entry by Memory's ONE fold.

use crate::behind::units_for_peer;
use crate::tests::*;

fn send(from: &Copy, to: &mut Copy, v: &Vault) {
    let units = units_for_peer(&from.view(), &v.machines, &v.full(to.me), None);
    to.take_all(v, from.me, &units);
}
