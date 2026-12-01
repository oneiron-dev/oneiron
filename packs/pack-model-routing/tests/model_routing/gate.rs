//! One test per sentence of the pack's gate that the core can carry, named as the sentence. A sentence the core
//! cannot carry yet has no test here: the pack's notes name the need.

use super::fillers::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_gate::core_body::part_b::line::LineSeen;
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::ActInput;
use core_setting::SettingPlace;
use pack_model_routing::forms::{AttemptAsked, Bind, CallAnswered, CallAsked, CallKind, Cooldown, CooldownWhy, FailureClass, Here, Locality, OffersAsked, OffersShown, PaidBy, PassedOver, SlotAnswer, Unable};
use pack_model_routing::{keys, kinds, verbs, words};
use proofs_host::{Vault, refused};

const HOUR_MS: u64 = 3_600_000;

fn passed(pack: &str, why: Unable) -> PassedOver {
    PassedOver { offer: offer_of(pack), why }
}

// Sentence 1. The receipt ends in the pack's word `model.served`; the names (the offer served, the model, the one
// passed over) are in the answer: a receipt carries a word and no record of a pack's (the rest of need G114).
#[test]
fn a_member_calls_generate_for_a_role_bound_to_two_offers_of_two_fillers_the_first_answers_rate_limited_with_a_reset_the_second_serves_and_the_answer_names_the_offer_served_and_the_one_passed_over() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", serves)]);
    let bea = vault.let_in("Bea", Some(home()));
    let done = vault.call_as(&bea.key, verbs::GENERATE, &chat(), home());
    let core_gate::types::CallAnswer::Done { output, receipt } = done else { panic!("the member's call is served: {done:?}") };
    assert_eq!(receipt.word, Some(words::SERVED), "the receipt of a served call ends in the pack's word");
    let answered: CallAnswered = proofs_host::decode(&output);
    assert_eq!(answered.served.offer, offer_of("filler-b"));
    assert_eq!(answered.served.model, "family/filler-b", "the model's name is a field of its own");
    assert_eq!(answered.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::RateLimited))]);
    assert_eq!(answered.parts, match serves(0, core_pack_api::rows::scope::Moment(0)) { SlotAnswer::Served { parts, .. } => parts, _ => unreachable!() });
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 1), "each filler was handed one request");
    // Who served is named with no route: the answer holds no host and no path of a provider.
    let bytes = postcard::to_allocvec(&answered).expect("plain data");
    assert!(!bytes.windows(11).any(|window| window == b"example.com") && !bytes.windows(3).any(|window| window == b"/v1"), "the answer names a route");
}

// Sentence 2.
#[test]
fn after_that_call_a_cooldown_row_exists_and_after_a_close_and_a_reopen_the_next_call_skips_the_cooling_offer_and_at_a_tick_past_the_reset_it_is_tried_again_and_the_here_report_has_run() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", serves)]);
    let bea = vault.let_in("Bea", Some(home()));
    let _: CallAnswered = vault.done_by(Some(bea.key), verbs::GENERATE, &chat(), home());
    let rests: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    assert_eq!(rests.len(), 1, "one offer rests: {rests:?}");
    assert_eq!((rests[0].offer.clone(), rests[0].why), (offer_of("filler-a"), CooldownWhy::RateWindow));
    // The vault was closed and opened again by the scan. The next call skips the offer that rests.
    let mut again = chat();
    again.params.insert("temperature".to_string(), "0".to_string());
    let second: CallAnswered = vault.done_by(Some(bea.key), verbs::GENERATE, &again, home());
    assert!(matches!(second.served.passed_over.as_slice(), [PassedOver { why: Unable::Cooling { why: CooldownWhy::RateWindow, .. }, .. }]), "{:?}", second.served.passed_over);
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 2), "the resting offer was not asked");
    // Past the reset (one hour after the first request) it is tried again.
    assert!(vault.tick_after(2 * HOUR_MS).refused.is_empty());
    again.params.insert("temperature".to_string(), "1".to_string());
    let third: CallAnswered = vault.done_by(Some(bea.key), verbs::GENERATE, &again, home());
    assert_eq!(third.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::RateLimited))]);
    assert_eq!(requests_at(&mut vault, "filler-a"), 2, "the offer was tried again after its reset");
    // The job that asks each filler what it serves here ran at its cadence, with no ask.
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    let here: Vec<Here> = rows_in_form(&mut vault, &kinds::HERE);
    let fillers: Vec<&str> = here.iter().map(|row| row.filler.as_str()).collect();
    assert_eq!(fillers, vec!["filler-a", "filler-b"], "one row for each filler a provider names");
    assert!(here.iter().all(|row| row.models.len() == 1 && row.models[0].ready));
}

