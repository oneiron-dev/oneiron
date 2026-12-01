//! What every pack owes (the guide, part 6): installed and used with no step by hand; close, reopen and tick with
//! the same result once; a second reader who must not see does not see. The erase is in `sentences.rs`.

use crate::harness::*;
use pack_web_access::forms::{KeepArgs, Kept, Nothing, SourceDescribed};
use pack_web_access::{verbs, words};

/// Installed by the core's verb and used at once: the Owner and a member by the role preset ask what the search
/// provider is. A search is paid: with no line of money at its place it is refused before its body runs, so
/// nothing leaves.
#[test]
fn the_pack_is_installed_and_used_with_no_step_by_hand() {
    let (mut vault, _pages) = vault_with_renderer();
    let described: SourceDescribed = vault.owner(verbs::SOURCE_DESCRIBE, &Nothing, home());
    assert_eq!(described.provider.as_str(), "tavily");
    let mia = vault.let_in("Mia", Some(home()));
    done(vault.call_as(&mia.key, verbs::SOURCE_DESCRIBE, &Nothing, home()), &verbs::SOURCE_DESCRIBE);
    let unpaid = refused(vault.owner_answer(verbs::SEARCH, &pack_web_access::forms::SearchArgs { query: "herons".into(), results: None }, home()));
    assert_eq!(unpaid.word.as_str(), "gate.no_line_of_place", "{unpaid:?}");
}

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

/// A person with no power of the pack at a place keeps nothing there; a member keeps at her own place only.
#[test]
fn a_second_reader_without_the_power_or_at_another_place_does_not_keep_or_see() {
    let (mut vault, pages) = vault_with_renderer();
    let address = "https://pages.example.com/private";
    page(&pages, address, "Private", "a page of the home world", &[]);
    let mia = vault.let_in("Mia", Some(elsewhere()));
    let refusal = refused(vault.call_as(&mia.key, verbs::KEEP, &KeepArgs { address: address.into() }, home()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "no power at the home world: {refusal:?}");
    let hers: Kept = decode(&done(vault.call_as(&mia.key, verbs::KEEP, &KeepArgs { address: address.into() }, elsewhere()), &verbs::KEEP).0);
    let owners: Kept = vault.owner(verbs::KEEP, &KeepArgs { address: address.into() }, home());
    assert_ne!(hers.page, owners.page, "one page per place: hers is not the Owner's");
}
