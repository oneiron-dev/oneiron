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
use pack_channel_identity::{address_id, keys, kinds, own_address_id, verbs, words};
use proofs_host::{done, refused};
use std::collections::BTreeMap;

const DAYS_90_MS: u64 = 7_776_000_000;

/// Sentence 1, the part the core carries (the login's custody is need G18, the ask of the send is the sender's):
/// a person binds an account they already have; on a new thread `identity.select` gives it by a rule row, a pin
/// writes the passport; it cannot be held back (and no verb rotates any address), and after `identity.unbind`
/// the thread has no speaker: never another address.
#[test]
fn a_person_binds_an_account_they_have_select_gives_it_by_a_rule_row_a_pin_writes_the_passport_it_is_never_held_back_and_after_the_unbind_nobody_speaks() {
    let mut vault = open(Provides::AtOnce);
    let bea = vault.let_in("Bea", Some(home()));
    let account = bind(&mut vault, Some(&bea), "Bea@Example.COM");
    let seen = address(&mut vault, Some(&bea), account).expect("her account");
    assert_eq!((seen.address.as_str(), seen.shape, seen.face, seen.speaks_for, seen.state), ("bea@example.com", AddressShape::Delegated, Face::OwnerAccount, id_of(&bea), StateSeen::Bound));
    assert_eq!(seen.start_mode, Some(Name::new("always_ask")), "the mode its sends start at is the Setting's value at the binding");
    let other_thread = thread(&mut vault, Some(&bea), "a thread nobody spoke on");
    let thread = thread(&mut vault, Some(&bea), "a deal about the lease");
    let chosen: Selected = call(&mut vault, Some(&bea), verbs::SELECT, &select(&thread, Some(Relationship::WorkDeal)));
    assert_eq!((chosen.identity, chosen.address.as_str(), chosen.face, chosen.pinned), (account, "bea@example.com", Face::OwnerAccount, false), "the rule row for a work deal names the owner's own account");
    let pinned: Pinned = call(&mut vault, Some(&bea), verbs::PIN, &PinArgs { thread: thread.clone(), identity: account });
    assert_eq!(pinned, Pinned { identity: account, state: PinState::Written });
    let again: Selected = call(&mut vault, Some(&bea), verbs::SELECT, &select(&thread, Some(Relationship::WorkDeal)));
    assert_eq!((again.identity, again.pinned), (account, true), "the passport chooses now");
    // The Owner holds the verb; it is not offered for an account the vault does not own (a member does not hold it).
    let not_offered = refusal(&mut vault, None, verbs::RELEASE, &AddressRef { identity: account });
    assert_eq!(not_offered.word, words::NOT_OFFERED, "a release of an account the vault does not own: {not_offered:?}");
    // With no passport and no relationship named, no rule row can choose: nobody speaks (never "the one live face").
    let no_rule = refusal(&mut vault, Some(&bea), verbs::SELECT, &select(&other_thread, None));
    assert_eq!(no_rule.word, words::NONE_FITS, "{no_rule:?}");
    let unbound: Changed = call(&mut vault, Some(&bea), verbs::UNBIND, &AddressRef { identity: account });
    assert_eq!(unbound.state, StateSeen::Ended);
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [row] if row.login.is_none()), "the row names no login's handle after the unbind: {rows:?}");
    let gone = refusal(&mut vault, Some(&bea), verbs::SELECT, &select(&thread, Some(Relationship::WorkDeal)));
    assert_eq!(gone.word, words::NONE_FITS, "{gone:?}");
}

/// A row that stands for a thread, written by the Owner at home (where a local of the same name shadows `thread`).
fn harness_thread(vault: &mut proofs_host::Vault, words: &str) -> RowKey {
    thread(vault, None, words)
}

/// The rule rows as the Owner sets them: the row for a work deal names the agent's own address.
fn work_deals_go_to_the_agents_address() -> Value {
    let row = [("id", "builtin.work_deal"), ("relationship", "work_deal"), ("face", "agent_named_address")];
    Value::List(vec![Value::Map(row.into_iter().map(|(name, word)| (name.to_owned(), Value::Text(word.to_owned()))).collect::<BTreeMap<_, _>>())])
}

/// Sentence 2, first half, the part this pack carries (NOT the sentence: no pack that sends stands beside this
/// one yet, so no send is proved here): after the rule row is changed, `identity.select` on a thread that has a
/// passport still gives the passport's address, and only the owner's change replaces it.
#[test]
fn after_the_rule_row_is_changed_select_on_a_thread_with_a_passport_still_gives_the_passports_address() {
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

/// Sentence 2, second half, the part this pack carries (a pin stands for the first send: no pack that sends
/// stands beside this one yet): two machines that pin first on one thread with two addresses leave one passport.
#[test]
fn two_machines_that_pin_first_on_one_thread_with_two_addresses_leave_one_passport() {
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
        let ReadAnswer::Passport(Some(passport)) = machine.done_by(Some(bea.key), verbs::READ_OWN, &ReadArgs::Passport { thread: thread.clone() }, home()) else { panic!("the thread has a passport") };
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
    assert_eq!(provider_count(&mut vault, "attempts"), 1, "and its entry was called once, under whatever key");
    // A second request for the address its person holds already asks nothing of the provider.
    let again: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(owner, "scout@example.net"));
    assert_eq!((again.identity, again.state), (asked.identity, StateSeen::Bound));
    assert_eq!(provider_count(&mut vault, "provisions"), 1);
}