// Sentence 4, its first half and the read.
#[test]
fn an_attempt_at_an_offer_outside_the_callers_binding_is_refused_and_model_offers_shows_the_caller_why_an_offer_cannot_serve() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", serves), offered("filler-c", serves)]);
    let bea = vault.let_in("Bea", Some(home()));
    // The role `chat` is bound to all three by the season; the Setting binds it to two of them.
    let roles = Value::Map([("chat".to_string(), Value::List(vec![Value::Text(offer_of("filler-a")), Value::Text(offer_of("filler-b"))]))].into());
    proofs_host::done(vault.set(None, keys::ROLES, roles), &Name::new("setting.set"));
    let outside = AttemptAsked { offer: offer_of("filler-c"), kind: CallKind::Generate, call: chat() };
    let refusal = refused(vault.call_as(&bea.key, verbs::ATTEMPT_FREE, &outside, home()));
    assert_eq!(refusal.word, words::OFFER_NOT_BOUND, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-c"), 0, "no request reached the filler of the offer outside the binding");
    // After one call the first offer rests: the read says so, to this caller, for this role.
    let _: CallAnswered = vault.done_by(Some(bea.key), verbs::GENERATE, &chat(), home());
    let shown: OffersShown = vault.done_by(Some(bea.key), verbs::OFFERS, &OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate }, home());
    assert_eq!(shown.able.iter().map(|able| able.offer.clone()).collect::<Vec<_>>(), vec![offer_of("filler-b")]);
    assert!(matches!(shown.unable.as_slice(), [PassedOver { offer, why: Unable::Cooling { .. } }] if offer == &offer_of("filler-a")), "{:?}", shown.unable);
}

// Sentence 5, its last part.
#[test]
fn an_offer_paid_by_use_is_refused_on_model_attempt_free_and_no_request_leaves() {
    let mut vault = vault_with(&[Offered { paid: PaidBy::Use, ..offered("filler-a", serves) }]);
    let bea = vault.let_in("Bea", Some(home()));
    let asked = AttemptAsked { offer: offer_of("filler-a"), kind: CallKind::Generate, call: chat() };
    let refusal = refused(vault.call_as(&bea.key, verbs::ATTEMPT_FREE, &asked, home()));
    assert_eq!(refusal.word, words::OFFER_PAID_BY_USE, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 0);
}

fn invalid_request(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    fails_with(FailureClass::InvalidRequest)
}
fn auth(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    fails_with(FailureClass::Auth)
}
fn empty(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    fails_with(FailureClass::Empty)
}
fn cut_after_send(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    fails_with(FailureClass::CutAfterSend)
}

// Sentence 6, on offers that are not paid by use.
#[test]
fn invalid_request_ends_the_call_with_no_second_attempt_and_auth_and_empty_hand_on_and_cut_after_send_ends_as_not_confirmed_and_sends_nothing_again() {
    let mut vault = vault_with(&[offered("filler-a", invalid_request), offered("filler-b", serves)]);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, FailureClass::InvalidRequest.word(), "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 0), "no second attempt");

    let mut vault = vault_with(&[offered("filler-a", auth), offered("filler-b", empty), offered("filler-c", serves)]);
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(answered.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::Auth)), passed("filler-b", Unable::Failed(FailureClass::Empty))]);
    assert_eq!(answered.served.offer, offer_of("filler-c"));

    let mut vault = vault_with(&[offered("filler-a", cut_after_send), offered("filler-b", serves)]);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, words::NOT_CONFIRMED, "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 0), "nothing was sent again, to this offer or the next");

    // On the paid verb: the attempt's act is done with its class and its quote counted, the call ends as not
    // confirmed, and nothing is sent again.
    let mut vault = vault_with(&[Offered { paid: PaidBy::Use, ..offered("filler-a", cut_after_send) }, offered("filler-b", serves)]);
    let line = open_a_line(&mut vault);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, words::NOT_CONFIRMED, "{refusal}");
    let (held, spent) = held_and_spent(&mut vault, line);
    assert!(held + spent > 0, "the quote of the request that left is counted on the line");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 0), "nothing was sent again");
}

fn route_refused(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    fails_with(FailureClass::RouteRefused)
}

