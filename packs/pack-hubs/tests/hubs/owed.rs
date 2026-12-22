//! The four every pack owes (the guide, part 6). The second reader is the test of sentence 6.

use crate::harness::*;
use pack_hubs::forms::*;
use pack_hubs::{kinds};

#[test]
fn after_a_close_a_reopen_and_a_tick_the_same_hub_ref_and_package_stand_once() {
    let mut vault = Vault::installed();
    let (hub, hash) = vault.hub_following_the_skill();
    vault.fetch(hub, REF);
    let before = vault.list();
    vault.close();
    vault.reopen();
    vault.ticks(2);
    assert_eq!(vault.list(), before);
    assert_eq!(vault.fetch(hub, REF), PackageDone { content_hash: hash.clone(), package_changed: false, origin_written: false }, "a second fetch of the same bytes keeps nothing more");
    assert_eq!((vault.stored_in(&kinds::PACKAGE), vault.stored_in(&kinds::ORIGIN), vault.stored_in(&kinds::REF)), (1, 1, 1));
}