/// Sentence 5 but for its inbound half (NOT the whole sentence: no message arrives here; the read of who would be
/// handed it stands for "still routed" until a platform pack delivers one): a released address of the vault's own
/// is `held_back`: a request for it for another agent inside `identity.release.hold` answers `identity.held_back`;
/// an agent cannot shorten the hold, the Owner can, and the change is in the list of changes.
#[test]
fn a_released_address_of_the_vaults_own_is_held_back_a_request_for_it_for_another_agent_inside_the_hold_answers_identity_held_back_the_route_read_still_names_its_last_holder_an_agent_cannot_shorten_the_hold_the_owner_can_and_the_change_is_in_the_list_of_changes() {
    let mut vault = open_releasing(Provides::AtOnce);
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
    assert_eq!(route, ReadAnswer::Route(Some(id_of(&scout))), "the read of who is handed what arrives still names its last holder");
    // The hold stands across every change of binding: the last holder's person cannot bind the address as an
    // account of their own (and unbind it to drop the hold), and the last holder cannot take it again as another
    // shape. Only the same giving, from the same provider, is taken again by its last holder.
    let bound = refusal(&mut vault, None, verbs::BIND, &BindArgs { platform: EMAIL, address: "Scout@Example.net".into(), login: login_handle("owner"), facet: None });
    assert_eq!(bound.word, words::HELD_BACK, "the held-back address is bound by nobody as an account: {bound:?}");
    // The LAST HOLDER itself is inside the same rule: it takes the address again in no other shape (a binding
    // as an account is another shape, read by the same claim).
    let other_shape = RequestArgs { shape: AddressShape::OwnHandle, ..request_for(id_of(&scout), "scout@example.net") };
    let reshaped = refusal(&mut vault, None, verbs::REQUEST, &other_shape);
    assert_eq!(reshaped.word, words::HELD_BACK, "the last holder takes it again in no other shape: {reshaped:?}");
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [row] if matches!(row.life.state, AddressState::HeldBack { .. })), "the one row is held back as it was: {rows:?}");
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
/// are rows written only on evidence, here the telling of the address's own provider; with the default marks an
/// address whose bounces pass 20 per mille is constrained, and a sender reads that standing. No person notes a
/// signal, the Owner neither, and the provider's telling for an address it does not provide is refused.
#[test]
fn signals_are_noted_only_by_the_addresss_own_provider_and_with_the_default_marks_an_address_whose_bounces_pass_20_per_mille_is_constrained_and_a_sender_reads_that_standing() {
    let mut vault = open(Provides::AtOnce);
    let scout = vault.let_in_agent("Scout", Some(home()));
    let bea = vault.let_in("Bea", Some(home()));
    let own: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(id_of(&scout), "scout@example.net"));
    vault.ticks(3);
    let standing = |vault: &mut proofs_host::Vault| address(vault, None, own.identity).map(|seen| seen.standing);
    for n in 0..24 {
        provider_saw(&mut vault, own.identity, SignalSort::Delivery, n);
    }
    let told = vault.tick_after(1_000);
    assert!(told.refused.is_empty() && vault.open_asks().is_empty(), "the provider's own act told them, and nobody was asked: {:?}", told.refused);
    assert_eq!(standing(&mut vault), Some(Standing::New), "deliveries alone constrain nothing");
    for _ in 0..2 {
        provider_saw(&mut vault, own.identity, SignalSort::Bounce, 24);
        vault.tick_after(1_000);
        assert_eq!(standing(&mut vault), Some(Standing::Constrained), "1 bounce in 25 sends is 40 per mille: over 20, under 50; the same signal again is the same row");
    }
    assert_eq!(address(&mut vault, Some(&scout), own.identity).map(|seen| seen.standing), Some(Standing::Constrained), "the one it speaks for reads the standing");
    let ReadAnswer::Signals(signals) = call(&mut vault, None, verbs::READ, &ReadArgs::Signals { identity: own.identity }) else { panic!("signals") };
    assert_eq!((signals.len(), signals.iter().filter(|signal| signal.sort == SignalSort::Bounce).count()), (25, 1));
    provider_saw(&mut vault, own.identity, SignalSort::Bounce, 25);
    vault.tick_after(1_000);
    assert_eq!(standing(&mut vault), Some(Standing::Degraded), "2 bounces in 26 sends is 76 per mille: over 50");
    // No person notes a signal: not a member for their own account, not the Owner.
    let account = bind(&mut vault, Some(&bea), "bea@example.com");
    let forged = SignalArgs { identity: own.identity, sort: SignalSort::Delivery, about: RowKey::new(Name::new("tests.delivery"), vec![99]) };
    for who in [Some(&bea), None] {
        let not_heard = refusal(&mut vault, who, verbs::SIGNAL, &forged);
        assert!(not_heard.word == Name::new("gate.no_such_verb") || not_heard.word == Name::new("grant.missing_power"), "{not_heard:?}");
    }
    // The provider's telling for an account it does not provide (Bea's own) is refused, and writes nothing.
    provider_saw(&mut vault, account, SignalSort::Bounce, 1);
    let (_, refused) = vault.ticks_and_refusals(2);
    assert!(refused.iter().any(|refusal| refusal.word == words::NO_SUCH_ADDRESS), "{refused:?}");
    assert_eq!(stored::<SignalRow>(&mut vault, &kinds::SIGNAL).len(), 26, "26 signals, all of the provider's own address");
}

