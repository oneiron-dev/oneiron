//! An account at a provider is known by a row, and one request makes one: the doors of a withdraw that meets a
//! make on its way, and of the usual request asked twice while its first make is unresolved.

use crate::harness::*;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_channel_identity::forms::*;
use pack_channel_identity::{keys, kinds, verbs, words};
use proofs_host::done;

const PROVISION: Name = Name::new("mailboxes.provision_committed");

/// The make of a reservation, opened and committed; then the provider's own commit of its `provision` under the
/// row's make key, as it stands in the moment before the make's own batch lands.
fn reserved_opened_and_provisioned_at_the_provider(vault: &mut proofs_host::Vault, provides_the_account: bool) -> (Changed, AddressRow) {
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let reserved: Changed = call(vault, None, verbs::RESERVE, &ReserveArgs { request: request_for(scout, "scout@example.net"), key: login_handle("the key of one request") });
    let opened: Changed = call(vault, None, verbs::OPEN_MAKE, &AddressRef { identity: reserved.identity });
    assert_eq!((opened.identity, opened.state), (reserved.identity, StateSeen::Requested));
    let row = stored::<AddressRow>(vault, &kinds::ADDRESS).pop().expect("the reserved row");
    assert!(row.make_opened && !row.asked, "the row says that its make is asked before any provider is: {row:?}");
    if provides_the_account {
        let request = ProvisionRequest { key: row.asked_under.expect("the make's key"), identity: reserved.identity, platform: EMAIL, address: row.address.clone(), shape: AddressShape::OwnAddress, speaks_for: scout };
        let _: Provisioned = call(vault, None, PROVISION, &request);
        assert_eq!(provider_count(vault, "provisions"), 1, "the provider holds the account; the make's own batch has not landed");
    }
    (reserved, row)
}

/// The window of the second reading: a withdraw that commits after the provision's own commit and before the
/// make's batch. The row's make was opened before the provision was asked, so the withdraw frees nothing on
/// what this machine believes: with no proof from the provider it is refused, the row stands and knows the make's
/// key, the text is reserved by nobody else, and the same request asked again is given the one account.
#[test]
fn a_withdraw_between_the_provisions_own_commit_and_the_makes_batch_frees_nothing_the_row_still_knows_the_account_and_the_request_asked_again_binds_that_one_account() {
    let mut vault = open(Provides::AtOnce);
    let (reserved, row) = reserved_opened_and_provisioned_at_the_provider(&mut vault, true);
    let refused = refusal(&mut vault, None, verbs::WITHDRAW, &AddressRef { identity: reserved.identity });
    assert_eq!(refused.word, words::MAKE_UNRESOLVED, "{refused:?}");
    let courier = id_of(&vault.let_in_agent("Courier", Some(home())));
    let taken = refusal(&mut vault, None, verbs::RESERVE, &ReserveArgs { request: request_for(courier, "scout@example.net"), key: login_handle("another key") });
    assert_eq!(taken.word, words::ADDRESS_TAKEN, "the text of an address whose make is open is free for nobody: {taken:?}");
    let again: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(row.speaks_for, "scout@example.net"));
    assert_eq!((again.identity, again.state), (reserved.identity, StateSeen::Provisioned));
    vault.ticks(3);
    assert_eq!(address(&mut vault, None, reserved.identity).map(|seen| seen.state), Some(StateSeen::Bound));
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [bound] if bound.reference == reference_of(row.asked_under.expect("the make's key"))), "one row, and it names the provider's account: {rows:?}");
    assert_eq!(provider_count(&mut vault, "provisions"), 1, "one account at the provider, and a row knows it");
}

