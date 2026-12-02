//! The sentences of the pack's gate, one test each, named as the sentence (or as the part of it that the core
//! carries today; `NOTES.md` says which sentence is not passed, and for which need).

use crate::harness::*;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_gate::host::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use core_setting::{ChangeRow, TABLE_CHANGE};
use pack_channel_identity::forms::*;
use pack_channel_identity::{address_id, keys, kinds, verbs, words};
use proofs_host::{done, refused};
use std::collections::BTreeMap;

const DAYS_90_MS: u64 = 7_776_000_000;

/// Sentence 1, the part the core carries (the login's custody is need G18, the ask of the send is the sender's):
/// a person binds an account they already have; on a new thread `identity.select` gives it by a rule row, the
/// passport is written at the first send; it cannot be rotated or held back, and after `identity.unbind` the
/// thread has no speaker: never another address.
#[test]
fn a_person_binds_an_account_they_have_select_gives_it_by_a_rule_row_the_first_send_writes_the_passport_and_it_is_never_rotated_or_held_back() {
    let mut vault = open(Provides::AtOnce);
    let bea = vault.let_in("Bea", Some(home()));
    let account = bind(&mut vault, Some(&bea), "Bea@Example.COM");
    let seen = address(&mut vault, Some(&bea), account).expect("her account");
    assert_eq!((seen.address.as_str(), seen.shape, seen.face, seen.speaks_for, seen.state), ("bea@example.com", AddressShape::Delegated, Face::OwnerAccount, id_of(&bea), StateSeen::Bound));
    assert_eq!(seen.start_mode, Some(Name::new("always_ask")), "the mode its sends start at is the Setting's value at the binding");
    let thread = thread(&mut vault, Some(&bea), "a deal about the lease");
    let chosen: Selected = call(&mut vault, Some(&bea), verbs::SELECT, &select(&thread, Some(Relationship::WorkDeal)));
    assert_eq!((chosen.identity, chosen.address.as_str(), chosen.face, chosen.pinned), (account, "bea@example.com", Face::OwnerAccount, false), "the rule row for a work deal names the owner's own account");
    let pinned: Pinned = call(&mut vault, Some(&bea), verbs::PIN, &PinArgs { thread: thread.clone(), identity: account });
    assert_eq!(pinned, Pinned { identity: account, state: PinState::Written });
    let again: Selected = call(&mut vault, Some(&bea), verbs::SELECT, &select(&thread, Some(Relationship::WorkDeal)));
    assert_eq!((again.identity, again.pinned), (account, true), "the passport chooses now");
    // The Owner holds both verbs; neither is offered for an account the vault does not own (a member holds neither).
    for verb in [verbs::ROTATE, verbs::RELEASE] {
        let not_offered = refusal(&mut vault, None, verb.clone(), &AddressRef { identity: account });
        assert_eq!(not_offered.word, words::NOT_OFFERED, "{verb} of an account the vault does not own: {not_offered:?}");
    }
    let unbound: Changed = call(&mut vault, Some(&bea), verbs::UNBIND, &AddressRef { identity: account });
    assert_eq!(unbound.state, StateSeen::Ended);
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [row] if row.login.is_none()), "the row names no login's handle after the unbind: {rows:?}");
    let gone = refusal(&mut vault, Some(&bea), verbs::SELECT, &select(&thread, Some(Relationship::WorkDeal)));
    assert_eq!(gone.word, words::NONE_FITS, "{gone:?}");
}

/// The rule rows as the Owner sets them: the row for a work deal names the agent's own address.
fn work_deals_go_to_the_agents_address() -> Value {
    let row = [("id", "builtin.work_deal"), ("relationship", "work_deal"), ("face", "agent_named_address")];
    Value::List(vec![Value::Map(row.into_iter().map(|(name, word)| (name.to_owned(), Value::Text(word.to_owned()))).collect::<BTreeMap<_, _>>())])
}