/// Sentence 7: a Member who holds no `identity.read` at the place lists no address and reads no signal; with no
/// fitting address `identity.select` answers `identity.none_fits` and no other face. Tried with a member of
/// ANOTHER place and with a second member of the SAME place: the read at large is in no member's preset, and the
/// read of one's own answers nothing of another's address, by any of the four reads.
#[test]
fn a_member_who_holds_no_identity_read_at_the_place_lists_no_address_and_reads_no_signal_in_another_place_and_in_the_same_place_and_with_no_fitting_address_select_answers_identity_none_fits_and_no_other_face() {
    let mut vault = open(Provides::AtOnce);
    let bea = vault.let_in("Bea", Some(home()));
    let scout = vault.let_in_agent("Scout", Some(home()));
    let account = bind(&mut vault, Some(&bea), "bea@example.com");
    let own: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(id_of(&scout), "scout@example.net"));
    vault.ticks(3);
    provider_saw(&mut vault, own.identity, SignalSort::Delivery, 1);
    vault.tick_after(1_000);
    // What is there to see: Bea lists her own address at home, the Owner both and the signal.
    assert_eq!(addresses(&mut vault, Some(&bea)).iter().map(|seen| seen.identity).collect::<Vec<_>>(), [account]);
    assert_eq!(addresses(&mut vault, None).len(), 2);
    assert!(matches!(call(&mut vault, None, verbs::READ, &ReadArgs::Signals { identity: own.identity }), ReadAnswer::Signals(rows) if rows.len() == 1));
    let reads = |identity| [ReadArgs::Addresses, ReadArgs::Address { identity }, ReadArgs::Signals { identity }, ReadArgs::Route { platform: EMAIL, address: "bea@example.com".into() }];
    let nothing = |answer: &ReadAnswer| matches!(answer, ReadAnswer::Addresses(rows) if rows.is_empty()) || matches!(answer, ReadAnswer::Signals(rows) if rows.is_empty()) || answer == &ReadAnswer::Route(None);
    // Cal is a member elsewhere: at home he holds neither read and every read is refused by the Gate.
    let cal = vault.let_in("Cal", Some(elsewhere()));
    // Dee is a member at home, beside Bea: she holds the read of her own and not the read at large.
    let dee = vault.let_in("Dee", Some(home()));
    for read in reads(account).into_iter().chain(reads(own.identity)) {
        for verb in [verbs::READ, verbs::READ_OWN] {
            let refusal = refused(vault.call_as(&cal.key, verb.clone(), &read, home()));
            assert_eq!(refusal.word, Name::new("grant.missing_power"), "{verb} {read:?}: {refusal:?}");
        }
        // Where he holds the read of his own the rows of home are not there for him.
        let elsewhere: ReadAnswer = vault.done_by(Some(cal.key), verbs::READ_OWN, &read, elsewhere());
        assert!(nothing(&elsewhere), "{read:?}: {elsewhere:?}");
        let at_large = refused(vault.call_as(&dee.key, verbs::READ, &read, home()));
        assert_eq!(at_large.word, Name::new("grant.missing_power"), "a member holds no read at large in her own place: {read:?}: {at_large:?}");
        let of_her_own: ReadAnswer = vault.done_by(Some(dee.key), verbs::READ_OWN, &read, home());
        assert!(nothing(&of_her_own), "another's address, its signals and its route are not there for a member of the same place: {read:?}: {of_her_own:?}");
    }
    // Bea's one live address wears the face of an owner's own account. Logistics are the agent's address by the
    // rule row: no address of that face is live for her, and no other face is offered.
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
    let mut vault = open_releasing(Provides::WithNoAnswer);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    let [row] = rows.as_slice() else { panic!("one address: {rows:?}") };
    let key = row.asked_under.expect("the row says under which key the make was journalled");
    assert!(!row.reference.is_empty() && row.reference == reference_of(key), "the reference of a make whose outcome is not known is kept as handed: {row:?}");
    vault.close();
    vault.reopen();
    vault.tick_after(60_000);
    assert_eq!(provider_count(&mut vault, "attempts"), 1, "across the reopen with the outcome open, the provider's make was called once");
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
fn an_address_of_the_vaults_own_for_anyone_who_is_not_an_agent_of_the_vault_is_refused_before_a_row_is_reserved_or_a_make_asked() {
    let mut vault = open(Provides::AtOnce);
    let owner = owner_id(&mut vault);
    let human = refusal(&mut vault, None, verbs::REQUEST, &request_for(owner, "owner@example.net"));
    assert_eq!(human.word, words::NOT_AN_AGENTS, "{human:?}");
    assert_eq!(provider_count(&mut vault, "provisions"), 0, "no make was asked of the provider");
    assert!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).is_empty(), "and no row was written");
    // Another HUMAN of the vault, and an id that is nobody's: refused in the same way, by the shown row of the person.
    let bea = id_of(&vault.let_in("Bea", Some(home())));
    for not_an_agent in [bea, login_handle("nobody")] {
        let refused = refusal(&mut vault, None, verbs::REQUEST, &request_for(not_an_agent, "bea@example.net"));
        assert_eq!(refused.word, words::NOT_AN_AGENTS, "{refused:?}");
    }
    assert_eq!(provider_count(&mut vault, "provisions"), 0, "no make was asked of the provider for any of them");
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!((asked.state, provider_count(&mut vault, "provisions")), (StateSeen::Provisioned, 1));
}