// The end of a call no offer served, as the old walk ended it (and the intent of the old pull request 8206).
#[test]
fn when_every_offer_was_refused_for_a_limit_the_call_ends_with_model_all_cooling_and_when_every_route_was_refused_it_ends_as_a_route_refusal_that_may_be_tried_again() {
    // Both offers are refused for a limit in this very call: they are parked, and the caller is told so.
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", rate_limited)]);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, words::ALL_COOLING, "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 1));
    // One refused for a limit and one that failed another way: not every offer is parked, the last failure ends it.
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", auth)]);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, FailureClass::Auth.word(), "{refusal}");
    // Every offer refused for its route: one status a client may try again, and no rest is kept.
    let mut vault = vault_with(&[offered("filler-a", route_refused), offered("filler-b", route_refused)]);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, FailureClass::RouteRefused.word(), "{refusal}");
    assert!(rows_in_form::<Cooldown>(&mut vault, &kinds::COOLDOWN).is_empty(), "a refused route starts no rest");
}

fn asks_a_title() -> CallAsked {
    CallAsked { schema: Some("{\"type\": \"object\", \"required\": [\"title\"]}".to_string()), ..chat() }
}

// Sentence 7.
#[test]
fn a_reply_that_does_not_fit_its_schema_is_asked_again_at_most_model_schema_attempts_times_and_only_when_the_served_locality_is_not_third_party() {
    // An offer on the owner's own server, default of three attempts: the third reply fits.
    let mut vault = vault_with(&[Offered { locality: Locality::OwnServer, ..offered("filler-a", fits_its_schema_at_the_third_asking) }]);
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &asks_a_title(), home());
    assert_eq!(answered.served.locality, Locality::OwnServer);
    assert_eq!(requests_at(&mut vault, "filler-a"), 3, "asked again twice");
    // At most the Setting's count: with two attempts the call ends, and the filler was asked twice.
    let mut vault = vault_with(&[Offered { locality: Locality::OwnServer, ..offered("filler-a", never_fits_its_schema) }]);
    proofs_host::done(vault.set(None, keys::SCHEMA_ATTEMPTS, Value::Int(2)), &Name::new("setting.set"));
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &asks_a_title(), home()));
    assert_eq!(refusal.word, words::SCHEMA_NOT_MET, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 2);
    // A third party's offer is not asked again.
    let mut vault = vault_with(&[offered("filler-a", fits_its_schema_at_the_third_asking)]);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &asks_a_title(), home()));
    assert_eq!(refusal.word, words::SCHEMA_NOT_MET, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "one request, and no second one");
}

// Sentence 8.
#[test]
fn no_row_of_this_pack_holds_a_part_of_the_request_or_of_the_answer_and_a_call_of_model_generate_unkept_leaves_no_kept_answer() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    // Off the record: the words are answered and are in no stored row of the vault, the Gate's kept answers too.
    let answered: CallAnswered = vault.owner(verbs::GENERATE_UNKEPT, &chat(), home());
    assert!(format!("{:?}", answered.parts).contains(ANSWER_WORDS), "the caller was answered the words");
    assert_eq!(vault.tables_holding(ANSWER_WORDS.as_bytes()), Vec::<String>::new(), "no row holds the answer of a call off the record");
    vault.reopen();
    // On the record: the Gate keeps the answer for a repeat of the call, and no row of this pack holds a part of it.
    let _: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    let holding = vault.tables_holding(ANSWER_WORDS.as_bytes());
    assert!(!holding.is_empty(), "the check can see the words: the Gate's kept answer holds them");
    assert!(holding.iter().all(|table| !table.starts_with("model.")), "a row of this pack holds the answer: {holding:?}");
    let request = vault.tables_holding(REQUEST_WORDS.as_bytes());
    assert!(request.iter().all(|table| !table.starts_with("model.")), "a row of this pack holds the request: {request:?}");
}