/// Sentence 2, first half: after the rule row is changed, a send on the same thread still goes under the old mask.
#[test]
fn after_the_rule_row_is_changed_a_send_on_the_same_thread_still_goes_under_the_old_mask() {
    let mut vault = open(Provides::AtOnce);
    let scout = vault.let_in_agent("Scout", Some(home()));
    let (account, other) = (bind(&mut vault, None, "owner@example.com"), bind(&mut vault, None, "owner@example.org"));
    let own: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(id_of(&scout), "scout@example.net"));
    vault.ticks(3);
    assert_eq!(address(&mut vault, None, own.identity).map(|seen| seen.state), Some(StateSeen::Bound));
    let first = thread(&mut vault, None, "the lease");
    // The Owner pins the one of his two accounts he sends under (two live addresses of one face: he names one).
    let _: Pinned = call(&mut vault, None, verbs::PIN, &PinArgs { thread: first.clone(), identity: account });
    let chosen: Selected = call(&mut vault, None, verbs::SELECT, &select(&first, Some(Relationship::WorkDeal)));
    assert_eq!((chosen.identity, chosen.pinned), (account, true));
    done(vault.set(None, keys::SELECT_RULES, work_deals_go_to_the_agents_address()), &setting_verbs::SET);
    let second = thread(&mut vault, None, "the survey");
    let on_a_new_thread: Selected = call(&mut vault, Some(&scout), verbs::SELECT, &select(&second, Some(Relationship::WorkDeal)));
    assert_eq!((on_a_new_thread.identity, on_a_new_thread.pinned), (own.identity, false), "the changed rule row is in force on a new thread: the agent's address speaks");
    let for_the_owner = refusal(&mut vault, None, verbs::SELECT, &select(&second, Some(Relationship::WorkDeal)));
    assert_eq!(for_the_owner.word, words::NONE_FITS, "the changed rule names the agent's face, and no address of that face speaks for the Owner: {for_the_owner:?}");
    let on_the_old: Selected = call(&mut vault, None, verbs::SELECT, &select(&first, Some(Relationship::WorkDeal)));
    assert_eq!((on_the_old.identity, on_the_old.pinned), (account, true), "the thread that was spoken on keeps its mask");
    // A pin of the other address is refused: only the owner's change (`identity.repin`) replaces a passport.
    let pinned = refusal(&mut vault, None, verbs::PIN, &PinArgs { thread: first.clone(), identity: other });
    assert_eq!(pinned.word, words::THREAD_PINNED, "{pinned:?}");
    let replaced: Pinned = call(&mut vault, None, verbs::REPIN, &PinArgs { thread: first.clone(), identity: own.identity });
    assert_eq!(replaced, Pinned { identity: own.identity, state: PinState::Replaced });
}

/// Sentence 2, second half: two machines that send first on one thread with two addresses leave one passport.
#[test]
fn two_machines_that_send_first_on_one_thread_with_two_addresses_leave_one_passport() {
    let mut vault = open(Provides::AtOnce);
    let bea = vault.let_in("Bea", Some(home()));
    let (one, two) = (bind(&mut vault, Some(&bea), "bea@example.com"), bind(&mut vault, Some(&bea), "bea@example.org"));
    let thread = thread(&mut vault, Some(&bea), "the lease");
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    let here: Pinned = vault.done_by(Some(bea.key), verbs::PIN, &PinArgs { thread: thread.clone(), identity: one }, home());
    let there: Pinned = second.done_by(Some(bea.key), verbs::PIN, &PinArgs { thread: thread.clone(), identity: two }, home());
    assert_eq!((here.state, there.state), (PinState::Written, PinState::Written), "each machine wrote first: they have not met");
    vault.exchange_with(&mut second);
    let mut masks = Vec::new();
    for machine in [&mut vault, &mut second] {
        let rows: Vec<PassportRow> = stored(machine, &kinds::PASSPORT);
        assert_eq!(rows.len(), 1, "one passport for the thread on each machine: {rows:?}");
        let ReadAnswer::Passport(Some(passport)) = machine.done_by(Some(bea.key), verbs::READ, &ReadArgs::Passport { thread: thread.clone() }, home()) else { panic!("the thread has a passport") };
        masks.push(passport.identity);
    }
    assert_eq!(masks[0], masks[1], "the two machines name the same address");
    assert!(masks[0] == one || masks[0] == two);
    // The writer whose pin did not stand is refused when it pins again: nothing flips the mask.
    let loser = if masks[0] == one { two } else { one };
    for machine in [&mut vault, &mut second] {
        let refusal = refused(machine.call_as(&bea.key, verbs::PIN, &PinArgs { thread: thread.clone(), identity: loser }, home()));
        assert_eq!(refusal.word, words::THREAD_PINNED, "{refusal:?}");
    }
}

