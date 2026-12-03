//! One test per sentence of the pack's gate that the core can carry, named as the sentence. A sentence the core
//! cannot carry yet has no test here: the pack's notes name the need.

use super::fillers::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_gate::core_body::part_b::line::LineSeen;
use core_gate::core_body::part_a::setting::SET;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::ActInput;
use core_setting::SettingPlace;
use pack_model_routing::forms::{AttemptAsked, Bind, CallAnswered, CallAsked, CallKind, Cooldown, CooldownWhy, FailureClass, Here, Locality, OffersAsked, OffersShown, PaidBy, PassedOver, SlotAnswer, Unable};
use pack_model_routing::{keys, kinds, verbs, words};
use proofs_host::{Vault, refused};

// The doors of an offer's rest (its rows, its clears, its recovery, its probe) are in the module below.
mod cooldown_doors;

const HOUR_MS: u64 = 3_600_000;

fn passed(pack: &str, why: Unable) -> PassedOver {
    PassedOver { offer: offer_of(pack), why }
}

// Sentence 1. The receipt ends in the pack's word `model.served`; the names (the offer served, the model, the one
// passed over) are in the answer: a receipt carries a word and no record of a pack's (the rest of need G114).
#[test]
fn a_member_calls_generate_for_a_role_bound_to_two_offers_of_two_fillers_the_first_answers_rate_limited_with_a_reset_the_second_serves_and_the_answer_names_the_offer_served_and_the_one_passed_over() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let done = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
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
    // The stored receipts: each attempt is an act of its own under the walk's, with a receipt of its own. NO receipt
    // names an offer, the one served or the one passed over: a receipt carries a word and no record of a pack's, and
    // the names are in the answer (the rest of need G114).
    let receipts: Vec<core_gate::types::Receipt> = rows_in_form(&mut vault, &Name::new("gate.receipt"));
    let attempts: Vec<_> = receipts.iter().filter(|stored| stored.verb == verbs::ATTEMPT_FREE && stored.end == core_gate::types::ReceiptEnd::Applied).collect();
    assert_eq!(attempts.len(), 2, "one receipt for each attempt: {receipts:?}");
    assert!(attempts.iter().all(|stored| stored.outer == Some(receipt.call) && stored.word.is_none()), "each attempt's receipt names the walk as its outer act and ends in no word: {attempts:?}");
}

// Sentence 2. The rest is the provider's own reset (one hour), not the default first rest (ten minutes): the stored
// row says so, a call between the two is still skipped, and one just past the reset is tried. The report's job is
// counted by its receipts.
#[test]
fn after_that_call_a_cooldown_row_exists_and_after_a_close_and_a_reopen_the_next_call_skips_the_cooling_offer_and_at_a_tick_past_the_reset_it_is_tried_again_and_the_here_report_has_run() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let asked_at_ms = vault.now();
    let _: CallAnswered = vault.done_by(Some(member.key.clone()), verbs::GENERATE, &chat(), home());
    let rests: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    assert_eq!(rests.len(), 1, "one offer rests: {rests:?}");
    assert_eq!((rests[0].offer.clone(), rests[0].why), (offer_of("filler-a"), CooldownWhy::RateWindow));
    // The STORED reset is the provider's: the whole second one hour after the request, far past the default rest.
    let reset = rests[0].until.0;
    assert_eq!(reset, (asked_at_ms / 1000 + 3600) * 1000, "the row rests until the reset the provider named");
    assert!(reset > asked_at_ms + 2 * 600_000, "the provider's reset is past the default first rest of 600 s");
    // The vault was closed and opened again by the scan. The next call skips the offer that rests.
    let asking = |temperature: &str| {
        let mut call = chat();
        call.params.insert("temperature".to_string(), temperature.to_string());
        call
    };
    let second: CallAnswered = vault.done_by(Some(member.key.clone()), verbs::GENERATE, &asking("0"), home());
    assert!(matches!(second.served.passed_over.as_slice(), [PassedOver { why: Unable::Cooling { why: CooldownWhy::RateWindow, .. }, .. }]), "{:?}", second.served.passed_over);
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 2), "the resting offer was not asked");
    // Past the default rest and before the provider's reset: still skipped.
    assert!(vault.tick_after(700_000).refused.is_empty());
    assert!(vault.now() > asked_at_ms + 600_000 && vault.now() < reset);
    let between: CallAnswered = vault.done_by(Some(member.key.clone()), verbs::GENERATE, &asking("1"), home());
    assert!(matches!(between.served.passed_over.as_slice(), [PassedOver { why: Unable::Cooling { until, .. }, .. }] if until.0 == reset), "{:?}", between.served.passed_over);
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "not asked between the default rest and the reset");
    // Just past the reset it is tried again.
    let to_the_reset = reset - vault.now();
    assert!(vault.tick_after(to_the_reset + 1_000).refused.is_empty());
    let third: CallAnswered = vault.done_by(Some(member.key), verbs::GENERATE, &asking("2"), home());
    assert_eq!(third.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::RateLimited))]);
    assert_eq!(requests_at(&mut vault, "filler-a"), 2, "the offer was tried again just after its reset");
    // The job that asks each filler what it serves here: a firing is an applied receipt of the pack's own act under
    // its own Grant. One a day, and no ask.
    let firings = |vault: &mut Vault| rows_in_form::<core_gate::types::Receipt>(vault, &Name::new("gate.receipt")).into_iter().filter(|receipt| receipt.verb == verbs::HERE_REPORT && receipt.end == core_gate::types::ReceiptEnd::Applied && !receipt.under.is_empty()).count();
    let before = firings(&mut vault);
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    assert_eq!(firings(&mut vault), before + 1, "one firing of the report in one day");
    assert!(vault.open_asks().is_empty(), "the job asked nobody");
    let here: Vec<Here> = rows_in_form(&mut vault, &kinds::HERE);
    let fillers: Vec<&str> = here.iter().map(|row| row.filler.as_str()).collect();
    assert_eq!(fillers, vec!["filler-a", "filler-b"], "one row for each filler a provider names");
    assert!(here.iter().all(|row| row.models.len() == 1 && row.models[0].ready));
}

