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

use super::{Act, bounded_name, encode, read};
use crate::call_deadline::{CallDeadline, Wait};
use crate::forms::{AfterFailure, AttemptAnswered, AttemptAsked, Bind, CallAnswered, CallAsked, CallKind, ChooseAsked, CooldownWhy, FailureClass, Locality, OffersAsked, OffersShown, PaidBy, PassedOver, ServedBy, SlotAnswer, Unable, bounds};
use crate::{cooldown, declaration::defaults, keys, model_facts, schema_fit, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{ActInput, Answer, InnerCall};
use std::collections::BTreeMap;

/// A parameter that would choose the model or the route: the binding does that (old `route_selector_override`).
const ROUTE_SELECTORS: [&str; 4] = ["model", "models", "route", "provider"];

/// The bounds of a call, checked before anything is bound or sent.
pub(super) fn check(call: &CallAsked) -> Result<(), Refusal> {
    let (Bind::Role(name) | Bind::Purpose(name)) = &call.bind;
    bounded_name(name, "the role or purpose")?;
    let over = call.messages.len() > bounds::PARTS || call.tools.len() > bounds::PARTS || call.params.len() > bounds::LIST_ENTRIES || call.messages.iter().any(|message| message.parts.len() > bounds::PARTS);
    if over {
        return Err(Refusal::new(words::OVER_BOUND, format!("the call has more than {} messages, parts or tools, or more than {} parameters", bounds::PARTS, bounds::LIST_ENTRIES)));
    }
    if let Some(selector) = ROUTE_SELECTORS.iter().find(|selector| call.params.contains_key(**selector)) {
        return Err(Refusal::new(FailureClass::InvalidRequest.word(), format!("the parameter {selector} would choose the model or the route: the role's binding does ({})", keys::ROLES)));
    }
    if crate::forms::wire_params(&call.params, Locality::ThirdParty).is_none() {
        return Err(Refusal::new(FailureClass::InvalidRequest.word(), format!("the parameter {} is not a JSON array of parameter names", crate::forms::OWN_SERVER_ONLY_PARAM)));
    }
    Ok(())
}

/// The attempt verb for an offer: with money for an offer paid by use, and the unkept twin for a call off the record.
fn attempt_verb(paid: PaidBy, unkept: bool) -> Name {
    match (paid == PaidBy::Use, unkept) {
        (false, false) => verbs::ATTEMPT_FREE,
        (true, false) => verbs::ATTEMPT_PAID,
        (false, true) => verbs::ATTEMPT_FREE_UNKEPT,
        (true, true) => verbs::ATTEMPT_PAID_UNKEPT,
    }
}

/// The words of the core's Line that say the payer's line did not hold the quote: its cap, no line at the place,
/// the most the caller's Grant carries on it. Every other refusal of a paid attempt is handed back as it is.
const LINE_DID_NOT_HOLD: [&str; 3] = ["line.over_cap", "gate.no_line_of_place", "line.over_grant_maximum"];

/// A kind of call: bind, then walk.
pub(super) fn call(act: &Act<'_>, kind: CallKind) -> Result<Answer, Refusal> {
    let asked: CallAsked = read(&act.input.args, "the call")?;
    check(&asked)?;
    let deadline = CallDeadline::of_caller(asked.deadline);
    if deadline.expired(act.cx.at) {
        return Err(Refusal::new(FailureClass::Timeout.word(), "the call's deadline has passed"));
    }
    // The first call of every run: at the first run it binds, at a later one the Gate hands the kept binding.
    let bound: OffersShown = match act.core.call_verb(&verbs::BIND, &ActInput { args: encode(&OffersAsked { bind: asked.bind.clone(), kind }), ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => read(&bytes, "the binding")?,
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(words::NOT_CONFIRMED, "this call was bound before and its binding is not at hand: nothing is sent again")),
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    let catalogue = act.catalogue();
    let unkept = act.name == &verbs::GENERATE_UNKEPT;
    let free_offers_when_unpaid = act.body.text(act.cx, &keys::WHEN_UNPAID) == defaults::WHEN_UNPAID_FREE_OFFERS;
    let schema_attempts = act.body.count(act.cx, &keys::SCHEMA_ATTEMPTS).max(1);
    let (mut passed, mut line_refused) = (bound.unable.clone(), false);
    let mut met = Met::default();
    for able in &bound.able {
        // Every bound offer takes its call, in the bound order: none is skipped for what the rows say now.
        let name = &able.offer;
        let pass = |passed: &mut Vec<PassedOver>, why: Unable| passed.push(PassedOver { offer: name.clone(), why });
        let paid = able.paid == PaidBy::Use;
        if paid && line_refused {
            // The line refused a hold in this walk: no further offer paid by use is tried.
            pass(&mut passed, Unable::Unpaid);
            continue;
        }
        let amount = paid.then(|| catalogue.offers.get(name).map_or(0, |offer| super::attempt::largest_cost(&catalogue, offer, kind, &asked)));
        let input = ActInput { amount, args: encode(&AttemptAsked { offer: name.clone(), kind, call: asked.clone() }), ..ActInput::default() }.encode();
        // One offer is asked again only for a reply that does not fit its schema, at most `model.schema.attempts`
        // times in all, and only when it is not a third party's.
        for asking in 1..=schema_attempts {
            let answered: AttemptAnswered = match act.core.call_verb(&attempt_verb(able.paid, unkept), &input) {
                InnerCall::Done(bytes) => read(&bytes, "the attempt's answer")?,
                // The attempt waits for an ask (a member's paid attempt): this act waits on it and runs again.
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                // An attempt of this act was made before and its answer is not at hand (a call off the record
                // that ran again): whether it was served is not known, so nothing is sent again.
                InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(words::NOT_CONFIRMED, "an attempt of this call was made before and its answer is not at hand: nothing is sent again")),
                // The attempt verb refused it as resting (it began to rest after this walk was bound): until when
                // and why are its row's to say.
                InnerCall::Refused(refusal) if refusal.word == words::OFFER_COOLING => {
                    let (until, why) = act.rest_of(name).unwrap_or((act.cx.at, CooldownWhy::RateWindow));
                    pass(&mut passed, Unable::Cooling { until, why });
                    break;
                }
                // The payer's line did not hold the quote (old `models/walk.rs`, `ends_call` on a denied budget): the
                // call ends, for work somebody waits on and for work nobody waits on, unless the key says to go on.
                InnerCall::Refused(refusal) if paid && LINE_DID_NOT_HOLD.contains(&refusal.word.as_str()) => {
                    if !free_offers_when_unpaid {
                        let waits = if asked.nobody_waits { "nobody waits on this work, which waits for whoever pays" } else { "the call ends" };
                        return Err(Refusal::new(words::UNPAID, format!("the payer's line did not hold the quote of the offer {name} ({}): {waits}; {} = {} goes on among the offers that are free or paid by a plan", refusal.word, keys::WHEN_UNPAID, defaults::WHEN_UNPAID_FREE_OFFERS)));
                    }
                    line_refused = true;
                    pass(&mut passed, Unable::Unpaid);
                    break;
                }
                // Every other refusal (a declined ask, a missing power, a word of the pack's own) is the caller's to
                // read, as it is.
                InnerCall::Refused(refusal) => return Err(refusal),
            };
            match answered.answer {
                SlotAnswer::Served { parts, terminal } => {
                    if asked.schema.as_ref().is_some_and(|schema| !schema_fit::fits(schema, &parts)) {
                        if answered.locality != Locality::ThirdParty && asking < schema_attempts {
                            continue;
                        }
                        return Err(Refusal::new(words::SCHEMA_NOT_MET, format!("the reply does not fit its schema after {asking} of {schema_attempts} attempts ({}); a third party's offer is not asked again", keys::SCHEMA_ATTEMPTS)));
                    }
                    let served = ServedBy { offer: name.clone(), model: answered.model, locality: answered.locality, passed_over: passed, cost: answered.cost, attempt: answered.attempt };
                    // The receipt of a served call ends in the pack's word; who served is in the answer.
                    return Ok(Answer { output: encode(&CallAnswered { parts, finish: terminal.finish, usage: terminal.usage, served }), ..Answer::default() }.ending_in(words::SERVED));
                }
                SlotAnswer::Failed(failure) => match failure.class.after() {
                    AfterFailure::HandOn => {
                        // The rest this failure starts, as the attempt's own row has it (but for the jitter): an
                        // offer refused for a limit in this very call is parked like one that rested before it.
                        if let Some(rest) = cooldown::after_failure(name, catalogue.cooldowns.get(name), &failure, act.cx.at, &act.limit_bounds(), &act.health_bounds(), 0) {
                            met.rests.insert(name.clone(), (rest.until, rest.why));
                        }
                        met.last = Some(failure.class);
                        pass(&mut passed, Unable::Failed(failure.class));
                        break;
                    }
                    AfterFailure::EndCall => return Err(Refusal::new(failure.class.word(), format!("the request itself failed at the offer {name}: no other offer is tried"))),
                    AfterFailure::NotKnown => return Err(Refusal::new(words::NOT_CONFIRMED, format!("the request left for the offer {name} and its end is not known: nothing is sent again"))),
                },
            }
        }
    }
    Err(none_served(act, &deadline, &passed, &met))
}

/// What a walk met beside the offers it passed: the rests its own failures started, and the class of its last one.
#[derive(Default)]
struct Met {
    rests: BTreeMap<String, (Moment, CooldownWhy)>,
    last: Option<FailureClass>,
}

/// The end of a call no offer served (old `models/walk.rs`: `route_refused_only`, `parked`, `outage`, `limited`;
/// `ladder/call_deadline.rs`: `ended`). In this order: every offer met was refused for its route, which a client may
/// try again; the line held nothing; every offer that could serve rests, by an outage (the provider's own failure)
/// or by a limit (when the first is back, or a timeout when the caller's deadline is sooner); else the last failure.
fn none_served(act: &Act<'_>, deadline: &CallDeadline, passed: &[PassedOver], met: &Met) -> Refusal {
    let tried: Vec<String> = passed.iter().take(8).map(|passed| format!("{}: {:?}", passed.offer, passed.why)).collect();
    let route_refused = |why: &Unable| why == &Unable::Failed(FailureClass::RouteRefused);
    if !passed.is_empty() && passed.iter().all(|passed| route_refused(&passed.why)) {
        return Refusal::new(FailureClass::RouteRefused.word(), "no route of the role's offers is admitted here: the call was not sent, and may be tried again");
    }
    if passed.iter().any(|passed| passed.why == Unable::Unpaid) {
        return Refusal::new(words::UNPAID, format!("the payer's line did not hold the quote of a paid offer, and no other offer served ({})", tried.join("; ")));
    }
    // An offer is parked when it rested before the call, or was refused in it and rests since. One the call could
    // not use at all (its route, the catalogue, the caller's own list) counts as neither; one that failed another
    // way means not every offer is parked.
    let rest_of = |passed: &PassedOver| match &passed.why {
        Unable::Cooling { until, why } => Some((*until, *why)),
        Unable::Failed(_) => met.rests.get(&passed.offer).copied(),
        _ => None,
    };
    let neither = |why: &Unable| route_refused(why) || matches!(why, Unable::NotInCatalogue | Unable::KindNotServed | Unable::NotReadyHere | Unable::OutsideCallersModels | Unable::Retired);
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
        None => Refusal::new(words::NO_OFFER, format!("no offer of the role can serve here ({})", tried.join("; "))),
    }
}

