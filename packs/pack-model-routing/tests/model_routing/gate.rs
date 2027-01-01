//! How the real Gate applies account settings, charging and retention.
use super::fillers::*;
use core_gate::core_body::part_a::setting::SET;
use core_gate::core_body::part_b::line::LineSeen;
use core_line::{LineId, Unit, UnitClass};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_setting::SettingPlace;
use pack_model_routing::forms::{
    Bind, CallAnswered, CallKind, Cooldown, CooldownWhy, FailureClass, OffersAsked, OffersShown, PaidBy, PassedOver,
    SlotAnswer, Unable,
};
use pack_model_routing::{keys, kinds, verbs, words};
use proofs_host::{Vault, refused};

mod cooldown_doors;
mod paid;

const HOUR_MS: u64 = 3_600_000;

fn passed(pack: &str, why: Unable) -> PassedOver {
    PassedOver { offer: offer_of(pack), why }
}

#[test]
fn a_member_whose_own_list_holds_one_model_is_refused_an_attempt_at_an_offer_outside_it_and_model_offers_shows_her_why_and_another_member_and_the_owner_are_bound_to_both_offers()
 {
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    let (member, other) = (vault.let_in("member-a", Some(home())), vault.let_in("member-b", Some(home())));
    vault.give(
        core_pack_api::decls::grant::Holder::person(member.person),
        None,
        &[SET, proofs_host::setting_key_power(&keys::AGENT_MODELS).expect("a key's power")],
        core_grant::Reach::Vault,
    );
    vault.never_ask_for_reversible_work();
    let signed = vault.set_signed_at(
        Some(member.key.clone()),
        keys::AGENT_MODELS,
        SettingPlace::Person(member.person.0),
        Value::List(vec![Value::Text("family/filler-b".to_string())]),
    );
    assert!(
        matches!(signed, core_gate::types::CallAnswer::Done { .. }),
        "her own device signed the set of her own list: {signed:?}"
    );
    let outside = attempt_at("filler-a");
    let refusal = refused(vault.call_as(&member.key, verbs::ATTEMPT_FREE, &outside, home()));
    assert_eq!(refusal.word, words::OFFER_NOT_BOUND, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 0, "the refused attempt handed the filler no request");
    let asked = OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate };
    let hers: OffersShown = vault.done_by(Some(member.key.clone()), verbs::OFFERS, &asked, home());
    assert_eq!(
        hers.unable,
        vec![passed("filler-a", Unable::OutsideCallersModels)],
        "she is shown why the offer cannot serve her"
    );
    assert_eq!(hers.able.len(), 1);
    let served: CallAnswered = vault.done_by(Some(member.key), verbs::GENERATE, &chat(), home());
    assert_eq!(served.served.offer, offer_of("filler-b"), "her walk is served by the one model of her list");
    for who in [Some(other.key), None] {
        let shown: OffersShown = vault.done_by(who, verbs::OFFERS, &asked, home());
        assert_eq!((shown.able.len(), shown.unable.len()), (2, 0), "{shown:?}");
    }
    let served: CallAnswered = vault.done_by(Some(other.key), verbs::GENERATE, &chat(), home());
    assert_eq!(served.served.offer, offer_of("filler-a"));
}