// Sentence 4, its first half and the read.
#[test]
fn an_attempt_at_an_offer_outside_the_callers_binding_is_refused_and_model_offers_shows_the_caller_why_an_offer_cannot_serve() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", serves), offered("filler-c", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    // The role `chat` is bound to all three by the season; the Setting binds it to two of them.
    let roles = Value::Map([("chat".to_string(), Value::List(vec![Value::Text(offer_of("filler-a")), Value::Text(offer_of("filler-b"))]))].into());
    proofs_host::done(vault.set(None, keys::ROLES, roles), &Name::new("setting.set"));
    let outside = AttemptAsked { offer: offer_of("filler-c"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
    let refusal = refused(vault.call_as(&member.key, verbs::ATTEMPT_FREE, &outside, home()));
    assert_eq!(refusal.word, words::OFFER_NOT_BOUND, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-c"), 0, "no request reached the filler of the offer outside the binding");
    // After one call the first offer rests: the read says so, to this caller, for this role.
    let _: CallAnswered = vault.done_by(Some(member.key), verbs::GENERATE, &chat(), home());
    let shown: OffersShown = vault.done_by(Some(member.key), verbs::OFFERS, &OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate }, home());
    assert_eq!(shown.able.iter().map(|able| able.offer.clone()).collect::<Vec<_>>(), vec![offer_of("filler-b")]);
    assert!(matches!(shown.unable.as_slice(), [PassedOver { offer, why: Unable::Cooling { .. } }] if offer == &offer_of("filler-a")), "{:?}", shown.unable);
}

// Sentence 5, its last part.
#[test]
fn an_offer_paid_by_use_is_refused_on_model_attempt_free_and_no_request_leaves() {
    let mut vault = vault_with(&[Offered { paid: PaidBy::Use, ..offered("filler-a", serves) }]);
    let member = vault.let_in("member-a", Some(home()));
    let asked = AttemptAsked { offer: offer_of("filler-a"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
    let refusal = refused(vault.call_as(&member.key, verbs::ATTEMPT_FREE, &asked, home()));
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

// Sentence 6, on offers that are not paid by use. Its part on the paid verb is NOT PASSED: the paid path is closed.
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
    let mut call = CallAsked { schema: Some("{\"type\": \"object\", \"required\": [\"title\"], \"properties\": {\"title\": {\"type\": \"string\"}}}".to_string()), ..chat() };
    // A parameter the caller keeps for a model that is no third party's.
    call.params.insert("top_k".to_string(), "5".to_string());
    call.params.insert(pack_model_routing::forms::OWN_SERVER_ONLY_PARAM.to_string(), "[\"top_k\"]".to_string());
    call
}

/// A vault whose one offer is on this machine (its provider's row has no host), after its filler's report.
fn one_offer_on_this_machine(script: Script) -> Vault {
    let mut vault = vault_with(&[Offered { on_this_machine: true, ..offered("filler-a", script) }]);
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    vault
}

fn nested_kind_outside_its_enum(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    served_text(r#"{"title": "a title", "item": {"kind": "c"}}"#)
}

// Sentence 7, its re-ask half is NOT PASSED (need G35): no route of a fill is attested, so NO offer is "on this
// machine" for the two privileges. What holds through the door: a reply that does not fit is asked of nobody again,
// whatever the provider's row says of where it runs; the parameter kept for an own server reaches no filler; a
// reply is held to its schema at every depth; a schema with a keyword that is not checked is refused before a send.
#[test]
fn while_no_route_is_attested_a_reply_that_does_not_fit_its_schema_is_not_asked_again_and_no_own_server_only_parameter_reaches_a_filler_and_a_nested_misfit_is_refused_and_an_unchecked_keyword_is_refused_before_any_request() {
    // A provider's row with no host, after its filler's report: one request, the kept parameter stripped, no second one.
    let mut vault = one_offer_on_this_machine(fits_its_schema_at_the_third_asking);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &asks_a_title(), home()));
    assert_eq!(refusal.word, words::SCHEMA_NOT_MET, "{refusal}");
    assert_eq!(asked_at(&mut vault, "filler-a"), vec![(true, Vec::new())], "one request, the kept parameter stripped, and no second one");
    // A provider with a host whose row says "the owner's own server": the same.
    let mut vault = vault_with(&[Offered { locality: Locality::OwnServer, ..offered("filler-a", fits_its_schema_at_the_third_asking) }]);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &asks_a_title(), home()));
    assert_eq!(refusal.word, words::SCHEMA_NOT_MET, "{refusal}");
    assert_eq!(asked_at(&mut vault, "filler-a"), vec![(true, Vec::new())]);
    // A nested value outside its enum does not fit: the call is not served.
    let nested = r#"{"type": "object", "required": ["item"], "properties": {"item": {"type": "object", "required": ["kind"], "properties": {"kind": {"enum": ["a", "b"]}}}}}"#;
    let mut vault = vault_with(&[offered("filler-a", nested_kind_outside_its_enum)]);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &CallAsked { schema: Some(nested.to_string()), ..chat() }, home()));
    assert_eq!(refusal.word, words::SCHEMA_NOT_MET, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 1);
    // A schema that does not read, and one with a keyword no reply is held to, are refused before any request.
    for schema in ["not json", r#"{"type": "object", "properties": {"title": {"type": "string", "minLength": 3}}}"#] {
        let refusal = refused(vault.owner_answer(verbs::GENERATE, &CallAsked { schema: Some(schema.to_string()), ..chat() }, home()));
        assert_eq!(refusal.word, FailureClass::InvalidRequest.word(), "{refusal}");
    }
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "no request for a schema with a fault");
    // `model.schema.attempts` at 0: a call with a schema is asked of no offer.
    proofs_host::done(vault.set(None, keys::SCHEMA_ATTEMPTS, Value::Int(0)), &Name::new("setting.set"));
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &asks_a_title(), home()));
    assert_eq!(refusal.word, words::SCHEMA_NOT_MET, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "no request at zero attempts");
}