/// A withdraw of a reservation whose make was opened is settled by the provider's `prove`. Not held (the make
/// never left): the row says "not made" and its text is free. Held (told by the reference the provider gave): the
/// row is provisioned, then bound, and is given back as an account is.
#[test]
fn a_withdraw_of_a_reservation_whose_make_was_opened_is_settled_by_prove_not_held_frees_the_text_and_held_keeps_the_account_under_its_row() {
    let mut vault = open(Provides::AtOnceAndProvesNotHeld);
    let (reserved, _) = reserved_opened_and_provisioned_at_the_provider(&mut vault, false);
    let withdrawn: Changed = call(&mut vault, None, verbs::WITHDRAW, &AddressRef { identity: reserved.identity });
    assert_eq!((withdrawn.state, provider_count(&mut vault, "provisions")), (StateSeen::NotMade, 0));
    let courier = id_of(&vault.let_in_agent("Courier", Some(home())));
    let free: Changed = call(&mut vault, None, verbs::RESERVE, &ReserveArgs { request: request_for(courier, "scout@example.net"), key: login_handle("another key") });
    assert_eq!(free.state, StateSeen::Requested, "the text of a make that never left is free");

    // Held: the make's answer was lost after the provider made the account; the row kept the provider's reference.
    let mut vault = open_releasing(Provides::WithNoAnswer);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!(asked.state, StateSeen::Requested);
    let kept: Changed = call(&mut vault, None, verbs::WITHDRAW, &AddressRef { identity: asked.identity });
    assert_eq!(kept.state, StateSeen::Provisioned, "the account is there: the row is not freed");
    vault.ticks(3);
    assert_eq!((address(&mut vault, None, asked.identity).map(|seen| seen.state), provider_count(&mut vault, "provisions")), (Some(StateSeen::Bound), 1));
    let released: Changed = call(&mut vault, None, verbs::RELEASE, &AddressRef { identity: asked.identity });
    assert_eq!((released.state, provider_count(&mut vault, "releases")), (StateSeen::HeldBack, 1), "it is given back as an account is");
}

/// The usual request names the domain alone. Asked twice by the same caller while the first make is unresolved,
/// it is answered the first reservation (and its read is asked once more past the bound): one reservation, one
/// make counted at the provider.
#[test]
fn the_usual_request_asked_twice_by_the_same_caller_while_the_first_is_unresolved_is_one_reservation_and_one_make_at_the_provider() {
    let mut vault = open(Provides::NeverTells);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    done(vault.set(None, keys::SETTLE_READS, Value::Int(1)), &setting_verbs::SET);
    let first: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "example.net"));
    vault.tick_after(60_000);
    vault.tick_after(60_000);
    let reads = |vault: &mut proofs_host::Vault| stored::<AddressRow>(vault, &kinds::ADDRESS).iter().map(|row| row.reads).collect::<Vec<_>>();
    assert_eq!(reads(&mut vault), vec![1], "the bound of the reads is reached");
    let second: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "example.net"));
    assert_eq!((second.identity, second.state), (first.identity, StateSeen::Unresolved), "the same caller is answered their own unresolved reservation");
    vault.tick_after(1_000);
    assert_eq!(reads(&mut vault), vec![2], "one reservation, and its read was asked once more past the bound");
    assert_eq!((provider_count(&mut vault, "provisions"), provider_count(&mut vault, "attempts")), (1, 1), "one make at the provider");
    // Another agent's usual request at the same domain is another address: nobody is answered a row of another's.
    let courier = id_of(&vault.let_in_agent("Courier", Some(home())));
    let other: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(courier, "example.net"));
    assert_ne!(other.identity, first.identity);
    assert_eq!(provider_count(&mut vault, "provisions"), 2);
}

/// The provider's own telling is heard for a make that was opened and whose own batch never landed (the row was
/// never written as asked): "made nothing" ends the row for good, as it does for a make that was asked.
#[test]
fn a_providers_telling_that_it_made_nothing_is_heard_for_a_make_that_was_opened_and_never_written_as_asked_and_the_row_says_not_made() {
    let mut vault = open(Provides::NothingAndTellsSo);
    let (reserved, _) = reserved_opened_and_provisioned_at_the_provider(&mut vault, true);
    assert_eq!(address(&mut vault, None, reserved.identity).map(|seen| seen.state), Some(StateSeen::Requested));
    vault.tick_after(TELLS_AFTER_MS);
    vault.ticks(3);
    assert_eq!(address(&mut vault, None, reserved.identity).map(|seen| seen.state), Some(StateSeen::NotMade), "the provider's own act told it");
}