fn open_a_line(vault: &mut Vault) -> LineId {
    let owner = vault.owner_person();
    let credit = Unit::new(UnitClass::Credit, pack_model_routing::UNIT_MICRO_USD);
    vault.open_line(owner, credit, home())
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

fn a_part_failed_and_the_provider_names_another_model(_: u64, _: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    let SlotAnswer::Served { parts, mut terminal } = served_text(ANSWER_WORDS) else { unreachable!() };
    terminal.model_answered = Some("provider-alias-2".to_string());
    terminal.partial = Some(pack_model_routing::forms::Failure::of(FailureClass::RateLimited));
    SlotAnswer::Served { parts, terminal }
}

#[test]
fn a_served_call_names_the_model_admitted_and_beside_it_the_model_the_provider_said_answered_and_carries_the_failure_of_a_part_that_did_not_answer() {
    let mut vault = vault_with(&[offered("filler-a", a_part_failed_and_the_provider_names_another_model)]);
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!((answered.served.model.as_str(), answered.served.model_answered.as_deref()), ("family/filler-a", Some("provider-alias-2")));
    assert_eq!(answered.partial.map(|failure| failure.class), Some(FailureClass::RateLimited));
    assert!(rows_in_form::<Cooldown>(&mut vault, &kinds::COOLDOWN).is_empty(), "a part that failed starts no rest of the offer");
}

#[test]
fn project_overrides_vault_model_prefer_local_true_to_false_while_vault_and_other_project_keep_true() {
    use core_gate::core_body::part_a::setting::{CLEAR, READ};
    use core_pack_api::decls::setting::{Slot, SlotValue, Source, ValueInForce};
    use core_pack_api::rows::scope::Axis;
    use proofs_host::done;

    let mut vault =
        vault_with(&[offered("filler-a", serves), Offered { on_this_machine: true, ..offered("filler-b", serves) }]);
    assert!(vault.tick_after(24 * 60 * 60 * 1000).refused.is_empty());

    let p = vault.start_project("P", home().world);
    let q = vault.start_project("Q", home().world);
    let Axis::One(p_id) = p.project else {
        panic!("project P has a project id");
    };
    let p_slot = SettingPlace::Project(p_id);

    let asked = OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate };
    let check = |vault: &mut Vault, place, local, source| {
        let read: ValueInForce = vault.owner(READ, &keys::PREFER_LOCAL, place);
        assert_eq!((read.value, read.source), (Value::Bool(local), source));
        let shown: OffersShown = vault.owner(verbs::OFFERS, &asked, place);
        let first = if local { "filler-b" } else { "filler-a" };
        assert_eq!(shown.able[0].offer, offer_of(first));
    };
    let at_project = |local| SlotValue { key: keys::PREFER_LOCAL, place: p_slot, value: Value::Bool(local) };
    let inherited = Source::Row(SettingPlace::Vault);
    done(vault.set(None, keys::PREFER_LOCAL, Value::Bool(true)), &SET);

    // An ordinary child setting is clamped. Only a pin widens the vault rule.
    done(vault.owner_answer(SET, &at_project(false), p), &SET);
    check(&mut vault, p, true, inherited.clone());
    let pin = SlotValue::pin(keys::PREFER_LOCAL, p_slot, Value::Bool(false));
    done(vault.owner_answer(SET, &pin, p), &SET);
    check(&mut vault, p, false, Source::Pin(p_slot));
    for other in [home(), q] {
        check(&mut vault, other, true, inherited.clone());
    }

    done(vault.owner_answer(SET, &at_project(true), p), &SET);
    check(&mut vault, p, true, Source::Row(p_slot));
    let slot = Slot { key: keys::PREFER_LOCAL, place: p_slot };
    done(vault.owner_answer(CLEAR, &slot, p), &CLEAR);
    check(&mut vault, p, false, Source::Pin(p_slot));
    done(vault.owner_answer(CLEAR, &Slot::pin(keys::PREFER_LOCAL, p_slot), p), &CLEAR);
    check(&mut vault, p, true, inherited);
}

#[test]
fn an_unkept_call_is_not_handed_to_a_filler_that_keeps_its_answer() {
    let kept = Offered { keeps_answer: true, ..offered("filler-a", serves) };
    let mut vault = vault_with(&[kept, offered("filler-b", serves)]);
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    let answered: CallAnswered = vault.owner(verbs::GENERATE_UNKEPT, &chat(), home());
    assert_eq!(
        (answered.served.offer, answered.served.passed_over),
        (offer_of("filler-b"), vec![passed("filler-a", Unable::AnswerKept)])
    );
    for words in [REQUEST_WORDS, ANSWER_WORDS] {
        let tables = vault.tables_holding(words.as_bytes());
        assert!(tables.is_empty(), "unkept words in {tables:?}");
        vault.reopen();
    }
    assert_eq!(
        (requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")),
        (0, 1),
        "the filler that keeps its answer was not called"
    );
    let on_record: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(on_record.served.offer, offer_of("filler-a"), "on the record the same filler serves");
}