/// Sentence 4: `identity.request` through a test provider makes one request there; the address is `requested`,
/// then `provisioned` on the outcome, then `bound`; an outcome that is not known is looked up through `prove` and
/// no second request is made; after a close, a reopen and a tick the provider was asked once.
#[test]
fn a_request_makes_one_request_at_the_provider_the_address_is_requested_then_provisioned_on_the_outcome_then_bound_an_unknown_outcome_is_looked_up_through_prove_and_after_a_close_a_reopen_and_a_tick_the_provider_was_asked_once() {
    let mut vault = open(Provides::WithNoAnswer);
    let owner = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(owner, "scout@example.net"));
    assert_eq!(asked.state, StateSeen::Requested, "the provider's answer was lost: the outcome is not known");
    let state = |vault: &mut proofs_host::Vault| address(vault, None, asked.identity).map(|seen| seen.state);
    assert_eq!((provider_count(&mut vault, "provisions"), state(&mut vault)), (1, Some(StateSeen::Requested)));
    // Before the look-up is due nothing moves.
    vault.tick_after(1_000);
    assert_eq!(state(&mut vault), Some(StateSeen::Requested));
    // The look-up through `prove`: the outcome is known, the address is provisioned.
    vault.tick_after(60_000);
    assert_eq!(state(&mut vault), Some(StateSeen::Provisioned));
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [row] if row.login == Some(login_handle("scout@example.net"))), "the row names the handle of the login the provider keeps: {rows:?}");
    // The next firing gives it to its person: bound.
    vault.tick_after(1_000);
    assert_eq!(state(&mut vault), Some(StateSeen::Bound));
    assert_eq!(provider_count(&mut vault, "provisions"), 1, "no second request was made");
    vault.close();
    vault.reopen();
    vault.ticks(3);
    assert_eq!((provider_count(&mut vault, "provisions"), state(&mut vault)), (1, Some(StateSeen::Bound)), "after a close, a reopen and a tick the provider was asked once");
    // A second request for the address its person holds already asks nothing of the provider.
    let again: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(owner, "scout@example.net"));
    assert_eq!((again.identity, again.state), (asked.identity, StateSeen::Bound));
    assert_eq!(provider_count(&mut vault, "provisions"), 1);
}

/// Sentence 5: a released address of the vault's own is `held_back`: a request for it for another agent inside
/// `identity.release.hold` answers `identity.held_back`, and what arrives for it is still routed; an agent cannot
/// shorten the hold, the Owner can, and the change is in the list of changes.
#[test]
fn a_released_address_of_the_vaults_own_is_held_back_a_request_for_it_for_another_agent_inside_the_hold_answers_identity_held_back_what_arrives_is_still_routed_an_agent_cannot_shorten_the_hold_the_owner_can_and_the_change_is_in_the_list_of_changes() {
    let mut vault = open(Provides::AtOnce);
    let scout = vault.let_in_agent("Scout", Some(home()));
    let other = vault.let_in_agent("Courier", Some(home()));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(id_of(&scout), "scout@example.net"));
    vault.ticks(3);
    let now = vault.now();
    let released: Changed = call(&mut vault, None, verbs::RELEASE, &AddressRef { identity: asked.identity });
    let until = released.held_back_until.expect("a held-back address says until when").0;
    assert_eq!(released.state, StateSeen::HeldBack);
    assert!(until >= now + DAYS_90_MS - 1_000 && until <= now + DAYS_90_MS + 60_000, "the hold is the Setting's 90 days from the release: {until} against {now}");
    assert_eq!(provider_count(&mut vault, "releases"), 1, "the provider was told once");
    let held = refusal(&mut vault, None, verbs::REQUEST, &request_for(id_of(&other), "scout@example.net"));
    assert_eq!(held.word, words::HELD_BACK, "{held:?}");
    assert!(held.why.contains(keys::RELEASE_HOLD.as_str()), "the refusal names the Setting that would let the act through: {}", held.why);
    assert_eq!(provider_count(&mut vault, "provisions"), 1, "the refused request reached no provider");
    let route: ReadAnswer = call(&mut vault, None, verbs::READ, &ReadArgs::Route { platform: EMAIL, address: "scout@example.net".into() });
    assert_eq!(route, ReadAnswer::Route(Some(id_of(&scout))), "what arrives for it is still routed to its last holder");
    // An agent who may set Settings still cannot shorten the hold: the key is risky.
    vault.give(Holder::person(scout.person), None, &[setting_verbs::SET], Reach::Vault);
    let shorten = refused(vault.set_signed(Some(scout.key), keys::RELEASE_HOLD, Value::Int(60)));
    assert_eq!(shorten.word, Name::new("setting.risky_needs_owner"), "{shorten:?}");
    let changes = |vault: &mut proofs_host::Vault| -> Vec<ChangeRow> { stored::<ChangeRow>(vault, &TABLE_CHANGE).into_iter().filter(|entry| entry.key == keys::RELEASE_HOLD).collect() };
    assert!(changes(&mut vault).is_empty(), "a refused change leaves no entry in the list of changes");
    done(vault.set_signed(None, keys::RELEASE_HOLD, Value::Int(60)), &setting_verbs::SET);
    assert_eq!(changes(&mut vault).len(), 1, "the Owner's change is in the list of changes");
    // The hold that was taken stands as it was taken: its length was read when the step was taken.
    let still = refusal(&mut vault, None, verbs::REQUEST, &request_for(id_of(&other), "scout@example.net"));
    assert_eq!(still.word, words::HELD_BACK);
}