// Sentence 4: a person's own list of models narrows that person's binding, and nobody else's. PART: the person with
// the list is the Owner. For a member it cannot be set up through the door today: the Owner's `setting.set` of
// another person's slot is refused (`gate.outside_the_place`: the slot must be the act's own), and a member holds no
// power `setting.set` (`grant.missing_power`). The rule that is proved is the same: a value at a person's place is
// read for that person's acts alone.
#[test]
fn an_agent_whose_own_list_holds_one_model_is_refused_an_attempt_at_an_offer_outside_it_and_model_offers_shows_that_agent_why_and_shows_no_other_agents_list() {
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    let bea = vault.let_in("Bea", Some(home()));
    let owner = vault.owner_person().id();
    let own_list = SlotValue { key: keys::AGENT_MODELS, place: SettingPlace::Person(owner), value: Value::List(vec![Value::Text("family/filler-b".to_string())]) };
    let frame = ActInput { args: postcard::to_allocvec(&own_list).expect("plain data"), ..ActInput::default() };
    proofs_host::done(vault.call(None, SET, frame, core_vault::log::log_place()), &SET);
    let outside = AttemptAsked { offer: offer_of("filler-a"), kind: CallKind::Generate, call: chat() };
    let refusal = refused(vault.owner_answer(verbs::ATTEMPT_FREE, &outside, home()));
    assert_eq!(refusal.word, words::OFFER_NOT_BOUND, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 0, "the refused attempt handed the filler no request");
    let asked = OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate };
    let his: OffersShown = vault.owner(verbs::OFFERS, &asked, home());
    assert_eq!(his.unable, vec![passed("filler-a", Unable::OutsideCallersModels)], "he is shown why the offer cannot serve him");
    assert_eq!(his.able.len(), 1);
    // Another person is bound to both offers and is shown nothing of his list.
    let hers: OffersShown = vault.done_by(Some(bea.key.clone()), verbs::OFFERS, &asked, home());
    assert_eq!((hers.able.len(), hers.unable.len()), (2, 0), "{hers:?}");
    let served: CallAnswered = vault.done_by(Some(bea.key), verbs::GENERATE, &chat(), home());
    assert_eq!(served.served.offer, offer_of("filler-a"));
}

/// The line of `home()` in the pack's unit, opened by the Owner with the core's verb; its id.
fn open_a_line(vault: &mut Vault) -> LineId {
    let payer = vault.owner_person().id();
    let issuer = Some(MachineId(vault.host().gate().machine()));
    let spec = LineSpec { payer, unit: Unit::new(UnitClass::Credit, pack_model_routing::UNIT_MICRO_USD), place: home(), issuer };
    vault.owner(Name::new("line.open"), &spec, core_vault::log::log_place())
}

fn held_and_spent(vault: &mut Vault, line: LineId) -> (u64, u64) {
    let seen: LineSeen = vault.owner(Name::new("line.read"), &line, core_vault::log::log_place());
    (seen.held, seen.spent)
}

// Sentence 5.
#[test]
fn model_attempt_paid_holds_the_quote_on_the_payers_line_before_the_request_and_a_line_at_its_cap_refuses_the_attempt_and_work_nobody_waits_on_ends_with_model_unpaid_and_no_request_leaves() {
    let mut vault = vault_with(&[Offered { paid: PaidBy::Use, ..offered("filler-a", serves) }]);
    // With no line at the place, nothing is held and no request leaves.
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, words::UNPAID, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 0, "no request left without a hold");
    // With a line: the quote is counted on it, and the call is served.
    let line = open_a_line(&mut vault);
    let mut call = chat();
    call.params.insert("max_output_tokens".to_string(), "100".to_string());
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &call, home());
    let (held, spent) = held_and_spent(&mut vault, line);
    let quote = held + spent;
    assert!(quote > 0, "the quote was counted on the payer's line: held {held}, spent {spent}");
    assert!(answered.served.cost.is_some_and(|cost| cost > 0 && cost <= quote), "the cost read back is within the quote: {:?} of {quote}", answered.served.cost);
    assert_eq!(requests_at(&mut vault, "filler-a"), 1);
    // A line at its cap refuses the attempt: work nobody waits on ends with `model.unpaid`, and no request leaves.
    proofs_host::done(vault.set(None, Name::new("line.cap"), Value::Int(quote as i64)), &SET);
    let nobody_waits = CallAsked { nobody_waits: true, ..call.clone() };
    let mut second = nobody_waits.clone();
    second.params.insert("temperature".to_string(), "0".to_string());
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &second, home()));
    assert_eq!(refusal.word, words::UNPAID, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "the refused attempt handed the filler no request");
    assert_eq!(held_and_spent(&mut vault, line), (held, spent), "and nothing more is counted on the line");
}