// Sentence 8. The call's words come from its input, not from a row; the scan is of every stored row of the vault.
// The erase half (need G115): the call on the record read the offer's row it was served from, so the erase of that
// row takes what the Gate kept of the call's answer.
#[test]
fn no_row_of_this_pack_holds_a_part_of_the_request_or_of_the_answer_and_a_call_of_model_generate_unkept_leaves_no_kept_answer_and_the_erase_of_the_offers_row_takes_the_gates_kept_answers_of_the_kept_twin() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    // The filler's report: it says of its own entry that the Gate keeps no answer of it.
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    // Off the record: the words are answered and are in no stored row of the vault, the Gate's kept answers too.
    let answered: CallAnswered = vault.owner(verbs::GENERATE_UNKEPT, &chat(), home());
    assert!(format!("{:?}", answered.parts).contains(ANSWER_WORDS), "the caller was answered the words");
    assert_eq!(vault.tables_holding(ANSWER_WORDS.as_bytes()), Vec::<String>::new(), "no row holds the answer of a call off the record");
    vault.reopen();
    // On the record: the Gate keeps the answer for a repeat of the call, and no row of this pack holds a part of it.
    let _: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    let holding = vault.tables_holding(ANSWER_WORDS.as_bytes());
    // What the kept twin leaves: the Gate's kept answer of the call and of its attempt, in the Gate's own tables.
    assert!(!holding.is_empty() && holding.iter().all(|table| table.starts_with("gate.")), "the kept twin's words are in the Gate's kept answers and nowhere else: {holding:?}");
    let request = vault.tables_holding(REQUEST_WORDS.as_bytes());
    assert!(request.iter().all(|table| !table.starts_with("model.")), "a row of this pack holds the request: {request:?}");
    // The erase of a row the call was served from (the offer's row), with the core's own verb and the Owner's confirm.
    let (offer_row, _) = vault.stored_rows().into_iter().find(|(key, _)| key.table == kinds::OFFER).expect("the offer's row");
    vault.reopen();
    vault.erase(&offer_row, home());
    assert!(!vault.stored_rows().iter().any(|(key, _)| key == &offer_row), "the row is erased");
    let after = vault.tables_holding(ANSWER_WORDS.as_bytes());
    assert!(after.iter().all(|table| table.starts_with("gate.")), "a row of this pack holds the answer after the erase: {after:?}");
    // The sentence in full: the erase's sweep takes the Gate's kept answers of the call that read the erased row
    // and of its attempt.
    assert_eq!(after, Vec::<String>::new(), "what the erase leaves of the kept twin: no row holds the answer, the Gate's kept answers too (before it: {holding:?})");
    let request = vault.tables_holding(REQUEST_WORDS.as_bytes());
    assert!(request.iter().all(|table| !table.starts_with("model.")), "a row of this pack holds the request after the erase: {request:?}");
}