/// Sentence 6, the half the core carries (hearing the deliveries of `channels` and `mail` is not passed): signals
/// noted for an address are rows; with the default marks an address whose bounces pass 20 per mille is
/// constrained, and a sender reads that standing with `identity.read`.
#[test]
fn signals_noted_for_an_address_are_rows_and_with_the_default_marks_an_address_whose_bounces_pass_20_per_mille_is_constrained_and_a_sender_reads_that_standing() {
    let mut vault = open(Provides::AtOnce);
    let bea = vault.let_in("Bea", Some(home()));
    let account = bind(&mut vault, Some(&bea), "bea@example.com");
    let about = |n: u8| RowKey::new(Name::new("tests.delivery"), vec![n]);
    let note = |vault: &mut proofs_host::Vault, sort, n| -> Standing { call::<_, SignalNoted>(vault, Some(&bea), verbs::SIGNAL, &SignalArgs { identity: account, sort, about: about(n) }).standing };
    for n in 0..24 {
        assert_eq!(note(&mut vault, SignalSort::Delivery, n), Standing::New, "deliveries alone constrain nothing");
    }
    assert_eq!(note(&mut vault, SignalSort::Bounce, 24), Standing::Constrained, "1 bounce in 25 sends is 40 per mille: over 20, under 50");
    assert_eq!(note(&mut vault, SignalSort::Bounce, 24), Standing::Constrained, "the same signal again is the same row");
    assert_eq!(address(&mut vault, Some(&bea), account).map(|seen| seen.standing), Some(Standing::Constrained), "a sender reads the standing");
    let ReadAnswer::Signals(signals) = call(&mut vault, Some(&bea), verbs::READ, &ReadArgs::Signals { identity: account }) else { panic!("signals") };
    assert_eq!((signals.len(), signals.iter().filter(|signal| signal.sort == SignalSort::Bounce).count()), (25, 1));
    assert_eq!(note(&mut vault, SignalSort::Bounce, 25), Standing::Degraded, "2 bounces in 26 sends is 76 per mille: over 50");
}