// "On this machine" is derived, never typed: an offer whose provider has no host serves only once its filler's
// report says the model is ready here, and it is then named as on the device.
#[test]
fn an_offer_whose_provider_has_no_host_is_passed_over_until_its_fillers_report_says_it_is_ready_here_and_then_serves_as_on_the_device() {
    let mut vault = vault_with(&[Offered { on_this_machine: true, ..offered("filler-a", serves) }, offered("filler-b", serves)]);
    let first: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(first.served.passed_over, vec![passed("filler-a", Unable::NotReadyHere)], "no report of its filler yet");
    assert_eq!((first.served.offer.clone(), first.served.locality), (offer_of("filler-b"), Locality::ThirdParty));
    // The job that asks the fillers fires at its cadence.
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    let mut again = chat();
    again.params.insert("temperature".to_string(), "0".to_string());
    let second: CallAnswered = vault.owner(verbs::GENERATE, &again, home());
    assert_eq!((second.served.offer, second.served.locality, second.served.passed_over.len()), (offer_of("filler-a"), Locality::OnDevice, 0));
}

// An act stays where it was judged: an offer's rest is one row for each place that met it.
#[test]
fn an_offers_rest_is_one_row_for_each_place_and_a_clear_in_one_place_leaves_the_row_of_another() {
    let offers = [offered("filler-a", rate_limited), offered("filler-b", serves)];
    let mut vault = vault_with(&offers);
    catalogue_at(&mut vault, &offers, elsewhere());
    let _: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    let there: CallAnswered = vault.owner(verbs::GENERATE, &chat(), elsewhere());
    assert_eq!(there.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::RateLimited))], "the other world met the limit itself");
    assert_eq!(rows_in_form::<Cooldown>(&mut vault, &kinds::COOLDOWN).len(), 2, "one row for each place");
    let cleared: pack_model_routing::forms::RowsChanged = vault.owner(verbs::COOLDOWN_CLEAR, &pack_model_routing::forms::Named { name: offer_of("filler-a") }, home());
    assert_eq!(cleared.removed, 1);
    assert_eq!(rows_in_form::<Cooldown>(&mut vault, &kinds::COOLDOWN).len(), 1, "the other place's row stands");
    // There the offer still rests; here it is tried again.
    let mut again = chat();
    again.params.insert("temperature".to_string(), "0".to_string());
    let still: CallAnswered = vault.owner(verbs::GENERATE, &again, elsewhere());
    assert!(matches!(still.served.passed_over.as_slice(), [PassedOver { why: Unable::Cooling { .. }, .. }]), "{:?}", still.served.passed_over);
    let _: CallAnswered = vault.owner(verbs::GENERATE, &again, home());
    assert_eq!(requests_at(&mut vault, "filler-a"), 3, "home, elsewhere, and home again after the clear");
}

fn window_spent(_: u64, at: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    SlotAnswer::Failed(pack_model_routing::forms::Failure { resets_at: vec![at.0 / 1000 + 5 * 3600], spent: Some(pack_model_routing::forms::SpentKind::Window), ..pack_model_routing::forms::Failure::of(FailureClass::QuotaSpent) })
}

// The invariant kept from the dropped sign-in of a plan: a plan's spent window is a rest of that offer until its
// reset, and leads to no charge.
#[test]
fn a_plans_spent_window_is_a_rest_of_that_offer_until_its_reset_and_leads_to_no_charge() {
    let mut vault = vault_with(&[Offered { paid: PaidBy::Plan, ..offered("filler-a", window_spent) }, offered("filler-b", serves)]);
    let line = open_a_line(&mut vault);
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(answered.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::QuotaSpent))]);
    assert_eq!(answered.served.cost, None, "the offer that served is free");
    assert_eq!(held_and_spent(&mut vault, line), (0, 0), "nothing is held or counted on the line for an offer paid by a plan");
    let rests: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    assert_eq!(rests.len(), 1);
    assert_eq!((rests[0].offer.clone(), rests[0].why), (offer_of("filler-a"), CooldownWhy::SpentWindow));
    // Five hours is past the longest rest of a rate limit's default, and inside the window's own reset: it still rests
    // one hour before its reset, and is tried again after it.
    assert!(vault.tick_after(4 * HOUR_MS).refused.is_empty());
    let mut again = chat();
    again.params.insert("temperature".to_string(), "0".to_string());
    let second: CallAnswered = vault.owner(verbs::GENERATE, &again, home());
    assert!(matches!(second.served.passed_over.as_slice(), [PassedOver { why: Unable::Cooling { why: CooldownWhy::SpentWindow, .. }, .. }]), "{:?}", second.served.passed_over);
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "the plan's offer was not asked while its window is spent");
}

fn chooses_the_second(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    served_text("{\"model\": \"family/second\", \"effort\": \"high\"}")
}

fn chooses_a_model_nobody_put(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    served_text("{\"model\": \"family/another\", \"effort\": \"high\"}")
}