// Sentence 4: a person's own list of models narrows that person's binding, and nobody else's. The person with the
// list is a MEMBER: the Owner gives her the two setting powers (the real give), and her own device signs her set of
// her own list at her own place. Another member, and the Owner, are bound to both offers and shown nothing of it.
#[test]
fn a_member_whose_own_list_holds_one_model_is_refused_an_attempt_at_an_offer_outside_it_and_model_offers_shows_her_why_and_another_member_and_the_owner_are_bound_to_both_offers() {
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    let (member, other) = (vault.let_in("member-a", Some(home())), vault.let_in("member-b", Some(home())));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[SET, proofs_host::setting_key_power(&keys::AGENT_MODELS).expect("a key's power")], core_grant::Reach::Vault);
    vault.never_ask_for_reversible_work();
    let signed = vault.set_signed_at(Some(member.key.clone()), keys::AGENT_MODELS, SettingPlace::Person(member.person.0), Value::List(vec![Value::Text("family/filler-b".to_string())]));
    assert!(matches!(signed, core_gate::types::CallAnswer::Done { .. }), "her own device signed the set of her own list: {signed:?}");
    let outside = AttemptAsked { offer: offer_of("filler-a"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
    let refusal = refused(vault.call_as(&member.key, verbs::ATTEMPT_FREE, &outside, home()));
    assert_eq!(refusal.word, words::OFFER_NOT_BOUND, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 0, "the refused attempt handed the filler no request");
    let asked = OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate };
    let hers: OffersShown = vault.done_by(Some(member.key.clone()), verbs::OFFERS, &asked, home());
    assert_eq!(hers.unable, vec![passed("filler-a", Unable::OutsideCallersModels)], "she is shown why the offer cannot serve her");
    assert_eq!(hers.able.len(), 1);
    let served: CallAnswered = vault.done_by(Some(member.key), verbs::GENERATE, &chat(), home());
    assert_eq!(served.served.offer, offer_of("filler-b"), "her walk is served by the one model of her list");
    // Nobody else's binding is narrowed, and nobody else is shown anything of her list.
    let theirs: OffersShown = vault.done_by(Some(other.key.clone()), verbs::OFFERS, &asked, home());
    assert_eq!((theirs.able.len(), theirs.unable.len()), (2, 0), "{theirs:?}");
    let owners: OffersShown = vault.owner(verbs::OFFERS, &asked, home());
    assert_eq!((owners.able.len(), owners.unable.len()), (2, 0), "{owners:?}");
    let served: CallAnswered = vault.done_by(Some(other.key), verbs::GENERATE, &chat(), home());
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

// Sentence 5 is NOT PASSED: a paid request cannot be sent and answered inside its act yet. What holds today: the
// paid attempt verbs refuse with one word before anything is sent, the Gate gives the refused act's hold back, and a
// walk passes an offer paid by use over and says why.
#[test]
fn model_attempt_paid_and_its_unkept_twin_refuse_with_model_paid_not_carried_and_nothing_is_held_or_settled_on_the_payers_line_and_a_walk_passes_the_paid_offer_over_and_model_offers_says_why() {
    let mut vault = vault_with(&[Offered { paid: PaidBy::Use, ..offered("filler-a", serves) }, offered("filler-b", serves)]);
    let line = open_a_line(&mut vault);
    let asked = AttemptAsked { offer: offer_of("filler-a"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
    for verb in [verbs::ATTEMPT_PAID, verbs::ATTEMPT_PAID_UNKEPT] {
        let frame = ActInput { amount: Some(1_000_000), args: postcard::to_allocvec(&asked).expect("plain data"), ..ActInput::default() };
        let refusal = refused(vault.call(None, verb, frame, home()));
        assert_eq!(refusal.word, words::PAID_NOT_CARRIED, "{refusal}");
        assert_eq!(held_and_spent(&mut vault, line), (0, 0), "the hold of the refused act was given back: nothing is held and nothing is settled");
    }
    let shown: OffersShown = vault.owner(verbs::OFFERS, &OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate }, home());
    assert_eq!(shown.unable, vec![passed("filler-a", Unable::PaidNotCarried)], "the read says why the paid offer cannot serve");
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!((answered.served.offer.clone(), answered.served.passed_over.clone(), answered.served.cost), (offer_of("filler-b"), vec![passed("filler-a", Unable::PaidNotCarried)], None));
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 1), "no request reached the paid offer's filler");
    assert_eq!(held_and_spent(&mut vault, line), (0, 0), "a walk holds nothing on the line");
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

fn window_spent(_: u64, at: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    SlotAnswer::Failed(pack_model_routing::forms::Failure { resets_at: vec![at.0 / 1000 + 5 * 3600], spent: Some(pack_model_routing::forms::SpentKind::Window), ..pack_model_routing::forms::Failure::of(FailureClass::QuotaSpent) })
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

// An attempt that waited on its filler's held entry (`PortAnswer::Held`) runs again and finds that same entry done:
// one request reached the filler, and its answer is read. The filler declares its entry a one-way send, so the Gate
// holds it for an ask every time.
#[test]
fn a_members_attempt_that_waited_on_its_fillers_held_entry_runs_again_after_the_go_and_one_request_reached_the_filler_and_its_answer_is_read() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), Offered { asks_first: true, ..offered("filler-b", serves) }]);
    let member = vault.let_in("member-a", Some(home()));
    let asked = AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
    let held = vault.call_as(&member.key, verbs::ATTEMPT_FREE, &asked, home());
    let core_gate::types::CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the attempt waits on its filler's held entry: {held:?}") };
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "nothing reached the filler before the go");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == core_gate::types::ReceiptEnd::Applied).count(), 1, "the attempt that waited read its filler's answer and is done: {receipts:?}");
    assert!(vault.open_asks().is_empty(), "no second entry asks anybody");
    assert_eq!(requests_at(&mut vault, "filler-b"), 1, "ONE request reached the filler");
}

// A fill that is held is bound to its offer's row as the attempt read it: the offer erased, or changed, while the
// fill is held ends it refused, and the Owner's yes sends nothing under the old request.
#[test]
fn the_offer_erased_or_changed_while_its_fill_is_held_ends_the_fill_refused_and_the_owners_yes_sends_no_request() {
    use pack_model_routing::forms::{Offer, RowsChanged};
    let held_attempt = |vault: &mut Vault| {
        let member = vault.let_in("member-a", Some(home()));
        let asked = AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
        let held = vault.call_as(&member.key, verbs::ATTEMPT_FREE, &asked, home());
        assert!(matches!(held, core_gate::types::CallAnswer::Held { .. }), "the attempt waits on its filler's held entry: {held:?}");
    };
    // Erased, with the core's own verb and the Owner's confirm.
    let mut vault = vault_with(&[Offered { asks_first: true, ..offered("filler-b", serves) }]);
    held_attempt(&mut vault);
    let (offer_row, _) = vault.stored_rows().into_iter().find(|(key, _)| key.table == kinds::OFFER).expect("the offer's row");
    vault.reopen();
    vault.erase_confirmed(&offer_row, home());
    // The erase is taken on: the held fill is dropped with it, and the attempt that waited runs again and ends refused.
    let (_, at_the_erase) = vault.ticks_and_refusals(8);
    // It reads from the core that the Gate dropped its fill before the filler's entry ran (`CoreCalls::fill_outcome`
    // hands the drop's refusal): nothing left, so the word is the one a changed offer gets too, and never the one
    // that says a request may have left.
    assert!(at_the_erase.iter().any(|refusal| refusal.word == words::OFFER_CHANGED), "the attempt that waited ends refused: {at_the_erase:?}");
    assert!(at_the_erase.iter().all(|refusal| refusal.word != words::NOT_CONFIRMED), "a dropped fill is not told as one that may have left: {at_the_erase:?}");
    let _ = vault.confirm_every_open_ask();
    assert!(vault.tick_after(HOUR_MS).refused.is_empty());
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "no request under the erased offer");
    // Erased AFTER its provider's row was erased too, so that no row names a filler any more: the drop is still read
    // by its word, and it is the same word.
    let mut vault = vault_with(&[Offered { asks_first: true, ..offered("filler-b", serves) }]);
    held_attempt(&mut vault);
    for table in [kinds::PROVIDER, kinds::OFFER] {
        let (row, _) = vault.stored_rows().into_iter().find(|(key, _)| key.table == table).expect("the row");
        vault.reopen();
        vault.erase_confirmed(&row, home());
    }
    let (_, at_the_erase) = vault.ticks_and_refusals(8);
    assert!(at_the_erase.iter().any(|refusal| refusal.word == words::OFFER_CHANGED) && at_the_erase.iter().all(|refusal| refusal.word != words::NOT_CONFIRMED), "the attempt that waited ends with the word of a dropped fill: {at_the_erase:?}");
    let _ = vault.confirm_every_open_ask();
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "no request under the erased offer and provider");
    // Changed, with the pack's own verb.
    let mut vault = vault_with(&[Offered { asks_first: true, ..offered("filler-b", serves) }]);
    held_attempt(&mut vault);
    let changed = Offer { name: offer_of("filler-b"), model: "family/filler-b".to_string(), provider: "filler-b".to_string(), wire_model: model_of("filler-b"), kinds: vec![CallKind::Generate, CallKind::Embed], paid: PaidBy::Free };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &changed, home());
    assert_eq!(put.put, 1);
    let _ = vault.confirm_every_open_ask();
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "no request under the offer as it was before the change");
}