/// Sentence 7: a Member who holds no `identity.read` at the place lists no address and reads no signal; with no
/// fitting address `identity.select` answers `identity.none_fits` and no other face.
#[test]
fn a_member_who_holds_no_identity_read_at_the_place_lists_no_address_and_reads_no_signal_and_with_no_fitting_address_select_answers_identity_none_fits_and_no_other_face() {
    let mut vault = open(Provides::AtOnce);
    let bea = vault.let_in("Bea", Some(home()));
    let account = bind(&mut vault, Some(&bea), "bea@example.com");
    let _: SignalNoted = call(&mut vault, Some(&bea), verbs::SIGNAL, &SignalArgs { identity: account, sort: SignalSort::Delivery, about: RowKey::new(Name::new("tests.delivery"), vec![1]) });
    // What is there to see: Bea lists her address and its signal at home.
    assert!(matches!(call(&mut vault, Some(&bea), verbs::READ, &ReadArgs::Addresses), ReadAnswer::Addresses(rows) if rows.len() == 1));
    // Cal is a member elsewhere: at home he holds no `identity.read` and every read is refused by the Gate.
    let cal = vault.let_in("Cal", Some(elsewhere()));
    for read in [ReadArgs::Addresses, ReadArgs::Address { identity: account }, ReadArgs::Signals { identity: account }, ReadArgs::Route { platform: EMAIL, address: "bea@example.com".into() }] {
        let refusal = refused(vault.call_as(&cal.key, verbs::READ, &read, home()));
        assert_eq!(refusal.word, Name::new("grant.missing_power"), "{read:?}: {refusal:?}");
        // Where he holds the power the rows of home are not there for him.
        let elsewhere: ReadAnswer = vault.done_by(Some(cal.key), verbs::READ, &read, elsewhere());
        assert!(matches!(&elsewhere, ReadAnswer::Addresses(rows) if rows.is_empty()) || matches!(&elsewhere, ReadAnswer::Signals(rows) if rows.is_empty()) || elsewhere == ReadAnswer::Route(None), "{read:?}: {elsewhere:?}");
    }
    // Bea's one live address wears the face of an owner's own account. Logistics are the agent's address by the
    // rule row: no address of that face is live, and no other face is offered.
    let thread = thread(&mut vault, Some(&bea), "the delivery slot");
    let none = refusal(&mut vault, Some(&bea), verbs::SELECT, &select(&thread, Some(Relationship::SchedulingLogistics)));
    assert_eq!(none.word, words::NONE_FITS, "{none:?}");
    let fits: Selected = call(&mut vault, Some(&bea), verbs::SELECT, &select(&thread, Some(Relationship::WorkDeal)));
    assert_eq!(fits.identity, account, "the address is there and live: it was the face that did not fit");
}

/// Sentence 3 is not passed (a Grant at the row of one address is need G20). What holds today, on the side that
/// matters: an address that speaks for another person is never selected for a caller and never pinned by one who
/// is not shown it, and one address has one holder in the vault.
#[test]
fn an_address_that_speaks_for_another_person_is_never_selected_for_a_caller_and_an_address_has_one_holder() {
    let mut vault = open(Provides::AtOnce);
    let (bea, dee) = (vault.let_in("Bea", Some(home())), vault.let_in("Dee", Some(home())));
    let account = bind(&mut vault, Some(&bea), "bea@example.com");
    let thread = thread(&mut vault, Some(&dee), "the lease");
    for relationship in [None, Some(Relationship::WorkDeal)] {
        let none = refusal(&mut vault, Some(&dee), verbs::SELECT, &select(&thread, relationship));
        assert_eq!(none.word, words::NONE_FITS, "Bea's account does not speak for Dee: {none:?}");
    }
    let pin = refusal(&mut vault, Some(&dee), verbs::PIN, &PinArgs { thread: thread.clone(), identity: account });
    assert_eq!(pin.word, words::NO_SUCH_ADDRESS, "a sender pins no address that speaks for another: {pin:?}");
    assert!(stored::<PassportRow>(&mut vault, &kinds::PASSPORT).is_empty(), "and no passport was written");
    let taken = refusal(&mut vault, Some(&dee), verbs::BIND, &BindArgs { platform: EMAIL, address: " BEA@example.com ".into(), login: login_handle("dee"), facet: None });
    assert_eq!(taken.word, words::ADDRESS_TAKEN, "the same address in another spelling is the same address: {taken:?}");
    assert_eq!(address_id("email", " bea@EXAMPLE.com"), account);
    let unbind = refusal(&mut vault, Some(&dee), verbs::UNBIND, &AddressRef { identity: account });
    assert_eq!(unbind.word, words::NO_SUCH_ADDRESS, "another person's account is not hers to unbind: {unbind:?}");
}

/// The port's reference: what `provision` answered is what `prove` and `release` are handed, byte for byte, after a
/// close and a reopen. (The test provider's `prove` answers "held" only when it is handed its own reference back.)
#[test]
fn what_provision_answered_is_what_prove_and_release_are_handed_byte_for_byte_after_a_close_and_a_reopen() {
    let mut vault = open(Provides::WithNoAnswer);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    let [row] = rows.as_slice() else { panic!("one address: {rows:?}") };
    let key = row.asked_under.expect("the row says under which key the make was journalled");
    assert!(!row.reference.is_empty() && row.reference == reference_of(key), "the reference of a make whose outcome is not known is kept as handed: {row:?}");
    vault.close();
    vault.reopen();
    vault.tick_after(60_000);
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| seen.state), Some(StateSeen::Provisioned), "`prove` was handed the reference: the provider answered that it holds the address");
    vault.tick_after(1_000);
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| seen.state), Some(StateSeen::Bound));
    let released: Changed = call(&mut vault, None, verbs::RELEASE, &AddressRef { identity: asked.identity });
    assert_eq!(released.state, StateSeen::HeldBack);
    assert_eq!(released_with(&mut vault), Some(reference_of(key)), "`release` was handed the same bytes");
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [row] if row.provider_released && row.reference == reference_of(key)), "the row keeps the reference and says the provider gave the address back: {rows:?}");
}