// `model.choose`: one typed question; routing is by description, and only a model put to the choice binds.
#[test]
fn model_choose_answers_one_of_the_models_put_to_it_with_its_effort_and_a_reply_that_names_another_model_binds_nothing() {
    use pack_model_routing::forms::{ChooseAsked, Chosen, ModelDescribed};
    let described = |model: &str, description: &str| ModelDescribed { model: model.to_string(), description: description.to_string() };
    let asked = ChooseAsked { task: "sum a column of numbers".to_string(), models: vec![described("family/first", "long reasoning, slow"), described("family/second", "fast, exact with numbers")] };
    let mut vault = vault_with(&[offered("filler-a", chooses_the_second)]);
    let chosen: Chosen = vault.owner(verbs::CHOOSE, &asked, home());
    assert_eq!(chosen, Chosen { model: "family/second".to_string(), effort: Some("high".to_string()) });
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "one question, one request");
    let mut vault = vault_with(&[offered("filler-a", chooses_a_model_nobody_put)]);
    let refusal = refused(vault.owner_answer(verbs::CHOOSE, &asked, home()));
    assert_eq!(refusal.word, words::SCHEMA_NOT_MET, "{refusal}");
}

// A model past the day it retires serves no call: its offer is passed over, and the read of offers says why.
#[test]
fn an_offer_whose_model_has_retired_is_passed_over_and_model_offers_says_so() {
    use pack_model_routing::forms::{Model, Prices, RowsChanged};
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    let retired = Model {
        id: "family/filler-a".to_string(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 100_000,
        max_output_tokens: 1_000,
        prices: Prices::default(),
        descriptions: ["a model that retired".to_string(), String::new(), String::new(), String::new()],
        scores: Vec::new(),
        retires_at: Some(core_pack_api::rows::scope::Moment(1)),
            abilities: Vec::new(),
    };
    let put: RowsChanged = vault.owner(verbs::MODEL_PUT, &retired, home());
    assert_eq!(put.put, 1);
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!((answered.served.offer.clone(), answered.served.passed_over.clone()), (offer_of("filler-b"), vec![passed("filler-a", Unable::Retired)]));
    let shown: OffersShown = vault.owner(verbs::OFFERS, &OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate }, home());
    assert_eq!(shown.unable, vec![passed("filler-a", Unable::Retired)]);
    assert_eq!(requests_at(&mut vault, "filler-a"), 0, "the retired model's filler was handed no request");
}

fn credit_spent(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    SlotAnswer::Failed(pack_model_routing::forms::Failure { spent: Some(pack_model_routing::forms::SpentKind::Credit), ..pack_model_routing::forms::Failure::of(FailureClass::QuotaSpent) })
}

// The old account park: a prepaid provider's spent credit rests every offer of that provider until an Owner clears
// it, and one clear puts them all back.
#[test]
fn a_prepaid_providers_spent_credit_parks_every_offer_of_it_and_one_clear_puts_them_all_back() {
    use pack_model_routing::forms::{Named, Offer, RowsChanged};
    let mut vault = vault_with(&[Offered { prepaid: true, ..offered("filler-a", credit_spent) }, offered("filler-b", serves)]);
    // A second offer of the same provider, bound to no role.
    let second = Offer { name: "offer-filler-a-second".to_string(), model: "family/filler-a".to_string(), provider: "filler-a".to_string(), wire_model: model_of("filler-a"), kinds: vec![CallKind::Generate], paid: PaidBy::Free };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &second, home());
    assert_eq!(put.put, 1);
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(answered.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::QuotaSpent))]);
    let mut rests: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    rests.sort_by(|a, b| a.offer.cmp(&b.offer));
    let parked: Vec<(String, CooldownWhy)> = rests.iter().map(|rest| (rest.offer.clone(), rest.why)).collect();
    assert_eq!(parked, vec![(offer_of("filler-a"), CooldownWhy::SpentCredit), ("offer-filler-a-second".to_string(), CooldownWhy::SpentCredit)], "every offer of the prepaid provider rests");
    // A day later it still rests: spent credit waits for an Owner, not for a reset.
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    let mut again = chat();
    again.params.insert("temperature".to_string(), "0".to_string());
    let later: CallAnswered = vault.owner(verbs::GENERATE, &again, home());
    assert!(matches!(later.served.passed_over.as_slice(), [PassedOver { why: Unable::Cooling { why: CooldownWhy::SpentCredit, .. }, .. }]), "{:?}", later.served.passed_over);
    let cleared: RowsChanged = vault.owner(verbs::COOLDOWN_CLEAR, &Named { name: offer_of("filler-a") }, home());
    assert_eq!(cleared.removed, 2, "one clear puts every offer of the account back");
    assert!(rows_in_form::<Cooldown>(&mut vault, &kinds::COOLDOWN).is_empty());
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "the parked offer was not asked while it rested");
}