/// A provider that offers no release (its server closes no account): the address is held back here all the same,
/// and neither the row nor the receipt says that the provider gave it back.
#[test]
fn a_release_the_provider_does_not_offer_holds_the_address_back_here_and_neither_the_row_nor_the_receipt_says_the_provider_gave_it_back() {
    let mut vault = open(Provides::AtOnce);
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
/// nobody) and the requested address is "not made" for good; no person calls the entry, the Owner neither. "Not
/// made" is a state that TRAVELS: the row is written, not deleted, so a second machine that still holds the open
/// row does not bring it back, and it learns the end. A fresh request is a new row under a new key; the old row
/// is never opened again.
#[test]
fn a_make_the_provider_tells_made_nothing_is_not_made_for_good_on_both_machines_and_a_fresh_request_is_a_new_row_under_a_new_key() {
    let mut vault = open(Provides::NothingAndTellsSo);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!(asked.state, StateSeen::Requested);
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    let key = rows.first().and_then(|row| row.asked_under).expect("the row says under which key the make was asked");
    let not_heard = refusal(&mut vault, None, verbs::MAKE_TOLD, &MakeTold { key, made: false, reason: "unavailable".into() });
    assert_eq!(not_heard.word, Name::new("gate.no_such_verb"), "the telling is an entry of the port: no person calls it, the Owner neither: {not_heard:?}");
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| seen.state), Some(StateSeen::Requested), "a telling that was not heard changed nothing");
    // The second machine holds the open row before the provider tells.
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    let open_there: Vec<AddressRow> = stored(&mut second, &kinds::ADDRESS);
    assert!(matches!(open_there.as_slice(), [row] if !row.no_make && row.asked_under == Some(key)), "the second machine holds the open row: {open_there:?}");
    let told = vault.tick_after(TELLS_AFTER_MS + 1_000);
    assert!(told.refused.is_empty() && vault.open_asks().is_empty(), "the provider's own act told it, and nobody was asked: {:?}", told.refused);
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| seen.state), Some(StateSeen::NotMade), "the requested address that was never made says so");
    vault.exchange_with(&mut second);
    for machine in [&mut vault, &mut second] {
        let rows: Vec<AddressRow> = stored(machine, &kinds::ADDRESS);
        assert!(matches!(rows.as_slice(), [row] if row.no_make && row.asked_under.is_none()), "after the exchange the row is not made on each machine, and no open row came back: {rows:?}");
    }
    // The address is free again: asked for once more, it is a NEW row under a new key, and a new make.
    let again: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!((again.state, provider_count(&mut vault, "provisions")), (StateSeen::Requested, 2));
    assert_ne!(again.identity, asked.identity, "a fresh request never opens the old row again");
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert_eq!(rows.iter().filter(|row| row.no_make).count(), 1, "the old row still says not made: {rows:?}");
    assert!(rows.iter().any(|row| !row.no_make && row.asked_under.is_some() && row.asked_under != Some(key)), "{rows:?}");
    // The make of the row that is over is asked by nobody: not by its verb either.
    let over: Changed = call(&mut vault, None, verbs::MAKE, &AddressRef { identity: asked.identity });
    assert_eq!((over.state, provider_count(&mut vault, "provisions")), (StateSeen::NotMade, 2));
}

