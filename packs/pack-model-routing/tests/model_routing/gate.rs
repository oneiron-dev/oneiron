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
mod paid;

const HOUR_MS: u64 = 3_600_000;

fn passed(pack: &str, why: Unable) -> PassedOver {
    PassedOver { offer: offer_of(pack), why }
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

/// Ordered normal `TrueIsStricter` boolean knob (`model.prefer_local`):
/// 1. With vault `model.prefer_local = true`, an ordinary child `WriteMode::Value` (`false`) at
///    Project P stays clamped to `true` (`Source::Row(Vault)`, local offer first).
/// 2. Explicit `WriteMode::Pin` (`false`) at Project P widens cleanly (`Source::Pin(Project(P))`,
///    remote offer first) while vault and Project Q keep `true` (local offer first).
/// 3. A stricter same-scope `WriteMode::Value` (`true`) at P narrows the active Pin back to `true`,
///    and clearing Value + clearing Pin restores the Vault ceiling `true`.
#[test]
fn project_overrides_vault_model_prefer_local_true_to_false_while_vault_and_other_project_keep_true() {
    use core_gate::core_body::part_a::setting::{CLEAR, READ};
    use core_gate::types::CallAnswer;
    use core_pack_api::decls::setting::{Slot, SlotValue, Source, ValueInForce};
    use core_pack_api::rows::scope::Axis;

    let mut vault = vault_with(&[
        offered("filler-a", serves),
        Offered {
            on_this_machine: true,
            ..offered("filler-b", serves)
        },
    ]);
    assert!(vault.tick_after(24 * 60 * 60 * 1000).refused.is_empty());

    let p = vault.start_project("P", home().world);
    let q = vault.start_project("Q", home().world);
    let Axis::One(p_id) = p.project else {
        panic!("project P has a project id");
    };
    let p_slot = SettingPlace::Project(p_id);

    let asked = OffersAsked {
        bind: Bind::Role("chat".to_string()),
        kind: CallKind::Generate,
    };
    let first_offer = |vault: &mut Vault, place| {
        let shown: OffersShown = vault.owner(verbs::OFFERS, &asked, place);
        shown.able.first().expect("an able offer").offer.clone()
    };

    let vault_set = vault.set(None, keys::PREFER_LOCAL, Value::Bool(true));
    assert!(
        matches!(vault_set, CallAnswer::Done { .. }),
        "vault sets model.prefer_local = true: {vault_set:?}"
    );

    // 1. Ordinary child WriteMode::Value = false stays clamped to Vault's true ceiling.
    let p_set = vault.owner_answer(
        SET,
        &SlotValue {
            key: keys::PREFER_LOCAL,
            place: p_slot,
            value: Value::Bool(false),
        },
        p,
    );
    assert!(matches!(p_set, CallAnswer::Done { .. }), "{p_set:?}");
    let clamped_p: ValueInForce = vault.owner(READ, &keys::PREFER_LOCAL, p);
    assert_eq!(
        (clamped_p.value, clamped_p.source),
        (Value::Bool(true), Source::Row(SettingPlace::Vault))
    );
    assert_eq!(
        first_offer(&mut vault, p),
        offer_of("filler-b"),
        "ordinary Value stays clamped to vault true"
    );

    // 2. Explicit WriteMode::Pin = false at Project P widens cleanly while vault & Q stay true.
    let p_pin = vault.owner_answer(
        SET,
        &SlotValue::pin(keys::PREFER_LOCAL, p_slot, Value::Bool(false)),
        p,
    );
    assert!(
        matches!(p_pin, CallAnswer::Done { .. }),
        "project P pins model.prefer_local = false: {p_pin:?}"
    );

    let read_p: ValueInForce = vault.owner(READ, &keys::PREFER_LOCAL, p);
    let read_vault: ValueInForce = vault.owner(READ, &keys::PREFER_LOCAL, home());
    let read_q: ValueInForce = vault.owner(READ, &keys::PREFER_LOCAL, q);
    assert_eq!((read_p.value, read_p.source), (Value::Bool(false), Source::Pin(p_slot)));
    assert_eq!(read_vault.value, Value::Bool(true));
    assert_eq!(read_q.value, Value::Bool(true));

    assert_eq!(
        first_offer(&mut vault, home()),
        offer_of("filler-b"),
        "vault reads prefer_local = true and prefers local offer"
    );
    assert_eq!(
        first_offer(&mut vault, q),
        offer_of("filler-b"),
        "project Q inherits prefer_local = true and prefers local offer"
    );
    assert_eq!(
        first_offer(&mut vault, p),
        offer_of("filler-a"),
        "project P pins prefer_local = false and keeps season order"
    );

    // 3. A stricter same-scope Value row (true) narrows the active Pin; clearing Value and Pin
    // restores the Vault ceiling.
    assert!(matches!(
        vault.owner_answer(
            SET,
            &SlotValue {
                key: keys::PREFER_LOCAL,
                place: p_slot,
                value: Value::Bool(true),
            },
            p,
        ),
        CallAnswer::Done { .. }
    ));
    let narrowed_p: ValueInForce = vault.owner(READ, &keys::PREFER_LOCAL, p);
    assert_eq!((narrowed_p.value, narrowed_p.source), (Value::Bool(true), Source::Row(p_slot)));
    assert_eq!(first_offer(&mut vault, p), offer_of("filler-b"));

    assert!(matches!(
        vault.owner_answer(CLEAR, &Slot { key: keys::PREFER_LOCAL, place: p_slot }, p),
        CallAnswer::Done { .. }
    ));
    let unnarrowed_p: ValueInForce = vault.owner(READ, &keys::PREFER_LOCAL, p);
    assert_eq!(unnarrowed_p.source, Source::Pin(p_slot));
    assert_eq!(first_offer(&mut vault, p), offer_of("filler-a"));

    assert!(matches!(
        vault.owner_answer(CLEAR, &Slot::pin(keys::PREFER_LOCAL, p_slot), p),
        CallAnswer::Done { .. }
    ));
    let restored_p: ValueInForce = vault.owner(READ, &keys::PREFER_LOCAL, p);
    assert_eq!(
        (restored_p.value, restored_p.source),
        (Value::Bool(true), Source::Row(SettingPlace::Vault))
    );
    assert_eq!(first_offer(&mut vault, p), offer_of("filler-b"));
}

// Loss guarded: an off-the-record call reaches a filler that keeps its answer.
#[test]
fn an_unkept_call_is_not_handed_to_a_filler_that_keeps_its_answer() {
    let kept = Offered { keeps_answer: true, ..offered("filler-a", serves) };
    let mut vault = vault_with(&[kept, offered("filler-b", serves)]);
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    let answered: CallAnswered = vault.owner(verbs::GENERATE_UNKEPT, &chat(), home());
    assert_eq!((answered.served.offer.clone(), answered.served.passed_over.clone()), (offer_of("filler-b"), vec![passed("filler-a", Unable::AnswerKept)]));
    assert_eq!(vault.tables_holding(ANSWER_WORDS.as_bytes()), Vec::<String>::new(), "no row holds the answer of the call off the record");
    vault.reopen();
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 1), "the filler that keeps its answer was not called");
    let on_record: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(on_record.served.offer, offer_of("filler-a"), "on the record the same filler serves");
}
