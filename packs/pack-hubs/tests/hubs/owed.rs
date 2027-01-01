use crate::harness::*;
use pack_hubs::{forms::PackageDone, kinds};

#[test]
fn after_a_close_a_reopen_and_a_tick_the_same_hub_ref_and_package_stand_once() {
    let mut v = Vault::installed();
    let (r, hash) = v.pinned_skill();
    v.fetch(&r);
    let before = v.list();
    v.reopen();
    v.ticks(2);
    assert_eq!(v.list(), before);
    assert_eq!(v.fetch(&r), PackageDone { content_hash: hash, package_changed: false, origin_written: false });
    assert_eq!(v.counts([kinds::PACKAGE, kinds::ORIGIN, kinds::REF]), [1; 3]);
}