/// The make is a send with no way back, and `identity.request` says so: an agent's request for an address of its
/// own waits for the Owner, nothing is reserved and nothing is asked of the provider before his yes, and ONE make
/// is asked whatever he is asked. TODAY'S TRUTH of the core (need CHID-N6; this test turns round when it is
/// mended): one yes covers only acts of the held act's own class, so an actor with no role is asked again for the
/// reservation and for the opening of the make (reversible work, each an act of its own) and then, the cover
/// being over, for the make.
#[test]
fn an_agents_request_reserves_nothing_and_asks_no_provider_before_the_owners_yes_and_one_make_is_asked_and_today_he_is_asked_again_for_the_reservation_the_opening_and_the_make() {
    let mut vault = open(Provides::AtOnce);
    let scout = vault.let_in_agent("Scout", Some(home()));
    vault.give(Holder::person(scout.person), None, &[verbs::REQUEST, verbs::RESERVE, verbs::OPEN_MAKE, verbs::MAKE], Reach::Vault);
    let CallAnswer::Held { held, .. } = vault.call_as(&scout.key, verbs::REQUEST, &request_for(id_of(&scout), "scout@example.net"), home()) else { panic!("an agent's request waits for the Owner") };
    assert_eq!(provider_count(&mut vault, "provisions"), 0, "nothing is asked of the provider before the Owner's yes");
    assert!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).is_empty(), "and no row is reserved before it");
    vault.answer_the_ask_of(held);
    vault.ticks(8);
    let mut asked_again = Vec::new();
    while let Some(ask) = vault.open_asks().first().cloned() {
        asked_again.push(ask.class.clone());
        assert_eq!(provider_count(&mut vault, "provisions"), 0, "no make before the last yes");
        vault.confirm_every_open_ask();
        assert!(asked_again.len() < 6, "{asked_again:?}");
    }
    let work = Name::new("checkin.class.reversible_work");
    assert_eq!(asked_again, [work.clone(), work, Name::new("checkin.class.outbound_send")], "today: the reservation, the opening of the make, then the make");
    assert_eq!(provider_count(&mut vault, "provisions"), 1);
    let seen = addresses(&mut vault, None);
    assert!(matches!(seen.as_slice(), [seen] if (seen.state, seen.speaks_for, seen.address.as_str()) == (StateSeen::Bound, id_of(&scout), "scout@example.net")), "the agent's address: {seen:?}");
    assert_eq!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).len(), 1, "one row was reserved, before the one make");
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