// Sentence 8, the half on calls off the record: FAIL CLOSED. The verbs off the record hand a request only to a
// filler that said of its own entry that the Gate keeps no answer of it; a filler whose answer is kept is not called.
#[test]
fn a_call_off_the_record_is_not_handed_to_a_filler_whose_answer_is_kept_and_goes_on_to_one_that_keeps_none_and_no_row_holds_its_words() {
    let kept = || Offered { keeps_answer: true, ..offered("filler-a", serves) };
    let mut vault = vault_with(&[kept(), offered("filler-b", serves)]);
    // Before any report no filler has said so: nothing is handed to either.
    let refusal = refused(vault.owner_answer(verbs::GENERATE_UNKEPT, &chat(), home()));
    assert_eq!(refusal.word, words::NO_OFFER, "{refusal}");
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    let answered: CallAnswered = vault.owner(verbs::GENERATE_UNKEPT, &chat(), home());
    assert_eq!((answered.served.offer.clone(), answered.served.passed_over.clone()), (offer_of("filler-b"), vec![passed("filler-a", Unable::AnswerKept)]));
    assert_eq!(vault.tables_holding(ANSWER_WORDS.as_bytes()), Vec::<String>::new(), "no row holds the answer of the call off the record");
    vault.reopen();
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 1), "the filler that keeps its answer was not called");
    // A direct attempt off the record at the filler that keeps its answer is refused by name.
    let asked = AttemptAsked { offer: offer_of("filler-a"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
    let refusal = refused(vault.owner_answer(verbs::ATTEMPT_FREE_UNKEPT, &asked, home()));
    assert_eq!(refusal.word, words::ANSWER_KEPT, "{refusal}");
    // On the record the same filler serves.
    let on_record: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(on_record.served.offer, offer_of("filler-a"));
}

// A refusal of a filler with a word of its own proves nothing of its request: the call ends as not confirmed and
// nothing goes to the next offer. (The filler here refuses a request whose limits are not its model's.)
#[test]
fn a_fillers_refusal_with_a_word_of_its_own_ends_the_call_as_not_confirmed_and_nothing_goes_to_the_next_offer() {
    use pack_model_routing::forms::{Model, Prices, RowsChanged};
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    let other_limits = Model { id: "family/filler-a".to_string(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 5, max_output_tokens: 5, prices: Prices::default(), descriptions: ["a model".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    let put: RowsChanged = vault.owner(verbs::MODEL_PUT, &other_limits, home());
    assert_eq!(put.put, 1);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, words::NOT_CONFIRMED, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "nothing went to the next offer");
}

// A PIN OF TODAY, which request MR-7 (typed provenance of a refused fill) turns round. A refusal's bare word is no
// proof of where it was said: the Gate hands a filler's own refusal on as it is, so a filler's BODY that answers a
// word of the hub's door-only list (`forms::FILL_REFUSED_BEFORE_ITS_ENTRY`) is read as "nothing was handed to the
// filler" and the walk hands on to the next offer, although the entry ran. No money moves twice by it: the paid path
// refuses before anything is sent.
#[test]
fn today_a_fillers_body_that_answers_a_word_of_the_gates_door_list_is_read_as_not_sent_and_the_walk_hands_on_to_the_next_offer() {
    let mut vault = vault_with(&[Offered { refuses_with: Some("pack.route_halted"), ..offered("filler-a", serves) }, offered("filler-b", serves)]);
    let served: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(served.served.offer, offer_of("filler-b"), "the walk handed on: {served:?}");
    assert_eq!(served.served.passed_over, vec![PassedOver { offer: offer_of("filler-a"), why: Unable::Failed(FailureClass::NotSent) }], "the entry that ran is named as not sent: what MR-7 turns round");
    assert_eq!(requests_at(&mut vault, "filler-b"), 1);
}

fn down_at_first_and_again_after_two_hundred_seconds(_: u64, at: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    if at.0 < 10_000 || at.0 >= 200_000 { fails_with(FailureClass::ServerError) } else { served_text(ANSWER_WORDS) }
}

fn fails_once_then_serves(n: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    if n == 0 { fails_with(FailureClass::ServerError) } else { served_text(ANSWER_WORDS) }
}

/// A provider that is down for the vault's first ten seconds, at whatever place it is asked.
fn down_for_the_first_ten_seconds(_: u64, at: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    if at.0 < 10_000 { fails_with(FailureClass::ServerError) } else { served_text(ANSWER_WORDS) }
}

/// A facet of the world `home()`: a place inside it.
fn a_facet_of_home() -> core_pack_api::rows::scope::Place {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    core_pack_api::rows::scope::Place { facet: core_pack_api::rows::scope::Axis::One(Id::of(Purpose::new("model-routing.tests"), &[b"a-facet"])), ..home() }
}

// The one deadline of a call binds every attempt, a direct one too (old `models/ladder/sends.rs`): no request is
// started past it. A call ALREADY past its deadline at its first run ends as a timeout, and that word is true: the
// walk tests it against the moment of its bind, which a run again is handed as its first run had it, and an attempt
// only after the core said that no fill of its act stands: this end is never the end of a run that waited on a fill.
#[test]
fn an_attempt_and_a_generate_already_past_the_calls_deadline_at_their_first_run_start_no_request_and_end_as_a_timeout() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let past = CallAsked { deadline: Some(core_pack_api::rows::scope::Moment(vault.now())), ..chat() };
    let refusal = refused(vault.owner_answer(verbs::ATTEMPT_FREE, &AttemptAsked { offer: offer_of("filler-a"), kind: CallKind::Generate, call: past.clone(), ends_when_held: false }, home()));
    assert_eq!(refusal.word, FailureClass::Timeout.word(), "the attempt: {refusal}");
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &past, home()));
    assert_eq!(refusal.word, FailureClass::Timeout.word(), "the walk: {refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 0, "no fill was started");
}

// A report of a filler that no provider's row names any more is withdrawn at the next report (old
// `models/discovered.rs`): what a machine serves is what its fillers say now.
#[test]
fn the_here_report_withdraws_the_row_of_a_filler_that_no_providers_row_names_any_more() {
    use pack_model_routing::forms::{Named, RowsChanged};
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    let reported = |vault: &mut Vault| rows_in_form::<Here>(vault, &kinds::HERE).into_iter().map(|row| row.filler.as_str().to_string()).collect::<Vec<_>>();
    assert_eq!(reported(&mut vault), vec!["filler-a", "filler-b"]);
    let removed: RowsChanged = vault.owner(verbs::PROVIDER_REMOVE, &Named { name: "filler-b".to_string() }, home());
    assert_eq!(removed.removed, 1);
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    assert_eq!(reported(&mut vault), vec!["filler-a"], "the report of the filler no provider names is gone");
}

// The bound of a report is on its ASKS alone: a filler that a provider's row still names, past the first names the
// report asks, is not asked at this report, and its earlier row is NOT withdrawn as a filler nobody names.
#[test]
fn the_here_report_keeps_the_row_of_a_filler_a_providers_row_still_names_past_the_bound_on_its_asks() {
    use pack_model_routing::forms::{CacheWindows, Provider, RowsChanged, bounds};
    let mut vault = vault_with(&[offered("filler-z", serves)]);
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    let reported = |vault: &mut Vault| rows_in_form::<Here>(vault, &kinds::HERE).into_iter().map(|row| row.filler.as_str().to_string()).collect::<Vec<_>>();
    assert_eq!(reported(&mut vault), vec!["filler-z"]);
    // As many fillers as the bound, each named by a provider's row and sorted before `filler-z`; none is installed.
    for n in 0..bounds::LIST_ENTRIES {
        let name = format!("early-{n:02}");
        let provider = Provider { name: name.clone(), filler: Name::parse(&name).expect("a name"), locality: Locality::ThirdParty, host: Some("early.example.com".to_string()), base_path: "/v1".to_string(), login: None, codecs: std::collections::BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]), requests_a_minute: 0, cache: CacheWindows::default(), prepaid: false, sends_output_cap: false, max_output_tokens: 0 };
        let put: RowsChanged = vault.owner(verbs::PROVIDER_PUT, &provider, home());
        assert_eq!(put.put, 1);
    }
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    assert_eq!(reported(&mut vault), vec!["filler-z"], "a filler past the bound on the asks is still named: its report stands");
}