/// The old rule of the mail provider's adapter, kept once at the offerer: an address of the vault's own is an
/// agent's. The Owner asks for one for himself, for another human, for nobody: refused before any filler is
/// called. For an agent it goes on.
#[test]
fn an_address_of_the_vaults_own_for_anyone_who_is_not_an_agent_of_the_vault_is_refused_before_any_filler_is_called() {
    let mut vault = open(Provides::AtOnce);
    let owner = owner_id(&mut vault);
    let human = refusal(&mut vault, None, verbs::REQUEST, &request_for(owner, "owner@example.net"));
    assert_eq!(human.word, words::NOT_AN_AGENTS, "{human:?}");
    assert_eq!(provider_count(&mut vault, "provisions"), 0, "no filler was called");
    assert!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).is_empty(), "and no row was written");
    // Another HUMAN of the vault, and an id that is nobody's: refused in the same way, by the shown row of the person.
    let bea = id_of(&vault.let_in("Bea", Some(home())));
    for not_an_agent in [bea, login_handle("nobody")] {
        let refused = refusal(&mut vault, None, verbs::REQUEST, &request_for(not_an_agent, "bea@example.net"));
        assert_eq!(refused.word, words::NOT_AN_AGENTS, "{refused:?}");
    }
    assert_eq!(provider_count(&mut vault, "provisions"), 0, "no filler was called for any of them");
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!((asked.state, provider_count(&mut vault, "provisions")), (StateSeen::Provisioned, 1));
}

/// A provider that offers no release (its server closes no account): the address is held back here all the same,
/// and neither the row nor the receipt says that the provider gave it back.
#[test]
fn a_release_the_provider_does_not_offer_holds_the_address_back_here_and_neither_the_row_nor_the_receipt_says_the_provider_gave_it_back() {
    let mut vault = open(Provides::AtOnceAndNoRelease);
    let (scout, other) = (id_of(&vault.let_in_agent("Scout", Some(home()))), id_of(&vault.let_in_agent("Courier", Some(home()))));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    vault.ticks(3);
    let (output, receipt) = done(vault.owner_answer(verbs::RELEASE, &AddressRef { identity: asked.identity }, home()), &verbs::RELEASE);
    assert_eq!(proofs_host::decode::<Changed>(&output).state, StateSeen::HeldBack);
    assert_eq!(receipt.word, Some(words::HELD_BACK_HERE), "the receipt says where the address is held back");
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [row] if !row.provider_released && matches!(row.life.state, AddressState::HeldBack { .. })), "{rows:?}");
    let held = refusal(&mut vault, None, verbs::REQUEST, &request_for(other, "scout@example.net"));
    assert_eq!(held.word, words::HELD_BACK, "the hold stands whatever the provider offers: {held:?}");
}

/// A make that made nothing: the provider's own act tells it (a fill of `identity.provider.make_told`, asked of
/// nobody) and the requested address is no more; no person calls the entry, the Owner neither.
#[test]
fn a_make_the_provider_tells_made_nothing_ends_the_requested_address_and_only_the_providers_own_act_is_heard() {
    let mut vault = open(Provides::NothingAndTellsSo);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!(asked.state, StateSeen::Requested);
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    let key = rows.first().and_then(|row| row.asked_under).expect("the row says under which key the make was journalled");
    let not_heard = refusal(&mut vault, None, verbs::MAKE_TOLD, &MakeTold { key, made: false, reason: "unavailable".into() });
    assert_eq!(not_heard.word, Name::new("gate.no_such_verb"), "the telling is an entry of the port: no person calls it, the Owner neither: {not_heard:?}");
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| seen.state), Some(StateSeen::Requested), "a telling that was not heard changed nothing");
    let told = vault.tick_after(TELLS_AFTER_MS + 1_000);
    assert!(told.refused.is_empty() && vault.open_asks().is_empty(), "the provider's own act told it, and nobody was asked: {:?}", told.refused);
    assert_eq!(address(&mut vault, None, asked.identity), None, "the requested address that was never made is no more");
    // The address is free again: asked for once more, a new make is journalled, under a new key.
    let again: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!((again.state, provider_count(&mut vault, "provisions")), (StateSeen::Requested, 2));
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [row] if row.asked_under.is_some() && row.asked_under != Some(key)), "{rows:?}");
}