/// No operation of the port puts a new account behind an address, so no verb says "rotated": a new address for
/// the same agent is a request of its own (a new id, a new make), the passport of an old thread stays on the old
/// address, and the old one is released by an act of its own. A release is refused while a make of that address
/// is open.
#[test]
fn a_new_address_for_the_same_agent_is_a_separate_address_old_threads_keep_the_old_one_and_a_release_is_refused_while_a_make_is_open() {
    let mut vault = open_releasing(Provides::WithNoAnswer);
    let scout = vault.let_in_agent("Scout", Some(home()));
    let old: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(id_of(&scout), "scout@example.net"));
    let unresolved = refusal(&mut vault, None, verbs::RELEASE, &AddressRef { identity: old.identity });
    assert_eq!(unresolved.word, words::MAKE_UNRESOLVED, "a make of the address is open: {unresolved:?}");
    assert_eq!(provider_count(&mut vault, "releases"), 0, "the provider was asked to release nothing");
    vault.tick_after(60_000);
    vault.tick_after(1_000);
    let thread = thread(&mut vault, None, "the lease");
    let chosen: Selected = call(&mut vault, Some(&scout), verbs::SELECT, &select(&thread, Some(Relationship::SchedulingLogistics)));
    assert_eq!((chosen.identity, chosen.pinned), (old.identity, false));
    let pinned: Pinned = call(&mut vault, None, verbs::REPIN, &PinArgs { thread: thread.clone(), identity: old.identity });
    assert_eq!(pinned.state, PinState::Written);
    let new: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(id_of(&scout), "scout-2@example.net"));
    assert_ne!(new.identity, old.identity, "a separate address: a new id");
    vault.tick_after(60_000);
    vault.tick_after(1_000);
    assert_eq!(provider_count(&mut vault, "provisions"), 2, "one make each");
    // A rule row that names ONE address names it by its text, in any spelling: of the agent's two live addresses
    // of one face, the named one speaks on a new thread (its id is not made from its text: the row is found).
    let named = [("id", "builtin.work_deal"), ("relationship", "work_deal"), ("face", "agent_named_address"), ("platform", "email"), ("address", "Scout-2@Example.NET")];
    let rule = Value::List(vec![Value::Map(named.into_iter().map(|(name, word)| (name.to_owned(), Value::Text(word.to_owned()))).collect::<BTreeMap<_, _>>())]);
    done(vault.set(None, keys::SELECT_RULES, rule), &setting_verbs::SET);
    let deal = harness_thread(&mut vault, "a deal");
    let by_the_named_row: Selected = call(&mut vault, Some(&scout), verbs::SELECT, &select(&deal, Some(Relationship::WorkDeal)));
    assert_eq!((by_the_named_row.identity, by_the_named_row.address.as_str()), (new.identity, "scout-2@example.net"));
    let on_the_old: Selected = call(&mut vault, Some(&scout), verbs::SELECT, &select(&thread, Some(Relationship::SchedulingLogistics)));
    assert_eq!((on_the_old.identity, on_the_old.pinned), (old.identity, true), "the old thread keeps the old address");
    let released: Changed = call(&mut vault, None, verbs::RELEASE, &AddressRef { identity: old.identity });
    assert_eq!((released.state, provider_count(&mut vault, "releases")), (StateSeen::HeldBack, 1), "the old address is released by an act of its own");
    assert_eq!(address(&mut vault, None, new.identity).map(|seen| seen.state), Some(StateSeen::Bound), "the new address is as live as it was");
    let gone = refusal(&mut vault, Some(&scout), verbs::SELECT, &select(&thread, Some(Relationship::SchedulingLogistics)));
    assert_eq!(gone.word, words::NONE_FITS, "the old thread's passport names the released address: nobody speaks, never the new one: {gone:?}");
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
fn a_request_for_an_address_whose_row_stands_at_another_place_live_or_held_back_is_refused_with_one_word_before_a_make_is_asked_and_at_its_own_place_the_last_holder_is_given_it_again() {
    let mut vault = open(Provides::AtOnce);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    vault.ticks(3);
    // While the row is LIVE at home, a request from elsewhere that names the same holder is told nothing of it:
    // one word, the same as for anyone's address there, before the fast path of an existing row.
    let live_from_elsewhere = refused(vault.owner_answer(verbs::REQUEST, &request_for(scout, "scout@example.net"), elsewhere()));
    assert_eq!(live_from_elsewhere.word, words::ADDRESS_TAKEN, "{live_from_elsewhere:?}");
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

/// A provider that makes the address and answers bytes that are not the port's form: the row was reserved and
/// committed before the provider was asked, so it stands, it says that its make was asked, and no second make is
/// ever asked for it: only the provider's `prove` is read.
#[test]
fn a_provider_that_answers_unreadably_after_it_made_the_address_leaves_the_reserved_row_with_its_make_asked_and_is_asked_to_make_no_second_time() {
    let mut vault = open(Provides::AnswersUnreadably);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!((asked.state, provider_count(&mut vault, "provisions")), (StateSeen::Requested, 1));
    let rows: Vec<AddressRow> = stored(&mut vault, &kinds::ADDRESS);
    assert!(matches!(rows.as_slice(), [row] if row.asked && row.asked_under.is_some() && row.born_under.is_some()), "the make stands beside its row: {rows:?}");
    for _ in 0..2 {
        let again: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
        assert_eq!(again.identity, asked.identity);
        let made: Changed = call(&mut vault, None, verbs::MAKE, &AddressRef { identity: asked.identity });
        assert_eq!(made.identity, asked.identity);
        vault.tick_after(1_000);
    }
    assert_eq!((provider_count(&mut vault, "provisions"), provider_count(&mut vault, "attempts")), (1, 1), "no second make, by the request or by the make's own verb");
    // A make that was asked is not withdrawn: what became of it at the provider is not assumed.
    let asked_already = refusal(&mut vault, None, verbs::WITHDRAW, &AddressRef { identity: asked.identity });
    assert_eq!(asked_already.word, words::MAKE_UNRESOLVED, "{asked_already:?}");
    // The job's verb is reached by no call by hand, the Owner's neither.
    let by_hand = refusal(&mut vault, None, verbs::SETTLE, &AddressRef { identity: asked.identity });
    assert_eq!(by_hand.word, words::NO_SUCH_ENTRY, "{by_hand:?}");
    assert_eq!(address(&mut vault, None, asked.identity).map(|seen| seen.state), Some(StateSeen::Unresolved), "the provider kept no reference it can prove by: the address is shown as unresolved");
}

/// The erase fence: a reservation is written through Memory's own put, with a row by the address's text written
/// from it, so a key an erase shut refuses it before any provider is asked. After the erase of an address the same
/// request played again reaches no provider, and neither does a fresh request or a binding of the same text.
#[test]
fn after_an_address_that_was_made_is_erased_the_same_reservation_played_again_and_a_fresh_request_or_binding_of_its_text_are_refused_by_memory_before_any_provider_is_asked() {
    let mut vault = open(Provides::AtOnce);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let key = login_handle("the key of one request");
    let reserve = ReserveArgs { request: request_for(scout, "scout@example.net"), key };
    let reserved: Changed = call(&mut vault, None, verbs::RESERVE, &reserve);
    assert_eq!((reserved.identity, reserved.state), (own_address_id(scout, key), StateSeen::Requested), "the id is made from the holder and the key, not from the text");
    assert_eq!(provider_count(&mut vault, "provisions"), 0, "a reservation asks no make");
    let opened: Changed = call(&mut vault, None, verbs::OPEN_MAKE, &AddressRef { identity: reserved.identity });
    assert_eq!((opened.state, provider_count(&mut vault, "attempts")), (StateSeen::Requested, 0), "the opening of a make asks no make either");
    let made: Changed = call(&mut vault, None, verbs::MAKE, &AddressRef { identity: reserved.identity });
    vault.ticks(3);
    assert_eq!((made.state, provider_count(&mut vault, "attempts")), (StateSeen::Provisioned, 1), "the address was made, once");
    vault.erase_confirmed(&pack_channel_identity::address_key(reserved.identity), home());
    vault.ticks_and_refusals(4);
    assert!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).is_empty(), "the erase took the row");
    let shut = refusal(&mut vault, None, verbs::RESERVE, &reserve);
    assert_eq!(shut.word, Name::new("memory.row_erased"), "{shut:?}");
    let no_row = refusal(&mut vault, None, verbs::MAKE, &AddressRef { identity: reserved.identity });
    assert_eq!(no_row.word, words::NO_SUCH_ADDRESS, "a make is asked only from a reserved row: {no_row:?}");
    // The erased address still holds its TEXT: a fresh request for it, under a new key, for the same agent or for
    // another, and a binding of it as an account, are refused by Memory at the row by the text, with one of its
    // two words for a key an erase shut (neither names the erased row).
    let shut_by_memory = |word: &Name| word == &Name::new("memory.row_erased") || word == &Name::new("memory.not_shown");
    let other = id_of(&vault.let_in_agent("Courier", Some(home())));
    for agent in [scout, other] {
        let fresh = refusal(&mut vault, None, verbs::REQUEST, &request_for(agent, "Scout@Example.net"));
        assert!(shut_by_memory(&fresh.word), "{fresh:?}");
    }
    let bound = refusal(&mut vault, None, verbs::BIND, &BindArgs { platform: EMAIL, address: "scout@example.net".into(), login: login_handle("owner"), facet: None });
    assert!(shut_by_memory(&bound.word), "{bound:?}");
    assert!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).is_empty(), "nothing was reserved or bound");
    assert_eq!((provider_count(&mut vault, "provisions"), provider_count(&mut vault, "attempts")), (1, 1), "no provider heard of any of it: the one make before the erase is all");
}