// An attempt that waited on its filler's held entry (`PortAnswer::Held`) runs again and finds that same entry done:
// one request reached the filler, and its answer is read. The filler declares its entry a one-way send, so the Gate
// holds it for an ask every time.
#[test]
fn a_members_attempt_that_waited_on_its_fillers_held_entry_runs_again_after_the_go_and_one_request_reached_the_filler_and_its_answer_is_read() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), Offered { asks_first: true, ..offered("filler-b", serves) }]);
    let bea = vault.let_in("Bea", Some(home()));
    let asked = AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat() };
    let held = vault.call_as(&bea.key, verbs::ATTEMPT_FREE, &asked, home());
    let core_gate::types::CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the attempt waits on its filler's held entry: {held:?}") };
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "nothing reached the filler before the go");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == core_gate::types::ReceiptEnd::Applied).count(), 1, "the attempt that waited read its filler's answer and is done: {receipts:?}");
    assert!(vault.open_asks().is_empty(), "no second entry asks anybody");
    assert_eq!(requests_at(&mut vault, "filler-b"), 1, "ONE request reached the filler");
}

// The order of a walk's attempts is a function of the act alone: the walk binds once, through `model.bind`, an act
// of its own whose answer the Gate keeps with the walk's act; a walk that runs again is handed that binding and so
// makes the same calls in the same order. The run-again itself has no door today (request MR-5): the Gate cannot
// keep a walk waiting on an attempt that waits on a held entry, and it holds no attempt for an ask of its own. What
// is proved here: a refusal of the Gate that is not the Line's is handed back as it is and is never read as
// "unpaid", and nothing is sent to the offer whose entry is held.
#[test]
fn a_walk_binds_once_as_an_act_of_its_own_and_a_refusal_that_is_not_the_lines_is_handed_back_as_it_is_and_never_read_as_unpaid() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), Offered { asks_first: true, ..offered("filler-b", serves) }]);
    let bea = vault.let_in("Bea", Some(home()));
    let refusal = refused(vault.call_as(&bea.key, verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, Name::new("gate.nested_act_held"), "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 0), "nothing reached the offer whose entry is held");
    // A member's paid attempt on the Owner's line: the Line's word for it is handed back as it is.
    let mut vault = vault_with(&[offered("filler-a", rate_limited), Offered { paid: PaidBy::Use, ..offered("filler-b", serves) }]);
    open_a_line(&mut vault);
    let bea = vault.let_in("Bea", Some(home()));
    let refusal = refused(vault.call_as(&bea.key, verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, Name::new("line.payer_must_be_asked"), "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 0);
}

fn one_paid_and_one_free_offer_and_a_line_at_its_cap() -> Vault {
    let mut vault = vault_with(&[Offered { paid: PaidBy::Use, ..offered("filler-a", serves) }, offered("filler-b", serves)]);
    open_a_line(&mut vault);
    proofs_host::done(vault.set(None, Name::new("line.cap"), Value::Int(1)), &SET);
    vault
}

// Sentence 5 and the old walk's rule (old `models/walk.rs`, `ends_call` on a denied budget): with `model.when_unpaid`
// at its default a call the line does not pay for ends, for work somebody waits on and for work nobody waits on.
#[test]
fn when_the_payers_line_does_not_hold_the_quote_the_call_ends_with_model_unpaid_and_names_the_key_and_no_request_reaches_the_free_offer() {
    let mut vault = one_paid_and_one_free_offer_and_a_line_at_its_cap();
    for nobody_waits in [true, false] {
        let refusal = refused(vault.owner_answer(verbs::GENERATE, &CallAsked { nobody_waits, ..chat() }, home()));
        assert_eq!(refusal.word, words::UNPAID, "{refusal}");
        assert!(refusal.to_string().contains(keys::WHEN_UNPAID.as_str()) && refusal.to_string().contains("line.over_cap"), "the refusal names the key that lets the call go on, and the Line's word: {refusal}");
    }
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 0), "no request left, to the paid offer or the free one");
}

#[test]
fn with_model_when_unpaid_set_to_free_offers_the_walk_goes_on_and_the_free_offer_serves_work_somebody_waits_on_as_well() {
    let mut vault = one_paid_and_one_free_offer_and_a_line_at_its_cap();
    proofs_host::done(vault.set(None, keys::WHEN_UNPAID, Value::Text("free_offers".to_string())), &SET);
    for nobody_waits in [true, false] {
        let answered: CallAnswered = vault.owner(verbs::GENERATE, &CallAsked { nobody_waits, ..chat() }, home());
        assert_eq!((answered.served.offer.clone(), answered.served.passed_over.clone()), (offer_of("filler-b"), vec![passed("filler-a", Unable::Unpaid)]));
    }
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 2));
}