/// The make is a send with no way back, and `identity.request` says so: an agent's request for an address of its
/// own waits for the Owner, and his one yes makes one request at the provider (the provider's own send asks no
/// second time).
#[test]
fn an_agents_request_waits_for_the_owner_and_his_one_yes_makes_one_request_at_the_provider() {
    let mut vault = open(Provides::AtOnce);
    let scout = vault.let_in_agent("Scout", Some(home()));
    vault.give(Holder::person(scout.person), None, &[verbs::REQUEST], Reach::Vault);
    let CallAnswer::Held { held, .. } = vault.call_as(&scout.key, verbs::REQUEST, &request_for(id_of(&scout), "scout@example.net"), home()) else { panic!("an agent's request waits for the Owner") };
    assert_eq!(provider_count(&mut vault, "provisions"), 0, "nothing is asked of the provider before the Owner's yes");
    vault.answer_the_ask_of(held);
    vault.ticks(8);
    assert!(vault.open_asks().is_empty(), "the one yes covered the provider's own send");
    assert_eq!(provider_count(&mut vault, "provisions"), 1);
    let seen = address(&mut vault, None, address_id("email", "scout@example.net")).expect("the agent's address");
    assert_eq!((seen.state, seen.speaks_for), (StateSeen::Bound, id_of(&scout)));
}

/// One `provision` per key: while a make is open under a key, a second request for the address makes no second
/// `provision`, and the provider's `prove` is asked at once (long before the look-up's own time).
#[test]
fn while_a_make_is_open_under_a_key_a_second_request_makes_no_second_provision_and_prove_is_asked_at_once() {
    let mut vault = open(Provides::WithNoAnswer);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!(asked.state, StateSeen::Requested);
    let again: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!((again.identity, again.state), (asked.identity, StateSeen::Requested));
    vault.tick_after(1_000);
    let state = address(&mut vault, None, asked.identity).map(|seen| seen.state);
    assert_eq!((provider_count(&mut vault, "provisions"), state), (1, Some(StateSeen::Provisioned)), "one make at the provider, and its outcome was looked up");
}

/// The table in code of what each provider can do is not carried: each provider answers `describe`. A rotate the
/// provider does not offer is refused with a word before any request leaves; one it offers makes one request, and
/// the row keeps the reference of the new account.
#[test]
fn a_rotate_the_provider_does_not_offer_is_refused_before_any_request_leaves_and_one_it_offers_makes_one_request() {
    for provides in [Provides::AtOnce, Provides::AtOnceAndRotates] {
        let mut vault = open(provides);
        let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
        let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
        vault.ticks(3);
        if provides == Provides::AtOnce {
            let not_offered = refusal(&mut vault, None, verbs::ROTATE, &AddressRef { identity: asked.identity });
            assert_eq!(not_offered.word, words::NOT_OFFERED, "{not_offered:?}");
            assert_eq!(provider_count(&mut vault, "provisions"), 1, "no request left for the rotate");
            assert_eq!(address(&mut vault, None, asked.identity).map(|seen| seen.state), Some(StateSeen::Bound), "the address is as live as it was");
            continue;
        }
        let before: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
        let rotated: Changed = call(&mut vault, None, verbs::ROTATE, &AddressRef { identity: asked.identity });
        assert_eq!(rotated.state, StateSeen::Rotating);
        vault.ticks(3);
        let state = address(&mut vault, None, asked.identity).map(|seen| seen.state);
        assert_eq!((provider_count(&mut vault, "provisions"), state), (2, Some(StateSeen::Bound)), "one request for the new account");
        let after: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
        assert!(matches!((before.as_slice(), after.as_slice()), ([was], [now]) if !now.reference.is_empty() && now.reference != was.reference), "the row keeps the new account's reference: {after:?}");
    }
}

