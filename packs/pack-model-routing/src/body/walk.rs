//! The walk among offers: the body of every kind of call. It binds the caller's role ONCE for its act (a nested
//! call of `model.bind`, whose answer the Gate keeps), then tries the bound offers in that order, each attempt a
//! nested call of an attempt verb: an act of its own, with its own hold. A walk that waited on a held attempt and
//! runs again makes the same calls in the same order and finds each earlier attempt's kept answer: the order is a
//! function of the act alone, never of the rows its own attempts wrote or of the moment it runs again at.
//!
//! PORT of old `crates/oneiron-server/src/models/walk.rs`, `ladder.rs`, `ladder/generation.rs`, `ladder/sends.rs`,
//! `ladder/rung.rs` and `forward.rs`. Kept: only a failure of the request itself ends a call, every other class
//! hands on; a next offer is a new act with its own hold; nothing is sent again after an end that is not known.
//! Replaced: the run admission, the broker, the backends and the config.

use super::{Act, bounded_name, encode, read, read_with_last_flag};
use crate::call_deadline::{CallDeadline, Wait};
use super::catalogue::{ATTESTED_ROUTE, fill_turn_key};
use crate::forms::{
    AfterFailure, AttemptAnsweredWithHost, Bind, Bound, CallAnsweredWithHost, CallAsked, CallKind,
    ChooseAsked, Chosen, ChosenWithHost, CooldownWhy, FailureClass, Locality, OffersAsked,
    PaidBy, PassedOver, RungAsked, ServedBy, SlotAnswer, Unable, after, bounds, wire_params,
};
use crate::{cooldown, keys, model_facts, quote, role_binding, schema_fit, verbs, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{ActInput, Answer, InnerCall};
use std::collections::BTreeMap;

/// A parameter that would choose the model or the route: the binding does that (old `route_selector_override`).
const ROUTE_SELECTORS: [&str; 4] = ["model", "models", "route", "provider"];

/// The quote and the slot must use the same parameters after route filtering.
pub(super) fn check(call: &CallAsked) -> Result<BTreeMap<String, String>, Refusal> {
    let Some((inner, _)) = call.bind.peel_on_device() else {
        return Err(Refusal::new(
            FailureClass::InvalidRequest.word(),
            "nested Bind::OnDevice is not allowed",
        ));
    };
    let (Bind::Role(name) | Bind::Purpose(name) | Bind::Scoped { role: name, .. }) = inner else {
        unreachable!("peel_on_device rejects nested OnDevice");
    };
    bounded_name(name, "the role or purpose")?;
    let over = call.messages.len() > bounds::PARTS || call.tools.len() > bounds::PARTS || call.params.len() > bounds::LIST_ENTRIES || call.messages.iter().any(|message| message.parts.len() > bounds::PARTS);
    if over {
        return Err(Refusal::new(words::OVER_BOUND, format!("the call has more than {} messages, parts or tools, or more than {} parameters", bounds::PARTS, bounds::LIST_ENTRIES)));
    }
    if let Some(selector) = ROUTE_SELECTORS.iter().find(|selector| call.params.contains_key(**selector)) {
        return Err(Refusal::new(FailureClass::InvalidRequest.word(), format!("the parameter {selector} would choose the model or the route: the role's binding does ({})", keys::ROLES)));
    }
    if let Some(fault) = call.schema.as_ref().and_then(|schema| schema_fit::fault(schema)) {
        return Err(Refusal::new(FailureClass::InvalidRequest.word(), format!("the call's schema cannot hold a reply ({fault}): nothing is sent")));
    }
    wire_params(&call.params, ATTESTED_ROUTE.unwrap_or(Locality::ThirdParty)).ok_or_else(|| {
        Refusal::new(
            FailureClass::InvalidRequest.word(),
            format!("the parameter {} is not a JSON array of parameter names", crate::forms::OWN_SERVER_ONLY_PARAM),
        )
    })
}

pub(super) fn rung(offer: &str, kind: CallKind, call: CallAsked) -> RungAsked {
    RungAsked {
        offer: offer.to_owned(),
        kind,
        ends_when_held: call.nobody_waits,
        call,
        rung_of_walk: true,
    }
}

/// Gate and Line refusals before a paid attempt can start. A declined ask is not a budget
/// shortfall: the walk must still give the caller that refusal, not try another provider.
fn unpaid(word: &str) -> bool {
    matches!(
        word,
        "gate.no_line_of_place"
            | "gate.budget_unavailable"
            | "line.over_cap"
            | "line.over_grant_maximum"
            | "line.payer_must_be_asked"
            | "line.book_not_open"
            | "line.issuer_unreachable"
            | "grant.missing_power"
    )
}

/// Only what is not already frozen in the call and its kept binding. No part of a
/// prompt or reply belongs in the journal, even for an off-the-record call.
#[derive(serde::Serialize, serde::Deserialize)]
enum SlotRecord {
    Start(Option<u64>),
    Skipped(Unable),
    Advance,
}

impl SlotRecord {
    fn frame(&self) -> Vec<u8> {
        // An empty offer cannot name an attempt. Only this pack can submit a record.
        ActInput { args: encode(&("", self)), ..ActInput::default() }.encode()
    }
}

/// A non-sending step of a walk. Keep it as an inner answer, not in the batch of
/// the waiting walk (which the Gate discards), or in the memory of this machine.
pub(super) fn record(act: &Act<'_>) -> Result<Answer, Refusal> {
    let (_, record): (String, SlotRecord) = read(&act.input.args, "the walk's slot")?;
    Ok(Answer { output: encode(&record), ..Answer::default() })
}

fn lost() -> Refusal {
    Refusal::new(words::NOT_CONFIRMED, "the walk's slot is not at hand: nothing is sent again")
}

/// A kept step always occupies its original position. Ask before taking that
/// position: a repeat must use the first run's amount, not a new catalogue price.
fn previous(act: &Act<'_>) -> Result<Option<SlotRecord>, Refusal> {
    match act.core.inner_outcome(&verbs::ATTEMPT_FREE, &SlotRecord::Advance.frame()) {
        None => Ok(None),
        Some(InnerCall::Done(bytes)) => read(&bytes, "the walk's slot").map(Some),
        Some(_) => Err(lost()),
    }
}

fn keep(act: &Act<'_>, record: SlotRecord) -> Result<(), Refusal> {
    match act.core.call_verb(&verbs::ATTEMPT_FREE, &record.frame()) {
        InnerCall::Done(_) => Ok(()),
        InnerCall::Refused(refusal) => Err(refusal),
        _ => Err(lost()),
    }
}

/// A kind of call: bind, then walk.
pub(super) fn call(act: &Act<'_>, kind: CallKind) -> Result<Answer, Refusal> {
    let asked: CallAsked = read(&act.input.args, "the call")?;
    let params = check(&asked)?;
    let deadline = CallDeadline::of_caller(asked.deadline);
    // The first call of every run: at the first run it binds, at a later one the Gate hands the kept binding.
    let Bound { at: bound_at, offers: bound, first_provider } = match act.core.call_verb(&verbs::BIND, &ActInput { args: encode(&OffersAsked { bind: asked.bind.clone(), kind }), ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => read_with_last_flag(&bytes, "the binding")?,
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(words::NOT_CONFIRMED, "this call was bound before and its binding is not at hand: nothing is sent again")),
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    // The deadline is tested against the moment of the BIND, which a run again is handed as its first run had it: a
    // call already past its deadline when it was bound starts no attempt, at its first run and at every later one
    // (old `ladder/sends.rs`: checked before the first send). A deadline that passed SINCE is each attempt's to
    // answer: a walk that waited on a held fill and runs again reads what its attempt answers first.
    if deadline.expired(bound_at) {
        return Err(Refusal::new(FailureClass::Timeout.word(), "the call's deadline had passed when it was bound: no request was started"));
    }
    let catalogue = act.catalogue();
    let unkept = verbs::UNKEPT_CALLS.contains(act.name);
    let schema_attempts = act.body.count(act.cx, &keys::SCHEMA_ATTEMPTS);
    if asked.schema.is_some() && schema_attempts == 0 {
        return Err(Refusal::new(words::SCHEMA_NOT_MET, format!("{} is 0: a call with a schema is asked of no offer", keys::SCHEMA_ATTEMPTS)));
    }
    let schema_attempts = schema_attempts.max(1);
    let mut passed = bound.unable.clone();
    // Whether the role or call is kept on this machine NOW says only why a call ended: which offer is asked is judged
    // by the binding, and again by each attempt.
    let role_kept = role_binding::kept_here(
        &act.body.value(act.cx, &keys::LOCAL_ONLY),
        &bound.role,
    );
    let call_kept = asked.bind.is_on_device();
    let kept = role_kept || call_kept;
    let mut met = Met {
        kept: if role_kept {
            Some(KeptOnDevice::Role(bound.role.clone()))
        } else if call_kept {
            Some(KeptOnDevice::Call(bound.role.clone()))
        } else {
            None
        },
        ..Met::default()
    };
    // A call that names a voice stays at the voice's OWN provider, by the walk itself, and the provider is read from
    // the binding this walk KEPT, never from the rows as they stand at a run again: the rungs a walk calls are a
    // function of its act alone. A voice written `<provider>/<voice>` is that provider's. A voice with no `/` is
    // handed on only where the hub and a caller that reads `model.offers` AGREE on whose it is: the provider of the
    // role's FIRST bound offer (able or passed over for whatever this machine says of it) is also the provider of
    // the first offer that can be asked. Where they differ nothing is sent: the caller wrote its voice for one
    // provider and the binding calls it another's. Only the able offers of that one provider are handed the call;
    // another provider's offer that rests refuses nothing.
    let voice_at: Option<&str> = match asked.voice.as_deref().map(|voice| voice.split_once('/')) {
        None => None,
        Some(Some((provider, _))) => Some(provider),
        // A role kept on this machine with no offer here to ask: the call ends below for that, whosever the voice is.
        Some(None) if kept && bound.able.is_empty() => None,
        Some(None) => {
            let first = first_provider.as_deref().ok_or_else(|| voice_not_served("the voice names no provider and the binding does not say whose the role's first bound offer is: nothing is sent"))?;
            if bound.able.first().is_some_and(|able| able.provider != first) {
                return Err(voice_not_served("the voice names no provider, and the role's first bound offer is of another provider than the first offer that can be asked: nothing is sent"));
            }
            Some(first)
        }
    };
    let journal = bound.able.iter().any(|offer| offer.paid == PaidBy::Use);
    for able in &bound.able {
        if voice_at.is_some_and(|provider| provider != able.provider) {
            continue;
        }
        // Every bound offer takes its call, in the bound order: none is skipped for what the rows say now.
        let name = &able.offer;
        let pass = |passed: &mut Vec<PassedOver>, why: Unable| passed.push(PassedOver { offer: name.clone(), why });
        // An attempt whose filler asks a person first WAITS on that fill, and the walk waits on the attempt: the
        // yes has an act to hand the answer to, and the no ends the call refused with nothing sent.
        // The rung's call names the place's fill turn where this walk's own call named it, and nowhere else.
        let binds = act.names_turn.then(|| fill_turn_key(&act.cx.place)).into_iter().collect();
        let attempt_verb = super::attempt::verb(able.paid, unkept);
        let start = if journal { previous(act)? } else { None };
        let replay = start.is_some();
        let amount = if let Some(start) = start {
            let SlotRecord::Start(amount) = start else {
                return Err(lost());
            };
            amount
        } else if able.paid == PaidBy::Use {
            let (Some(model), Some(provider)) = (
                catalogue.models.get(&able.model),
                catalogue.providers.get(&able.provider),
            ) else {
                return Err(Refusal::new(
                    words::NOT_CONFIRMED,
                    "the rows needed to quote a bound attempt are gone: nothing is sent again",
                ));
            };
            let units = quote::request_units(model, provider, kind, &asked, &params);
            Some(quote::required_quote(&model.prices, &units))
        } else {
            None
        };
        if journal {
            keep(act, SlotRecord::Start(amount))?;
        }
        let input = ActInput {
            args: encode(&rung(name, kind, asked.clone())),
            amount,
            binds,
            ..ActInput::default()
        }
        .encode();
        // The Gate takes an ordinal even for an immediate refusal but keeps no answer
        // there. Cross that gap with a non-sending step and recover the following decision.
        let skipped = replay && match act.core.inner_outcome(&attempt_verb, &input) {
            None => true,
            Some(InnerCall::Done(bytes)) if attempt_verb == verbs::ATTEMPT_FREE => {
                bytes == encode(&SlotRecord::Advance)
            }
            _ => false,
        };
        if skipped {
            keep(act, SlotRecord::Advance)?;
            let Some(SlotRecord::Skipped(why)) = previous(act)? else {
                return Err(lost());
            };
            keep(act, SlotRecord::Skipped(why.clone()))?;
            met.changed |= why == Unable::Failed(FailureClass::NotSent);
            pass(&mut passed, why);
            continue;
        }
        // One offer is asked again only for a reply that does not fit its schema, at most `model.schema.attempts`
        // times in all, and only over a route the Gate attests is no third party's: none is today (need G35).
        for asking in 1..=schema_attempts {
            let answered: AttemptAnsweredWithHost = match act.core.call_verb(&attempt_verb, &input)
            {
                InnerCall::Done(bytes) => read_with_last_flag(&bytes, "the attempt's answer")?,
                // The attempt waits on its filler's held entry: this act waits on the attempt and runs again after
                // the ask is answered. An earlier attempt's kept answer is found again, in the same order.
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                // An attempt of this act was made before and its answer is not at hand: a call off the record whose
                // answer was handed over before (the Gate hands an answer that is not kept ONCE to the act that
                // waits on it, at every depth). Whether it was served is not known here, so nothing is sent again.
                InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(words::NOT_CONFIRMED, "an attempt of this call was made before and its answer is not at hand: nothing is sent again")),
                InnerCall::Refused(refusal) => {
                    let why = if amount.is_some() && unpaid(refusal.word.as_str()) {
                        Unable::Unpaid
                    } else if refusal.word == words::OFFER_COOLING {
                        let (until, why) = met.rests.get(name).copied()
                            .or_else(|| act.rest_of(name))
                            .unwrap_or((act.cx.at, CooldownWhy::RateWindow));
                        Unable::Cooling { until, why }
                    } else if refusal.word == words::OFFER_OUTSIDE_AGENT {
                        Unable::OutsideAgent
                    } else if refusal.word == FailureClass::RouteRefused.word() {
                        Unable::Failed(FailureClass::RouteRefused)
                    } else if refusal.word == words::OFFER_CHANGED {
                        met.changed = true;
                        Unable::Failed(FailureClass::NotSent)
                    } else if refusal.word == words::ANSWER_KEPT {
                        Unable::AnswerKept
                    } else {
                        return Err(refusal);
                    };
                    if journal {
                        keep(act, SlotRecord::Skipped(why.clone()))?;
                    }
                    pass(&mut passed, why);
                    break;
                }
            };
            match answered.answer {
                SlotAnswer::Served { parts, terminal } => {
                    if asked.schema.as_ref().is_some_and(|schema| !schema_fit::fits(schema, &parts)) {
                        if schema_fit::asks_again(ATTESTED_ROUTE, asking, schema_attempts) {
                            continue;
                        }
                        return Err(Refusal::new(words::SCHEMA_NOT_MET, format!("the reply does not fit its schema after {asking} of {schema_attempts} attempts ({}); an offer is asked again only over a route attested as no third party's, and none is yet", keys::SCHEMA_ATTEMPTS)));
                    }
                    let served = ServedBy { offer: name.clone(), model: answered.model, locality: answered.locality, passed_over: passed, cost: answered.cost, attempt: answered.attempt, model_answered: terminal.model_answered };
                    // The receipt of a served call ends in the pack's word and names the catalogue's model; who served,
                    // the model the provider said answered and where the call ran are in the answer (`super::served_by`).
                    let model = served.model.clone();
                    let done = Answer {
                        output: encode(&CallAnsweredWithHost {
                            parts,
                            finish: terminal.finish,
                            usage: terminal.usage,
                            served,
                            partial: terminal.partial,
                            host: answered.host,
                        }),
                        ..Answer::default()
                    }
                    .ending_in(words::SERVED);
                    return Ok(super::served_by(done, &model));
                }
                SlotAnswer::Failed(failure) => match after(failure.class) {
                    AfterFailure::HandOn => {
                        // The rest this failure starts, as the attempt's own row has it (but for the jitter): an
                        // offer refused for a limit in this very call is parked like one that rested before it.
                        if let Some(rest) = cooldown::after_failure(name, catalogue.cooldowns.get(name), &failure, act.cx.at, &act.limit_bounds(), &act.health_bounds(), 0) {
                            // A spent prepaid account parks every offer of its provider, as the attempt's rows have it.
                            let provider = catalogue.offers.get(name).and_then(|offer| catalogue.providers.get(&offer.provider)).filter(|provider| provider.prepaid && cooldown::parks_account(&rest));
                            for sibling in catalogue.offers.values().filter(|other| provider.is_some_and(|provider| other.provider == provider.name)) {
                                met.rests.insert(sibling.name.clone(), (rest.until, rest.why));
                            }
                            met.rests.insert(name.clone(), (rest.until, rest.why));
                        }
                        met.last = Some(failure.class);
                        pass(&mut passed, Unable::Failed(failure.class));
                        break;
                    }
                    AfterFailure::EndCall => return Err(Refusal::new(failure.class.word(), format!("the request itself failed at the offer {name}: no other offer is tried"))),
                    // The text carries what the attempt was told (for a fill refused at its first call: the word of
                    // that refusal), cut to the bound, so that a caller can say which word ended its call.
                    AfterFailure::NotKnown => return Err(Refusal::new(words::NOT_CONFIRMED, format!("the request may have left for the offer {name} and its end is not known (the attempt was told: {}): nothing is sent again", failure.detail))),
                },
            }
        }
    }
    if let Some(provider) = voice_at {
        // The voice kept the call from an offer of another provider that could have been asked: said with the word
        // of the voice. (A rung whose fill was dropped, with no failure: the word of that.)
        if bound.able.iter().any(|able| able.provider != provider) && !(met.changed && met.last.is_none()) {
            let (shown, last): (String, String) = (provider.chars().take(64).collect(), met.last.map_or(String::new(), |class| format!(" (the last one failed: {})", class.word())));
            return Err(voice_not_served(&format!("no offer of the voice's provider {shown} served{last}: nothing was sent to another provider's offer")));
        }
        // It kept the call from none: the call ends as any call no offer served, by the offers of the voice's own
        // provider alone, so that a caller reads the word of a rest and the moment it ends. Whose a passed offer is
        // comes from the rows AS THEY STAND at this run (a passed offer's line keeps no provider): an offer erased
        // or moved to another provider since the bind drops out of this word, or comes into it. Only the word of a
        // call that sent nothing reads them; which offers are asked never does.
        passed.retain(|passed| catalogue.offers.get(&passed.offer).is_some_and(|offer| offer.provider == provider));
    }
    Err(none_served(act, &deadline, &passed, &met))
}

/// The end of a call that names a voice and that no offer of the voice's own provider serves.
fn voice_not_served(why: &str) -> Refusal {
    Refusal::new(words::VOICE_NOT_SERVED, format!("{why}; a call that names a voice is handed to no other provider's offer, and a caller writes a voice as <provider>/<voice>"))
}

/// What a walk met beside the offers it passed: the rests its own failures started, and the class of its last one.
#[derive(Default)]
struct Met {
    rests: BTreeMap<String, (Moment, CooldownWhy)>,
    last: Option<FailureClass>,
    /// A rung of this walk ended `model.offer_changed`: its fill was dropped, and nothing was sent to its offer.
    changed: bool,
    /// The role of the call, when kept on this machine by `model.roles.local_only` or by `Bind::OnDevice`.
    kept: Option<KeptOnDevice>,
}

enum KeptOnDevice {
    Role(String),
    Call(String),
}

/// The end of a call no offer served (old `models/walk.rs`: `route_refused_only`, `parked`, `outage`, `limited`;
/// `ladder/call_deadline.rs`: `ended`). In this order: every offer met was refused for its route, which a client may
/// try again; every offer that could serve rests, by an outage (the provider's own failure)
/// or by a limit (when the first is back, or a timeout when the caller's deadline is sooner); else the last failure.
/// Before all of these: a rung's fill was dropped (`model.offer_changed`) and no request of this walk failed; then a
/// role kept on this machine, which ends in the ONE word of a refused route whatever became of its offers here.
fn none_served(act: &Act<'_>, deadline: &CallDeadline, passed: &[PassedOver], met: &Met) -> Refusal {
    let told = |passed: &PassedOver| format!("{}: {:?}", passed.offer, passed.why);
    let tried: Vec<String> = passed.iter().take(8).map(told).collect();
    // A rung's fill was dropped and no offer left was asked: nothing was sent under the rows as they were.
    if met.changed && met.last.is_none() {
        return Refusal::new(words::OFFER_CHANGED, "an offer was changed while its filler's entry was held and no other offer of the role served: nothing was sent, and the call may be made again");
    }
    let route_refused = |why: &Unable| why == &Unable::Failed(FailureClass::RouteRefused);
    if let Some(kept) = met
        .kept
        .as_ref()
        .filter(|_| passed.iter().any(|passed| route_refused(&passed.why)))
    {
        let here: Vec<String> = passed
            .iter()
            .filter(|passed| !route_refused(&passed.why))
            .take(8)
            .map(told)
            .collect();
        let here = if here.is_empty() {
            "it has no other".to_string()
        } else {
            format!("no other served ({})", here.join("; "))
        };
        let why = match kept {
            KeptOnDevice::Role(role) => format!(
                "the role {role} is kept on this machine ({}): an offer elsewhere is sent nothing, and {here}",
                keys::LOCAL_ONLY
            ),
            KeptOnDevice::Call(role) => format!(
                "this call for role {role} is kept on this machine: an offer elsewhere is sent nothing, and {here}"
            ),
        };
        return Refusal::new(FailureClass::RouteRefused.word(), why);
    }
    if !passed.is_empty() && passed.iter().all(|passed| route_refused(&passed.why)) {
        return Refusal::new(FailureClass::RouteRefused.word(), "no route of the role's offers is admitted here: the call was not sent, and may be tried again");
    }
    // An offer is parked when it rested before the call, or was refused in it and rests since. One the call could
    // not use at all (its route, the catalogue, the caller's own list) counts as neither; one that failed another
    // way means not every offer is parked.
    let rest_of = |passed: &PassedOver| match &passed.why {
        Unable::Cooling { until, why } => Some((*until, *why)),
        Unable::Failed(_) => met.rests.get(&passed.offer).copied(),
        _ => None,
    };
    let neither = |why: &Unable| route_refused(why) || matches!(why, Unable::NotInCatalogue | Unable::KindNotServed | Unable::NotReadyHere | Unable::OutsideCallersModels | Unable::Retired | Unable::PaidNotCarried | Unable::AnswerKept | Unable::OutsideAgent);
    let rests: Vec<(Moment, CooldownWhy)> = passed.iter().filter_map(rest_of).collect();
    if !rests.is_empty() && passed.iter().all(|passed| rest_of(passed).is_some() || neither(&passed.why)) {
        if rests.iter().all(|(_, why)| *why == CooldownWhy::Unhealthy) {
            return Refusal::new(met.last.unwrap_or(FailureClass::ServerError).word(), "every offer of the role rests after its provider failed: an outage, not a limit");
        }
        let retry_after = act.body.count(act.cx, &keys::UNAVAILABLE_RETRY_AFTER_SECS);
        // Spent credit names no moment: when every rest waits for an Owner, the caller is told the key's wait.
        return match deadline.wait_for(act.cx.at, cooldown::earliest_back(rests.iter().copied()), retry_after) {
            Wait::Until(back) => Refusal::new(words::ALL_COOLING, format!("every offer of the role rests; the first is back at {} ms", back.0)),
            Wait::TryAgainAfterSecs(secs) => Refusal::new(words::ALL_COOLING, format!("every offer of the role rests; try again after {secs} s")),
            Wait::Expired => Refusal::new(FailureClass::Timeout.word(), "every offer of the role rests past the call's deadline"),
        };
    }
    match met.last {
        Some(class) => Refusal::new(class.word(), format!("no offer of the role served; the last one failed ({})", tried.join("; "))),
        None if passed.iter().any(|offer| offer.why == Unable::Unpaid) => Refusal::new(
            words::UNPAID,
            format!("the payer's line could not hold the quote ({})", tried.join("; ")),
        ),
        None if !matches!(act.body.value(act.cx, &keys::CLOUD_ALLOWLIST), Value::Absent)
            && passed.iter().any(|passed| route_refused(&passed.why)) =>
        {
            Refusal::new(
                FailureClass::RouteRefused.word(),
                format!(
                    "no offer permitted by {} can serve here ({}): nothing is sent",
                    keys::CLOUD_ALLOWLIST,
                    tried.join("; ")
                ),
            )
        }
        None => Refusal::new(words::NO_OFFER, format!("no offer of the role can serve here ({})", tried.join("; "))),
    }
}

pub(super) fn choice_call(asked: &ChooseAsked) -> Result<CallAsked, Refusal> {
    if asked.models.is_empty() || asked.models.len() > bounds::LIST_ENTRIES {
        return Err(Refusal::new(words::OVER_BOUND, format!("a choice is among 1 to {} models", bounds::LIST_ENTRIES)));
    }
    Ok(CallAsked {
        bind: Bind::Role("choose".to_owned()),
        messages: model_facts::choice_messages(&asked.task, &asked.models),
        tools: Vec::new(),
        params: BTreeMap::new(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    })
}

/// Return only the chosen model, effort and where the question was answered.
pub(super) fn choose(act: &Act<'_>) -> Result<Answer, Refusal> {
    let asked: ChooseAsked = read(&act.input.args, "the choice")?;
    let call = choice_call(&asked)?;
    let answered: CallAnsweredWithHost = match act.core.call_verb(
        &verbs::GENERATE,
        &ActInput {
            args: encode(&call),
            ..ActInput::default()
        }
        .encode(),
    ) {
        InnerCall::Done(bytes) => read_with_last_flag(&bytes, "the model's answer")?,
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(words::NOT_CONFIRMED, "the question was asked before and its answer is not at hand")),
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    let Chosen { model, effort } =
        model_facts::read_choice(&schema_fit::text_of(&answered.parts), &asked.models).ok_or_else(
            || {
                Refusal::new(
                    words::SCHEMA_NOT_MET,
                    "the reply names none of the models put to the choice",
                )
            },
        )?;
    let chosen = ChosenWithHost {
        model,
        effort,
        locality: answered.served.locality,
        host: answered.host,
    };
    Ok(Answer { output: encode(&chosen), ..Answer::default() })
}
