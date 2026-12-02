//! What every pack owes (the guide, part 6): installed and used with no step by hand; close, reopen and tick with
//! the same result once; a second reader who must not see does not see. The erase is in `sentences.rs`.

use crate::harness::*;
use pack_web_access::forms::{KeepArgs, Kept, Nothing, SourceDescribed};
use pack_web_access::{verbs, words};

/// Installed by the core's verb and used at once: the Owner and a member by the role preset ask what the search
/// provider is. A search at a shipped provider asks no money (the lead's ruling: nothing is sent to a paid provider
/// until WEB-N2): with no account connected it is refused `web.not_connected`, and nothing leaves.
#[test]
fn the_pack_is_installed_and_used_with_no_step_by_hand() {
    let (mut vault, _pages) = vault_with_renderer();
    let described: SourceDescribed = vault.owner(verbs::SOURCE_DESCRIBE, &Nothing, home());
    assert_eq!(described.provider.as_str(), "tavily");
    let mia = vault.let_in("Mia", Some(home()));
    done(vault.call_as(&mia.key, verbs::SOURCE_DESCRIBE, &Nothing, home()), &verbs::SOURCE_DESCRIBE);
    let unsent = refused(vault.owner_answer(verbs::SEARCH, &pack_web_access::forms::SearchArgs { query: "herons".into(), results: None }, home()));
    assert_eq!(unsent.word, pack_web_access::words::NOT_CONNECTED, "{unsent:?}");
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

/// Custody's proof, not the pack's (no part of sentence 5): the provider's key is in no row, with the key placed in the
/// provider's own header (`x-api-key`, as Exa takes it): the Owner puts the key in custody bound to the account,
/// the destination and `web.search`, an admin's connect keeps its handle, and a search is tried. No stored row holds
/// the key's bytes, and the account row holds the handle alone. (The search itself is refused
/// `web.paid_search_not_sent` and sends nothing: WEB-N2.)
#[test]
fn a_providers_key_placed_in_its_own_header_is_in_no_stored_row() {
    use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
    use core_secret::broker::{Binding, Destination, Placement};
    use pack_web_access::forms::{ProviderAccount, SearchArgs};
    use pack_web_access::{keys, provider_account_id};
    const KEY: &[u8] = b"stand-in-key-0001-for-a-search-provider";
    let (mut vault, _pages) = vault_with_renderer();
    done(vault.set(None, keys::SEARCH_PROVIDER, core_pack_api::decls::setting::Value::Text("exa".into())), &keys::SEARCH_PROVIDER);
    let binding = Binding { account: provider_account_id("exa"), destination: Destination { host: "api.exa.ai".into(), subdomains: false }, purpose: verbs::SEARCH };
    let kept: PutDone = vault.owner(core_pack_api::base::register::Name::new("secret.put"), &PutArgs { bindings: vec![binding], placement: Placement::Header("x-api-key".into()), paid: true, value: KEY.to_vec() }, core_vault::log::log_place());
    let account = ProviderAccount { provider: core_pack_api::base::register::Name::new("exa"), login: kept.secret.0 };
    let connected: ProviderAccount = vault.owner(verbs::PROVIDER_CONNECT, &account, home());
    assert_eq!(connected, account);
    let _tried = vault.owner_answer(verbs::SEARCH, &SearchArgs { query: "grey herons".into(), results: None }, home());
    vault.ticks(2);
    assert!(!vault.tables_holding(&kept.secret.0.to_stored()).is_empty(), "the account row names the key's handle");
    assert_eq!(vault.tables_holding(KEY), Vec::<String>::new(), "no stored row holds the key");
}

/// The provider account's row is keyed by the provider AND the place (the second reading's MED): an admin's connect
/// at a second place leaves the first place's row, so each place keeps its own handle.
#[test]
fn a_provider_connected_at_two_places_keeps_one_row_at_each() {
    use pack_web_access::forms::ProviderAccount;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    let (mut vault, _pages) = vault_with_renderer();
    let handle = |place: &[u8]| Id::of(Purpose::new("web.gate_test"), &[b"a kept key's handle", place]);
    let at_home = ProviderAccount { provider: core_pack_api::base::register::Name::new("exa"), login: handle(b"home") };
    let at_the_other = ProviderAccount { login: handle(b"other"), ..at_home.clone() };
    let _: ProviderAccount = vault.owner(verbs::PROVIDER_CONNECT, &at_home, home());
    let _: ProviderAccount = vault.owner(verbs::PROVIDER_CONNECT, &at_the_other, elsewhere());
    let stored = vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_web_access::kinds::PROVIDER_ACCOUNT);
    let mut rows: Vec<ProviderAccount> = stored.map(|(_, row)| row.read_in_form::<ProviderAccount>().expect("an account row")).collect();
    rows.sort_by_key(|row| row.login.to_stored());
    let mut both = vec![at_home, at_the_other];
    both.sort_by_key(|row| row.login.to_stored());
    assert_eq!(rows, both, "one row at each place, the first not replaced");
}
