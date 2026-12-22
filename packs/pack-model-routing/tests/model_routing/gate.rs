//! One test per sentence of the pack's gate that the core can carry, named as the sentence. A sentence the core
//! cannot carry yet has no test here: the pack's notes name the need.

use super::fillers::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_gate::core_body::part_b::line::LineSeen;
use core_gate::core_body::part_a::setting::SET;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_setting::SettingPlace;
use pack_model_routing::forms::{AttemptAsked, Bind, CallAnswered, CallKind, Cooldown, CooldownWhy, FailureClass, OffersAsked, OffersShown, PaidBy, PassedOver, SlotAnswer, Unable};
use pack_model_routing::{keys, kinds, verbs, words};
use proofs_host::{Vault, refused};

// The doors of an offer's rest (its rows, its clears, its recovery, its probe) are in the module below.
mod cooldown_doors;

const HOUR_MS: u64 = 3_600_000;

fn passed(pack: &str, why: Unable) -> PassedOver {
    PassedOver { offer: offer_of(pack), why }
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

fn route_refused(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    fails_with(FailureClass::RouteRefused)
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

fn window_spent(_: u64, at: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    SlotAnswer::Failed(pack_model_routing::forms::Failure { resets_at: vec![at.0 / 1000 + 5 * 3600], spent: Some(pack_model_routing::forms::SpentKind::Window), ..pack_model_routing::forms::Failure::of(FailureClass::QuotaSpent) })
}

fn credit_spent(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    SlotAnswer::Failed(pack_model_routing::forms::Failure { spent: Some(pack_model_routing::forms::SpentKind::Credit), ..pack_model_routing::forms::Failure::of(FailureClass::QuotaSpent) })
}

/// A facet of the world `home()`: a place inside it.
fn a_facet_of_home() -> core_pack_api::rows::scope::Place {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    core_pack_api::rows::scope::Place { facet: core_pack_api::rows::scope::Axis::One(Id::of(Purpose::new("model-routing.tests"), &[b"a-facet"])), ..home() }
}

fn incomplete(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    let SlotAnswer::Served { parts, mut terminal } = served_text(ANSWER_WORDS) else { unreachable!() };
    terminal.finish = pack_model_routing::forms::Finish::Incomplete;
    SlotAnswer::Served { parts, terminal }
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