/// The row by an address's text follows the address that holds the text NOW: after a reservation was withdrawn
/// and the text reserved anew, an erase of the old, dead row does not shut the text under the live address: its
/// holder releases it and takes it again inside the hold.
#[test]
fn an_erase_of_a_withdrawn_reservation_does_not_shut_the_text_under_the_address_that_holds_it_now() {
    let mut vault = open(Provides::AtOnce);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let dead: Changed = call(&mut vault, None, verbs::RESERVE, &ReserveArgs { request: request_for(scout, "scout@example.net"), key: login_handle("a first key") });
    let withdrawn: Changed = call(&mut vault, None, verbs::WITHDRAW, &AddressRef { identity: dead.identity });
    assert_eq!(withdrawn.state, StateSeen::NotMade);
    let live: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    vault.ticks(3);
    assert_ne!(live.identity, dead.identity);
    vault.erase_confirmed(&pack_channel_identity::address_key(dead.identity), home());
    vault.ticks_and_refusals(4);
    assert_eq!(address(&mut vault, None, live.identity).map(|seen| seen.state), Some(StateSeen::Bound), "the live address stands");
    let released: Changed = call(&mut vault, None, verbs::RELEASE, &AddressRef { identity: live.identity });
    assert_eq!(released.state, StateSeen::HeldBack);
    let again: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!((again.identity, again.state), (live.identity, StateSeen::Provisioned), "its last holder takes it again: the text is not shut");
}

/// A provider that cannot tell what became of a make: the address is shown as unresolved (a state a list shows),
/// the READ is armed again up to `identity.settle.reads`, and no `provision` is ever asked from it again.
#[test]
fn a_make_the_provider_cannot_tell_of_is_shown_as_unresolved_its_read_is_armed_again_up_to_the_settings_bound_and_no_second_provision_is_asked() {
    let mut vault = open(Provides::NeverTells);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    done(vault.set(None, keys::SETTLE_READS, Value::Int(2)), &setting_verbs::SET);
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!(asked.state, StateSeen::Requested);
    let reads = |vault: &mut proofs_host::Vault| stored::<AddressRow>(vault, &kinds::ADDRESS).first().map(|row| row.reads);
    vault.tick_after(60_000);
    assert_eq!(reads(&mut vault), Some(1));
    assert!(matches!(addresses(&mut vault, None).as_slice(), [seen] if seen.state == StateSeen::Unresolved), "the list shows the address as unresolved");
    let route: ReadAnswer = call(&mut vault, None, verbs::READ, &ReadArgs::Route { platform: EMAIL, address: "scout@example.net".into() });
    assert_eq!(route, ReadAnswer::Route(None), "an address that is not made yet is handed nothing that arrives");
    vault.tick_after(60_000);
    assert_eq!(reads(&mut vault), Some(2), "the read was armed again");
    vault.tick_after(60_000);
    vault.tick_after(60_000);
    assert_eq!(reads(&mut vault), Some(2), "at the bound the read is armed no more");
    // A person asks again: one more read, never a make.
    let again: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!((again.identity, again.state), (asked.identity, StateSeen::Unresolved));
    vault.tick_after(1_000);
    assert_eq!((reads(&mut vault), provider_count(&mut vault, "provisions")), (Some(3), 1), "one make at the provider, whatever its `prove` answers");
}