/// "Made", told by the provider's own act, is a word and proves nothing: the provider's `prove` is asked at once
/// (long before the look-up's own time), and only its answer settles the row.
#[test]
fn a_make_the_provider_tells_was_made_is_looked_up_through_prove_at_once_and_only_its_answer_settles_the_row() {
    let mut vault = open(Provides::LaterAndTellsSo);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let before = vault.now();
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!(asked.state, StateSeen::Requested);
    let told = vault.tick_after(TELLS_AFTER_MS + 1_000);
    assert!(told.refused.is_empty() && vault.open_asks().is_empty(), "the provider's own act told it, and nobody was asked: {:?}", told.refused);
    vault.ticks(3);
    let seen = address(&mut vault, None, asked.identity).expect("the address");
    assert_eq!(seen.state, StateSeen::Bound, "the provider's `prove` answered that it holds the address");
    assert!(vault.now() - before < 60_000, "before the look-up's own time: the telling brought it forward");
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [row] if row.login == Some(login_handle("scout@example.net")) && row.asked_under.is_none()), "the row is settled from the answer of `prove`: {rows:?}");
    assert_eq!(provider_count(&mut vault, "provisions"), 1);
}

/// The telling of a make is heard only from the pack that provides the address: another pack's own act that tells
/// "nothing was made" under the right key is refused, the requested address stands, and the look-up settles it.
#[test]
fn a_make_told_by_a_pack_that_does_not_provide_the_address_is_refused_and_the_requested_address_stands() {
    let mut vault = open_beside_a_meddler(Provides::WithNoAnswer);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    let key = rows.first().and_then(|row| row.asked_under).expect("the row says under which key the make was journalled");
    // The Owner hands the other pack the key; its own job then tells, as a provider's would.
    done(vault.owner_answer(MEDDLER_NOTE, &AddressRef { identity: key }, home()), &MEDDLER_NOTE);
    let (_, refused) = vault.ticks_and_refusals(3);
    assert!(refused.iter().any(|refusal| refusal.word == words::NO_SUCH_ADDRESS), "the other pack's telling is refused: {refused:?}");
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| seen.state), Some(StateSeen::Requested), "the requested address stands");
    vault.tick_after(60_000);
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| seen.state), Some(StateSeen::Provisioned), "and the provider's `prove` settles it");
}

/// An address whose row stands at another place is asked for there: a request from elsewhere is refused before
/// anything is asked of a provider (that act could not write the row, and a make would have left for nothing).
/// At the row's own place its last holder is given it again inside the hold: the way back of a release.
#[test]
fn a_request_for_an_address_whose_row_stands_at_another_place_is_refused_before_any_filler_is_called_and_at_its_own_place_the_last_holder_is_given_it_again() {
    let mut vault = open(Provides::AtOnce);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    vault.ticks(3);
    let released: Changed = call(&mut vault, None, verbs::RELEASE, &AddressRef { identity: asked.identity });
    assert_eq!(released.state, StateSeen::HeldBack);
    let from_elsewhere = refused(vault.owner_answer(verbs::REQUEST, &request_for(scout, "scout@example.net"), elsewhere()));
    assert_eq!(from_elsewhere.word, words::ADDRESS_TAKEN, "{from_elsewhere:?}");
    assert_eq!(provider_count(&mut vault, "provisions"), 1, "no make left for a row that act could not write");
    let again: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!((again.identity, again.state, provider_count(&mut vault, "provisions")), (asked.identity, StateSeen::Provisioned, 2), "inside the hold the last holder asks for the address again");
    vault.ticks(3);
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| (seen.state, seen.speaks_for)), Some((StateSeen::Bound, scout)));
}

/// TODAY'S TRUTH of the core (need CHID-N3); this test turns round when the core mends it. An armed job whose
/// firing arms it again for the very moment it was due at is not fired again; when the firing came late, the same
/// arming fires. This is why `identity.settle` arms itself one millisecond after its firing's own moment.
#[test]
fn today_an_armed_job_that_arms_itself_again_for_the_very_moment_it_was_due_at_is_not_fired_again() {
    for (late_by_ms, fired) in [(0, 1), (500, 2)] {
        let mut vault = open_beside_rearm();
        done(vault.owner_answer(REARM_START, &(), home()), &REARM_START);
        vault.tick_after(REARM_DUE_AFTER_MS + late_by_ms);
        vault.ticks(3);
        vault.tick_after(5_000);
        assert_eq!(rearm_fired(&mut vault), fired, "a firing late by {late_by_ms} ms that arms the job again for its own moment");
    }
}