// The filler's answer is read in exactly its bytes, as every form of the pack is: an answer with a byte after it is
// no answer of the port's form. Its request left, so the end is not known and nothing goes to the next offer.
#[test]
fn a_fillers_answer_with_a_byte_after_its_form_ends_the_call_as_not_confirmed_and_nothing_goes_to_the_next_offer() {
    let mut vault = vault_with(&[Offered { byte_after_answer: true, ..offered("filler-a", serves) }, offered("filler-b", serves)]);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, words::NOT_CONFIRMED, "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 0));
}

fn incomplete(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    let SlotAnswer::Served { parts, mut terminal } = served_text(ANSWER_WORDS) else { unreachable!() };
    terminal.finish = pack_model_routing::forms::Finish::Incomplete;
    SlotAnswer::Served { parts, terminal }
}

// Two terminals that disagree: whether the answer is whole is not known.
#[test]
fn an_answer_whose_terminal_is_marked_incomplete_ends_the_call_as_not_confirmed_and_nothing_goes_to_the_next_offer_and_no_health_is_credited() {
    let mut vault = vault_with(&[offered("filler-a", incomplete), offered("filler-b", serves)]);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, words::NOT_CONFIRMED, "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 0), "nothing was sent to the next offer");
    let rests: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    assert!(rests.iter().all(|rest| rest.answers == 0), "no answer is counted for the offer's health: {rests:?}");
}

fn more_parts_than_the_bound(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    let part = pack_model_routing::forms::Part::Score { index: 0, score: 0.0 };
    SlotAnswer::Served { parts: vec![part; pack_model_routing::forms::bounds::PARTS + 1], terminal: pack_model_routing::forms::Terminal { finish: pack_model_routing::forms::Finish::Stop, usage: None, model_answered: None, partial: None } }
}

