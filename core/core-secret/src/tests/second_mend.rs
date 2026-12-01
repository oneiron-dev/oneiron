//! The second mend of Secret (the second reading of the mend after the renewal piece): the lines on the deposit and
//! on a wrapping key's handle, each with the test that shows it.

use super::*;
use crate::custody::{deposit_from, put_deposited};

const FIRST: &str = "stand-in-value-0001";
const SECOND: &str = "stand-in-value-0002";

/// MED (`keystore.rs:385`): a wrapping key's handle that is occupied is refused, never replaced. A draw that
/// repeats the seed of a handle gives no second key under it: the deposit is refused, and the key kept under the
/// handle, with the deposit sealed under it, stays whole (a rollback of the refused deposit reaches neither).
#[test]
fn a_draw_that_repeats_the_seed_of_a_kept_wrapping_handle_is_refused_and_the_kept_key_stays() {
    let mut ks = Keystore::in_memory();
    let (seed_is_next, mut drawn) = (std::cell::Cell::new(true), 0u8);
    let mut draw = |bytes: &mut [u8]| {
        drawn += 1;
        Ok(bytes.fill(if seed_is_next.replace(false) { 7 } else { drawn }))
    };
    let first = deposit_from(&mut ks, SecretValue::from_text(FIRST), None, &mut draw).unwrap();
    seed_is_next.set(true);
    assert_eq!(deposit_from(&mut ks, SecretValue::from_text(SECOND), None, &mut draw).unwrap_err().word, words::DRAW_GAVE_NO_BYTES);
    assert_eq!(ks.pending_deposits().len(), 1);
    let ask = PutAsk { place: world_place(), bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) };
    let kept = put_deposited(&ks, first, ask).unwrap().record;
    assert_eq!(open_version(&ks, &kept, 1).unwrap(), FIRST.as_bytes());
    assert_eq!(ks.mask_known_values(SECOND), SECOND, "nothing of the refused deposit is remembered");
}