fn fails_once_then_serves(n: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    if n == 0 { fails_with(FailureClass::ServerError) } else { served_text(ANSWER_WORDS) }
}

// The old rule of `models/cooldown/offer_core.rs` (`try_probe`, `PROBE_HOLD_MAX_SECS`): after a health rest ONE
// probe goes; while it is out the offer rests for every other call, and a probe nobody came back for frees the
// offer after `model.health.probe_hold_longest_secs`.
#[test]
fn after_a_health_rest_one_probe_is_out_and_the_offer_rests_for_every_other_call_until_the_probe_is_back_or_held_past_the_keys_longest_hold() {
    use pack_model_routing::forms::{Named, RowsChanged};
    let mut vault = vault_with(&[offered("filler-a", fails_once_then_serves), offered("filler-b", serves)]);
    let first: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(first.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::ServerError))]);
    // Past the health rest. A first prober's mark goes out (the act an attempt makes before it asks its filler),
    // and that prober does not come back.
    assert!(vault.tick_after(10_000).refused.is_empty());
    // An attempt that is refused before it would ask its filler (a kind of call the offer does not serve) marks no
    // probe: the mark below still finds the probe free.
    let not_bound = refused(vault.owner_answer(verbs::ATTEMPT_FREE, &AttemptAsked { offer: offer_of("filler-a"), kind: CallKind::Embed, call: chat() }, home()));
    assert_eq!(not_bound.word, words::OFFER_NOT_BOUND, "{not_bound}");
    let marked: RowsChanged = vault.owner(verbs::PROBE_OUT, &Named { name: offer_of("filler-a") }, home());
    assert_eq!(marked.put, 1);
    let refusal = refused(vault.owner_answer(verbs::PROBE_OUT, &Named { name: offer_of("filler-a") }, home()));
    assert_eq!(refusal.word, words::OFFER_COOLING, "a second probe is refused: {refusal}");
    let mut again = chat();
    again.params.insert("temperature".to_string(), "0".to_string());
    let second: CallAnswered = vault.owner(verbs::GENERATE, &again, home());
    assert!(matches!(second.served.passed_over.as_slice(), [PassedOver { why: Unable::Cooling { why: CooldownWhy::Unhealthy, .. }, .. }]), "{:?}", second.served.passed_over);
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "no second request reached the recovering offer while its probe is out");
    // Past the key's longest hold (1800 s by default) the offer takes one probe again: this call's attempt.
    assert!(vault.tick_after(1_801_000).refused.is_empty());
    again.params.insert("temperature".to_string(), "1".to_string());
    let third: CallAnswered = vault.owner(verbs::GENERATE, &again, home());
    assert_eq!((third.served.offer.clone(), third.served.passed_over.len()), (offer_of("filler-a"), 0));
    let rests: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    assert_eq!(rests.iter().map(|rest| (rest.answers, rest.probe_since)).collect::<Vec<_>>(), vec![(1, None)], "the probe is back and its answer is counted: {rests:?}");
}

fn more_parts_than_the_bound(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    let part = pack_model_routing::forms::Part::Score { index: 0, score: 0.0 };
    SlotAnswer::Served { parts: vec![part; pack_model_routing::forms::bounds::PARTS + 1], terminal: pack_model_routing::forms::Terminal { finish: pack_model_routing::forms::Finish::Stop, usage: None, model_answered: None } }
}

// A served answer this pack cannot take left as a request all the same: its end is not known.
#[test]
fn a_served_answer_over_the_bound_ends_the_call_as_not_confirmed_with_the_quote_counted_and_nothing_is_sent_to_the_next_offer() {
    let mut vault = vault_with(&[Offered { paid: PaidBy::Use, ..offered("filler-a", more_parts_than_the_bound) }, offered("filler-b", serves)]);
    let line = open_a_line(&mut vault);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, words::NOT_CONFIRMED, "{refusal}");
    let (held, spent) = held_and_spent(&mut vault, line);
    assert!(held + spent > 0, "the quote of the request that left is counted on the line");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 0), "nothing was sent to the next offer");
}