/// `model.choose`: one typed question, asked of the role `choose`: task and model descriptions in, one model and
/// its effort out. The answer is a name and a state, never the reply's words.
pub(super) fn choose(act: &Act<'_>) -> Result<Answer, Refusal> {
    let asked: ChooseAsked = read(&act.input.args, "the choice")?;
    if asked.models.is_empty() || asked.models.len() > bounds::LIST_ENTRIES {
        return Err(Refusal::new(words::OVER_BOUND, format!("a choice is among 1 to {} models", bounds::LIST_ENTRIES)));
    }
    let call = CallAsked { bind: Bind::Role("choose".to_string()), messages: model_facts::choice_messages(&asked.task, &asked.models), tools: Vec::new(), params: BTreeMap::new(), schema: None, deadline: None, nobody_waits: false, voice: None };
    let answered: CallAnswered = match act.core.call_verb(&verbs::GENERATE, &ActInput { args: encode(&call), ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => read(&bytes, "the model's answer")?,
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(words::NOT_CONFIRMED, "the question was asked before and its answer is not at hand")),
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    let chosen = model_facts::read_choice(&schema_fit::text_of(&answered.parts), &asked.models).ok_or_else(|| Refusal::new(words::SCHEMA_NOT_MET, "the reply names none of the models put to the choice"))?;
    Ok(Answer { output: encode(&chosen), ..Answer::default() })
}
