//! What every pack owes (the guide, part 6): installed and used with no step by hand; close, reopen and tick with
//! the same result once; a second reader who must not see does not see. The erase is in `sentences.rs`.

use crate::harness::*;
use pack_web_access::forms::{KeepArgs, Kept};
use pack_web_access::{verbs, words};

/// A kept page stays kept across a close, a reopen and ticks: a keep after them writes nothing.
#[test]
fn close_reopen_and_tick_give_the_same_result_once() {
    let (mut vault, pages) = vault_with_renderer();
    let address = "https://pages.example.com/kept";
    page(&pages, address, "Kept", "a page kept before the close", &[]);
    let first: Kept = vault.owner(verbs::KEEP, &KeepArgs { address: address.into() }, home());
    vault.close();
    vault.reopen();
    vault.ticks(3);
    let after: Kept = vault.owner(verbs::KEEP, &KeepArgs { address: address.into() }, home());
    assert_eq!((after.page, after.word), (first.page, words::SAME_VERSION));
}
