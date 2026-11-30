//! FP6: a pin is the plain hash of a declaration's exact canonical bytes, and their first byte is the form, so the
//! form is part of what the pin names.
use super::{install, read_row};
use crate::declaration::{ContentHash, DECLARATION_FORMAT, Version};
use crate::tests::{apply, mail, place, store_with_core};
use core_base::register::Name;

/// FP6: the pin's hash is the plain hash of the bytes the catalogue row holds, those bytes start with the form, and a
/// declaration written in another order of its sets has the same bytes and so the same pin.
#[test]
fn fp6_a_pin_is_the_plain_hash_of_the_canonical_bytes_and_the_form_is_their_first_byte() {
    let d = mail(Version::new(1, 0, 0));
    let bytes = d.encode();
    assert_eq!(bytes.first(), Some(&DECLARATION_FORMAT));
    assert_eq!(d.pin().hash, ContentHash::of(&bytes));
    let mut reordered = d.clone();
    reordered.verbs.reverse();
    assert_eq!(reordered.encode(), bytes, "the canonical bytes do not depend on the order a set was written in");

    let (store, mut w) = store_with_core();
    apply(&mut w, install(&store.snapshot(), &d, place()).expect("installs").1);
    let (_, row) = read_row(&store.snapshot(), &Name::new("mail")).expect("reads").expect("a row");
    assert_eq!(row.held.get(&d.pin().hash), Some(&bytes), "the row holds the exact bytes under their own hash");
}
