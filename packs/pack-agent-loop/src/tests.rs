//! The declaration and the pure parts of the spine.

use crate::declaration;
use crate::steps::{Half, page_size, step_key};
use core_pack_api::base::fingerprint::{Id, Purpose};

#[test]
fn the_declarations_pin_is_stable() {
    assert_eq!(declaration().pin(), declaration().pin());
}

#[test]
fn the_keys_of_one_run_sort_by_step_with_the_opened_part_first() {
    let run = Id::of(Purpose::new("loop.test.run"), &[b"one"]);
    let keys = [step_key(&run, 0, Half::Opened), step_key(&run, 0, Half::Closed), step_key(&run, 1, Half::Opened), step_key(&run, 256, Half::Opened)];
    assert!(keys.windows(2).all(|pair| pair[0].key < pair[1].key));
}

#[test]
fn a_page_is_never_above_its_most_nor_below_one() {
    assert_eq!(page_size(None, 32, 128), 32);
    assert_eq!(page_size(Some(500), 32, 128), 128);
    assert_eq!(page_size(Some(0), 32, 128), 1);
    // A stored 0 for the most reads as 1.
    assert_eq!(page_size(Some(10), 32, 0), 1);
}