// A served answer this pack cannot take left as a request all the same: its end is not known.
#[test]
fn a_served_answer_over_the_bound_ends_the_call_as_not_confirmed_and_nothing_is_sent_to_the_next_offer() {
    let mut vault = vault_with(&[offered("filler-a", more_parts_than_the_bound), offered("filler-b", serves)]);
    let refusal = refused(vault.owner_answer(verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, words::NOT_CONFIRMED, "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 0), "nothing was sent to the next offer");
}

fn a_part_failed_and_the_provider_names_another_model(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    let SlotAnswer::Served { parts, mut terminal } = served_text(ANSWER_WORDS) else { unreachable!() };
    terminal.model_answered = Some("provider-alias-2".to_string());
    terminal.partial = Some(pack_model_routing::forms::Failure::of(FailureClass::RateLimited));
    SlotAnswer::Served { parts, terminal }
}

// The answer names the model the binding ADMITTED, and beside it the name the provider said answered (old
// `models/served.rs`, FIX 8314); a part of the request that failed does not fail the parts that answered (old
// `models/rerank.rs`): the call is served and says which failure the missing part had.
#[test]
fn a_served_call_names_the_model_admitted_and_beside_it_the_model_the_provider_said_answered_and_carries_the_failure_of_a_part_that_did_not_answer() {
    let mut vault = vault_with(&[offered("filler-a", a_part_failed_and_the_provider_names_another_model)]);
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!((answered.served.model.as_str(), answered.served.model_answered.as_deref()), ("family/filler-a", Some("provider-alias-2")));
    assert_eq!(answered.partial.map(|failure| failure.class), Some(FailureClass::RateLimited));
    assert!(rows_in_form::<Cooldown>(&mut vault, &kinds::COOLDOWN).is_empty(), "a part that failed starts no rest of the offer");
}

// "Ready here" is for a kind of call (old `models/discovered.rs`): a model its filler reports for Generate only is
// not ready for an Embed call, though its provider's row names a codec for it.
#[test]
fn an_offer_on_this_machine_is_not_ready_for_a_kind_of_call_its_fillers_report_does_not_list_for_the_model() {
    use pack_model_routing::forms::{CacheWindows, Model, Offer, Prices, Provider, RowsChanged};
    let mut vault = one_offer_on_this_machine(serves);
    let both = vec![CallKind::Generate, CallKind::Embed];
    let codecs = both.iter().map(|kind| (*kind, "local".to_string())).collect();
    let provider = Provider { name: "filler-a".to_string(), filler: Name::new("filler-a"), locality: Locality::ThirdParty, host: None, base_path: "/v1".to_string(), login: None, codecs, requests_a_minute: 0, cache: CacheWindows::default(), prepaid: false, sends_output_cap: false, max_output_tokens: 0 };
    let model = Model { id: "family/filler-a".to_string(), kinds: both.clone(), takes_images: false, takes_audio: false, context_tokens: MODEL_CONTEXT_TOKENS, max_output_tokens: MODEL_MAX_OUTPUT_TOKENS, prices: Prices::default(), descriptions: ["a model".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    let offer = Offer { name: offer_of("filler-a"), model: model.id.clone(), provider: "filler-a".to_string(), wire_model: model_of("filler-a"), kinds: both, paid: PaidBy::Free };
    let puts: [RowsChanged; 3] = [vault.owner(verbs::PROVIDER_PUT, &provider, home()), vault.owner(verbs::MODEL_PUT, &model, home()), vault.owner(verbs::OFFER_PUT, &offer, home())];
    assert!(puts.iter().all(|put| put.put == 1));
    let shown = |vault: &mut Vault, kind: CallKind| -> OffersShown { vault.owner(verbs::OFFERS, &OffersAsked { bind: Bind::Role("chat".to_string()), kind }, home()) };
    assert_eq!(shown(&mut vault, CallKind::Embed).unable, vec![passed("filler-a", Unable::NotReadyHere)], "the report lists the model for Generate only");
    assert_eq!(shown(&mut vault, CallKind::Generate).able.len(), 1, "and for Generate it is ready");
}

// A raw spelling of a typed control needs the ability the typed field needs (old `admit_raw_controls`): a model
// whose row lists no tool calling is not sent a raw `tools`, and the call ends as unsupported with no request; a
// reply format that asks for plain text needs nothing.
#[test]
fn a_raw_parameter_that_spells_a_typed_control_the_models_row_does_not_list_ends_the_call_as_unsupported_and_no_request_leaves() {
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    let with = |name: &str, value: &str| {
        let mut call = chat();
        call.params.insert(name.to_string(), value.to_string());
        call
    };
    for (name, value) in [("tools", "[]"), ("response_format", r#"{"type": "json_object"}"#), ("cachedContent", "\"a-cache\"")] {
        let refusal = refused(vault.owner_answer(verbs::GENERATE, &with(name, value), home()));
        assert_eq!(refusal.word, FailureClass::Unsupported.word(), "{name}: {refusal}");
    }
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 0), "no request left, to this offer or the next");
    let served: CallAnswered = vault.owner(verbs::GENERATE, &with("response_format", r#"{"type": "text"}"#), home());
    assert_eq!(served.served.offer, offer_of("filler-a"));
}

/// The catalogue's rows put again so that every provider, model and offer also serves `kind`.
pub(super) fn serve_also(vault: &mut Vault, kind: CallKind) {
    use pack_model_routing::forms::{Model, OfferRow, Provider, RowsChanged};
    for mut row in rows_in_form::<Provider>(vault, &kinds::PROVIDER) {
        row.codecs.insert(kind, "stand-in.codec".to_string());
        let _: RowsChanged = vault.owner(verbs::PROVIDER_PUT, &row, home());
    }
    for mut row in rows_in_form::<Model>(vault, &kinds::MODEL) {
        row.kinds.push(kind);
        let _: RowsChanged = vault.owner(verbs::MODEL_PUT, &row, home());
    }
    for mut row in rows_in_form::<OfferRow>(vault, &kinds::OFFER) {
        row.kinds.push(kind);
        let _: RowsChanged = vault.owner(verbs::OFFER_PUT, &row, home());
    }
}

// Sentence 8 for the heard words and the clip of a person: `model.transcribe.unkept` and `model.speak.unkept` have
// the forms of their kept twins and the rule of `model.generate.unkept`. FAIL CLOSED: before any filler has said
// that its entry keeps no answer nothing is handed to any; after the report the filler whose answer is kept is
// passed over, the one that keeps none serves by the unkept attempt verb, and no stored row holds the answer.
#[test]
fn model_transcribe_unkept_and_model_speak_unkept_are_handed_only_to_a_filler_that_keeps_no_answer_by_the_unkept_attempt_and_no_row_holds_their_answer() {
    use core_gate::types::{Receipt, ReceiptEnd};
    for (verb, kind) in [(verbs::TRANSCRIBE_UNKEPT, CallKind::Transcribe), (verbs::SPEAK_UNKEPT, CallKind::Speak)] {
        let mut vault = vault_with(&[Offered { keeps_answer: true, ..offered("filler-a", serves) }, offered("filler-b", serves)]);
        serve_also(&mut vault, kind);
        let refusal = refused(vault.owner_answer(verb.clone(), &chat(), home()));
        assert_eq!(refusal.word, words::NO_OFFER, "{verb} before any report: {refusal}");
        assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
        let answered: CallAnswered = vault.owner(verb.clone(), &chat(), home());
        assert_eq!((answered.served.offer.clone(), answered.served.passed_over.clone()), (offer_of("filler-b"), vec![passed("filler-a", Unable::AnswerKept)]), "{verb}");
        assert!(format!("{:?}", answered.parts).contains(ANSWER_WORDS), "{verb}: the caller was answered");
        assert_eq!(vault.tables_holding(ANSWER_WORDS.as_bytes()), Vec::<String>::new(), "{verb}: no row holds the answer of the call off the record");
        vault.reopen();
        assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 1), "{verb}: the filler that keeps its answer was not called");
        let receipts: Vec<Receipt> = rows_in_form(&mut vault, &Name::new("gate.receipt"));
        let applied = |name: &Name| receipts.iter().filter(|stored| stored.verb == *name && stored.end == ReceiptEnd::Applied).count();
        assert_eq!((applied(&verb), applied(&verbs::ATTEMPT_FREE_UNKEPT), applied(&verbs::ATTEMPT_FREE)), (1, 1, 0), "{verb}: its attempt is the unkept one");
    }
}

// A CALL THAT NAMES A VOICE STAYS AT THE VOICE'S OWN PROVIDER, by the walk itself, read from the binding it kept. Two
// offers of two providers are bound in order; the first answers rate limited. (1) A voice written with its provider,
// `<provider>/<voice>`, the second offer's: the first offer is not asked at all, the second serves, and its filler is
// handed the voice's own name, the provider cut off; a voice whose own name holds a `/` is handed whole. (2) A voice
// that names no provider is a voice of the provider of the role's first bound offer: that offer fails, and the walk
// does NOT hand the clause and the voice on to the other provider's offer. (3) The first offer rests now, and the
// voice is written as its provider's: the call ends `model.voice_not_served`, nothing sent elsewhere. (4) A voice
// that names no provider while the first bound offer rests and the second provider's can speak: NO request. (5) A
// voice written with a provider that is the provider of no offer of the role: NO request, at no provider.
#[test]
fn a_call_that_names_a_voice_is_not_handed_to_another_providers_offer_when_the_first_fails_or_rests_or_the_named_provider_is_none_of_the_roles_and_ends_with_the_word_that_says_so() {
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", serves)]);
    serve_also(&mut vault, CallKind::Speak);
    let speak = |voice: &str, temperature: &str| {
        let mut call = CallAsked { voice: Some(voice.to_string()), ..chat() };
        call.params.insert("temperature".to_string(), temperature.to_string());
        call
    };
    let answered: CallAnswered = vault.owner(verbs::SPEAK, &speak("filler-b/voice-one", "0"), home());
    assert_eq!(answered.served.offer, offer_of("filler-b"), "the offer of the voice's provider serves");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 1), "(1) the other provider's offer, first in the order, was not asked");
    let answered: CallAnswered = vault.owner(verbs::SPEAK, &speak("filler-b/voice/one", "0.5"), home());
    assert_eq!(answered.served.offer, offer_of("filler-b"), "a voice whose own name holds a `/` is served by its provider's offer");
    assert_eq!(voices_at(&mut vault, "filler-b"), vec![Some("voice-one".to_string()), Some("voice/one".to_string())], "(1) the filler is handed the voice's own name, the provider's cut off");
    let refusal = refused(vault.owner_answer(verbs::SPEAK, &speak("voice-one", "1"), home()));
    assert_eq!(refusal.word, words::VOICE_NOT_SERVED, "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 2), "(2) the first offer failed and the walk did not go to the other provider's: {refusal}");
    let refusal = refused(vault.owner_answer(verbs::SPEAK, &speak("filler-a/voice-one", "2"), home()));
    assert_eq!(refusal.word, words::VOICE_NOT_SERVED, "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 2), "(3) the voice's provider rests: ZERO requests at the other provider's offer");
    let refusal = refused(vault.owner_answer(verbs::SPEAK, &speak("voice-one", "3"), home()));
    assert_eq!(refusal.word, words::VOICE_NOT_SERVED, "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 2), "(4) the first bound offer rests: a voice that names no provider reaches no other provider's offer");
    let refusal = refused(vault.owner_answer(verbs::SPEAK, &speak("no-such-provider/voice-one", "4"), home()));
    assert_eq!(refusal.word, words::VOICE_NOT_SERVED, "{refusal}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 2), "(5) a provider that is none of the role's offers': nothing is sent to any provider");
}