/// A provider whose `describe` names a price is asked to make nothing: no hold of the payer's can be bound to a
/// provider's quote yet (need G73), and the refusal says so. No row is reserved.
#[test]
fn a_provider_that_names_a_price_before_or_after_the_reservation_is_asked_to_make_nothing_and_the_refusal_names_the_need() {
    let mut vault = open(Provides::Priced);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let priced = refusal(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    assert_eq!(priced.word, words::PRICED_MAKE, "{priced:?}");
    assert!(priced.why.contains("G73"), "{}", priced.why);
    assert_eq!(provider_count(&mut vault, "provisions"), 0);
    assert!(stored::<AddressRow>(&mut vault, &kinds::ADDRESS).is_empty(), "no row was reserved");
    // A provider that names a price only AFTER the row was reserved: the check stands before `provision` itself.
    let mut vault = open(Provides::PricedLater);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let reserved: Changed = call(&mut vault, None, verbs::RESERVE, &ReserveArgs { request: request_for(scout, "scout@example.net"), key: login_handle("a key") });
    assert_eq!(reserved.state, StateSeen::Requested, "reserved while the provider named no price");
    // A make that was never opened asks no provider: the opening is committed first.
    let unopened = refusal(&mut vault, None, verbs::MAKE, &AddressRef { identity: reserved.identity });
    assert_eq!(unopened.word, words::NO_SUCH_STEP, "{unopened:?}");
    let _: Changed = call(&mut vault, None, verbs::OPEN_MAKE, &AddressRef { identity: reserved.identity });
    vault.tick_after(PRICED_FROM_MS);
    let priced = refusal(&mut vault, None, verbs::MAKE, &AddressRef { identity: reserved.identity });
    assert_eq!(priced.word, words::PRICED_MAKE, "{priced:?}");
    assert_eq!((provider_count(&mut vault, "provisions"), provider_count(&mut vault, "attempts")), (0, 0), "its make was not called");
}

/// `identity.release.hold` under zero is no hold anyone set: a release is refused, never taken as "no hold", and
/// the provider is asked nothing.
#[test]
fn a_release_under_a_hold_set_under_zero_is_refused_and_the_address_stays_live() {
    let mut vault = open(Provides::AtOnce);
    let scout = id_of(&vault.let_in_agent("Scout", Some(home())));
    let asked: Changed = call(&mut vault, None, verbs::REQUEST, &request_for(scout, "scout@example.net"));
    vault.ticks(3);
    done(vault.set_signed(None, keys::RELEASE_HOLD, Value::Int(-5)), &setting_verbs::SET);
    let refused = refusal(&mut vault, None, verbs::RELEASE, &AddressRef { identity: asked.identity });
    assert_eq!(refused.word, words::UNREADABLE, "{refused:?}");
    assert!(refused.why.contains(keys::RELEASE_HOLD.as_str()), "{}", refused.why);
    assert_eq!((provider_count(&mut vault, "releases"), address(&mut vault, None, asked.identity).map(|seen| seen.state)), (0, Some(StateSeen::Bound)));
}

/// A passport pins one giving of an address, not the address: after the account is unbound and bound by another
/// person, nobody selects the old pin on the thread and nobody's face is shown for it; a plain pin does not take
/// it over, and only the owner's change writes the passport anew.
#[test]
fn after_an_account_is_unbound_and_bound_by_another_person_the_old_passport_chooses_nothing_until_the_owners_change() {
    let mut vault = open(Provides::AtOnce);
    let bea = vault.let_in("Bea", Some(home()));
    let account = bind(&mut vault, Some(&bea), "desk@example.com");
    let thread = thread(&mut vault, None, "the lease");
    let pinned: Pinned = call(&mut vault, None, verbs::REPIN, &PinArgs { thread: thread.clone(), identity: account });
    assert_eq!(pinned.state, PinState::Written);
    let _: Changed = call(&mut vault, Some(&bea), verbs::UNBIND, &AddressRef { identity: account });
    // The Owner binds the same address: the same id, another holder, another giving.
    assert_eq!(bind(&mut vault, None, "desk@example.com"), account);
    let stale = refusal(&mut vault, None, verbs::SELECT, &select(&thread, Some(Relationship::WorkDeal)));
    assert_eq!(stale.word, words::NONE_FITS, "the passport names the giving that is over: {stale:?}");
    let not_taken_over = refusal(&mut vault, None, verbs::PIN, &PinArgs { thread: thread.clone(), identity: account });
    assert_eq!(not_taken_over.word, words::THREAD_PINNED, "{not_taken_over:?}");
    let replaced: Pinned = call(&mut vault, None, verbs::REPIN, &PinArgs { thread: thread.clone(), identity: account });
    assert_eq!(replaced.state, PinState::Replaced);
    let chosen: Selected = call(&mut vault, None, verbs::SELECT, &select(&thread, Some(Relationship::WorkDeal)));
    assert_eq!((chosen.identity, chosen.pinned), (account, true));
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
