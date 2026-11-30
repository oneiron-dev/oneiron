//! The sealed copy for a legal order (ARCH-0038 `#legal-hold-clone-ruling`) under the owner's
//! ruling: a sealed row is sealed from everyone else, and the Owner opens it.

use super::tests::SealForTheOwner;
use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Draft, RowKey, Stamp};
use core_secret::{FileKey, SealPurpose};
use core_store::Store;
use std::collections::BTreeSet;

const P: Purpose = Purpose::new("test.replica_legal");
const NOTE: Name = Name::new("test.note");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

/// The copy opens for the Owner's key alone, under the binding of its order and its source: not
/// with a key of the machine that made it, not under another order. Its bytes read as no image, so
/// nothing brings it back into a live vault (ME20, RP2).
#[test]
fn a_legal_copy_is_sealed_for_the_owner_alone_and_never_comes_back_in() {
    let place = Place::whole_world(id("world"));
    let (store, mut wh) = Store::open_in_memory();
    let stamp = Stamp { who: id("owner"), when: Moment(1), basis: id("act"), machine: id("machine") };
    let rows = Batch::new()
        .put(core_rows::store::storage_id_draft(id("source"), place))
        .put(Draft::of(RowKey::new(NOTE, b"held".to_vec()), NOTE, place, &"under the order".to_string()));
    wh.apply(Change::from_batch(rows, &stamp)).expect("lands");
    let owner = FileKey::generate();
    let order = LegalOrder { order: id("order"), rows: [RowKey::new(NOTE, b"held".to_vec())].into_iter().collect(), places: vec![] };
    let (copy, _) = make_sealed_copy(&store.snapshot(), &order, &SealForTheOwner(&owner), Moment(2)).expect("made");
    assert!(owner.open_for(SealPurpose::Image, &copy.binding(), copy.sealed()).is_some(), "the Owner opens it");
    let makers_own = FileKey::generate();
    assert!(makers_own.open_for(SealPurpose::Image, &copy.binding(), copy.sealed()).is_none(), "a key of the machine that made it does not");
    let other_order = legal_copy_binding(id("another order"), id("source"));
    assert!(owner.open_for(SealPurpose::Image, &other_order, copy.sealed()).is_none(), "nor the Owner under another order's binding");
    assert!(SavedImage::from_bytes(copy.sealed()).is_none(), "the sealed bytes are no image to restore");
    let none = LegalOrder { order: id("none"), rows: BTreeSet::new(), places: vec![] };
    assert!(make_sealed_copy(&store.snapshot(), &none, &SealForTheOwner(&owner), Moment(2)).is_err());
}
