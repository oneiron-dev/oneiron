//! One attempt at one offer: the request handed to the ONE filler the offer's provider names, its answer, and the
//! offer's cooldown row. Nothing here sends again: a next offer is another act of this verb, with its own hold.

use super::catalogue::{Catalogue, cooldown_key, no_role};
use super::{Act, bounded_name, encode, read, unreadable};
use crate::cooldown::{self, AfterAnswer};
use crate::forms::{AttemptAnswered, AttemptAsked, CallAsked, CallKind, Cooldown, CooldownWhy, Failure, FailureClass, Finish, ModelLimits, Named, Offer, PaidBy, Route, SlotAnswer, SlotRequest, Terminal, Unable, bounds, wire_params};
use crate::quote::{self, AtMost};
use crate::token_ratio::{self, TokenRatio};
use crate::{cache_usage, kinds, port, verbs, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft};
use core_pack_api::{ActInput, Amount, Answer, InnerCall, PortAnswer, PortCall};
use std::collections::BTreeMap;

/// The largest this call can cost at the offer's prices: the quote a paid attempt holds.
pub(super) fn largest_cost(catalogue: &Catalogue, offer: &Offer, kind: CallKind, call: &CallAsked) -> u64 {
    let model = catalogue.models.get(&offer.model);
    let asked_output = call.params.get("max_output_tokens").and_then(|text| text.trim().parse::<u64>().ok());
    let carried = catalogue.providers.get(&offer.provider).is_some_and(|provider| provider.sends_output_cap);
    let at_most = AtMost {
        input_tokens: token_ratio::input_tokens_at_most(&call.messages, &call.tools, &TokenRatio::CAUTIOUS),
        output_tokens: quote::output_tokens_at_most(asked_output, model.map_or(0, |model| model.max_output_tokens), carried),
        images: u64::from(kind == CallKind::Image),
        ..AtMost::default()
    };
    quote::largest_cost(&model.map(|model| model.prices).unwrap_or_default(), &at_most)
}

/// A failure as this pack keeps it: its lists and its text cut to the bounds.
fn bounded(mut failure: Failure) -> Failure {
    failure.resets_at.truncate(bounds::RESETS);
    failure.detail = failure.detail.chars().take(bounds::NAME_BYTES / 4).collect();
    failure
}

fn failed(class: FailureClass, detail: &str) -> SlotAnswer {
    SlotAnswer::Failed(bounded(Failure { detail: detail.to_string(), ..Failure::of(class) }))
}

pub(super) fn attempt(act: &Act<'_>) -> Result<Answer, Refusal> {
    let asked: AttemptAsked = read(&act.input.args, "the attempt")?;
    super::walk::check(&asked.call)?;
    bounded_name(&asked.offer, "the offer's name")?;
    let paid_verb = act.name == &verbs::ATTEMPT_PAID || act.name == &verbs::ATTEMPT_PAID_UNKEPT;
    let catalogue = act.catalogue();
    // On probation: the offer's health rest ended and it is not stable again yet. It then takes one request at a time.
    let (own, now, health) = (act.own_cooldown(&asked.offer), act.cx.at, act.health_bounds());
    let on_probation = own.as_ref().is_some_and(|row| row.why == CooldownWhy::Unhealthy && row.until <= now) && catalogue.cooldowns.get(&asked.offer).is_none_or(|longest| longest.until <= now);
    // It binds again itself: the caller's word that an offer is bound to the role is not taken.
    let binding = act.binding(&catalogue, &asked.call.bind, asked.kind).ok_or_else(|| no_role(&asked.call.bind))?;
    if !binding.able.contains(&asked.offer) {
        match binding.unable.iter().find(|passed| passed.offer == asked.offer).map(|passed| &passed.why) {
            // On probation the offer shows as resting while a probe is out: whose probe it is, the mark's own act
            // says below, after every refusal of this attempt that needs no request.
            Some(Unable::Cooling { why: CooldownWhy::Unhealthy, .. }) if on_probation => {}
            Some(Unable::Cooling { until, .. }) => return Err(Refusal::new(words::OFFER_COOLING, format!("this offer rests until {} ms; {} puts it back", until.0, verbs::COOLDOWN_CLEAR))),
            _ => return Err(Refusal::new(words::OFFER_NOT_BOUND, "this offer is not among those the caller's role is bound to here")),
        }
    }
    let (Some(offer), Some(locality)) = (catalogue.offers.get(&asked.offer), catalogue.offers.get(&asked.offer).and_then(|offer| catalogue.locality(offer))) else {
        return Err(Refusal::new(words::OFFER_NOT_BOUND, "this offer or its provider is not in the catalogue here"));
    };
    let provider = &catalogue.providers[&offer.provider];
    match (offer.paid, paid_verb) {
        (PaidBy::Use, false) => return Err(Refusal::new(words::OFFER_PAID_BY_USE, format!("this offer is paid by use: {} tries it, with the money held first", verbs::ATTEMPT_PAID))),
        (PaidBy::Plan | PaidBy::Free, true) => return Err(Refusal::new(words::OFFER_NOT_PAID_BY_USE, format!("this offer is not paid by use: {} tries it, and no money is held", verbs::ATTEMPT_FREE))),
        _ => {}
    }
    // The money was held by the Gate before this body ran: the amount held must cover the largest the request can
    // cost at the offer's prices.
    let held = act.input.money.as_ref().and_then(|money| if let Amount::Given(amount) = money.amount { Some(amount) } else { None });
    let largest = largest_cost(&catalogue, offer, asked.kind, &asked.call);
    if paid_verb && held.is_none_or(|held| held < largest) {
        return Err(Refusal::new(words::QUOTE_BELOW_COST, format!("the amount held is below {largest} {}, the largest this request can cost at the offer's prices", crate::UNIT_MICRO_USD)));
    }
    // The one probe after a health rest (old `cooldown/offer_core.rs`, `try_probe`). The mark goes out as an act of
    // its own, the first inner call of this body and the last thing BEFORE the filler is asked, expecting the row as
    // read: an attempt refused above marks nothing. When this body runs again that same act is found done, so the
    // probe is still this attempt's; a probe of another attempt refuses this one.
    let holds_probe = on_probation
        && match act.core.call_verb(&verbs::PROBE_OUT, &ActInput { args: encode(&Named { name: asked.offer.clone() }), ..ActInput::default() }.encode()) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => true,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::Refused(_) => return Err(Refusal::new(words::OFFER_COOLING, "this offer's one probe after its health rest is out: it takes one request at a time until it is stable again")),
        };
    let answer = match provider.codecs.get(&asked.kind) {
        None => failed(FailureClass::NotSent, "no codec for this kind of call"),
        Some(codec) => {
            let route = Route { provider: provider.name.clone(), codec: codec.clone(), host: provider.host.clone(), base_path: provider.base_path.clone(), login: provider.login };
            let AttemptAsked { kind, call, .. } = asked.clone();
            let limits = catalogue.models.get(&offer.model).map(ModelLimits::of).unwrap_or_default();
            let request = SlotRequest { kind, model: offer.wire_model.clone(), route, messages: call.messages, tools: call.tools, params: wire_params(&call.params, locality).unwrap_or_default(), provider_options: BTreeMap::new(), schema: call.schema, deadline: call.deadline, limits, voice: call.voice };
            match act.core.call_port(&PortCall::new(port::SLOT, port::SERVE).filled_by(provider.filler.clone()), &encode(&request), None) {
                PortAnswer::Answered(bytes) => match postcard::from_bytes::<SlotAnswer>(&bytes) {
                    // The filler's entry is done, so its request left: an answer this pack cannot take is an end that
                    // is not known. Nothing is sent to a next offer, and the quote is counted.
                    Ok(SlotAnswer::Served { parts, .. }) if parts.len() > bounds::PARTS => failed(FailureClass::CutAfterSend, "the answer has more parts than the bound"),
                    Ok(SlotAnswer::Failed(failure)) => SlotAnswer::Failed(bounded(failure)),
                    // A reason of the provider's own never reads as one the engine wrote, whatever the filler did.
                    Ok(SlotAnswer::Served { parts, terminal: Terminal { finish: Finish::Other { name }, usage, model_answered } }) => SlotAnswer::Served { parts, terminal: Terminal { finish: Finish::of_provider(&name), usage, model_answered } },
                    Ok(served) => served,
                    Err(_) => failed(FailureClass::CutAfterSend, "the filler's answer does not read as the port's form"),
                },
                // The filler's act waits for an ask: this act waits on it, and this body runs again when it is decided.
                PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
                // The filler is not installed, is off, or its act was refused: nothing left. The word says which.
                PortAnswer::Refused(refusal) if refusal.word.as_str().starts_with("scope.") => failed(FailureClass::RouteRefused, refusal.word.as_str()),
                PortAnswer::Refused(refusal) => failed(FailureClass::NotSent, refusal.word.as_str()),
                // The filler was asked before in this act and its answer is not at hand.
                _ => return Err(Refusal::new(words::NOT_CONFIRMED, "the filler was asked before and its answer is not at hand: nothing is sent again")),
            }
        }
    };
    // The offer's cooldown row of this act's own place, in this act's batch. The jitter of a rest comes from the act's id, so the same act
    // gives the same row.
    let earlier = own.as_ref();
    let jitter = u64::from_le_bytes(act.cx.act.as_bytes()[..8].try_into().expect("eight bytes"));
    let put = |batch: Batch, row: &Cooldown| Ok::<Batch, Refusal>(batch.put(Draft::in_form(cooldown_key(&row.offer, &act.cx.place), kinds::COOLDOWN, act.cx.place, row).map_err(|_| unreadable("the cooldown row"))?));
    let mut batch = Batch::new();
    let cost = match &answer {
        SlotAnswer::Served { terminal, .. } => {
            match cooldown::after_answer(earlier, now, &health) {
                AfterAnswer::Put(row) => batch = put(batch, &row)?,
                AfterAnswer::Remove => batch = batch.delete(cooldown_key(&asked.offer, &act.cx.place)),
                AfterAnswer::Keep => {}
            }
            // Usage that contradicts itself is not trusted: the call is counted by its quote.
            let usage = terminal.usage.as_ref().and_then(|usage| cache_usage::checked(usage).ok());
            let prices = catalogue.models.get(&offer.model).map(|model| model.prices).unwrap_or_default();
            held.map(|held| quote::settled_cost(&prices, usage.as_ref(), held))
        }
        SlotAnswer::Failed(failure) => {
            if let Some(row) = cooldown::after_failure(&asked.offer, earlier, failure, now, &act.limit_bounds(), &health, jitter) {
                // A spent prepaid account parks all its offers.
                if provider.prepaid && cooldown::parks_account(&row) {
                    for other in catalogue.offers.values().filter(|other| other.provider == offer.provider && other.name != offer.name).take(bounds::LIST_ENTRIES) {
                        batch = put(batch, &Cooldown { offer: other.name.clone(), ..row.clone() })?;
                    }
                }
                batch = put(batch, &row)?;
            } else if holds_probe && let AfterAnswer::Put(row) = cooldown::after_cancelled(earlier.map(|row| cooldown::with_probe_out(row, now)).as_ref()) {
                // The failure starts no rest (the request itself, a login, a route): the probe is back and nothing is
                // credited (old `ProbePermit::drop`).
                batch = put(batch, &row)?;
            }
            // A request that left and was cut may have been served: it is counted by its quote.
            held.filter(|_| failure.class == FailureClass::CutAfterSend)
        }
    };
    Ok(Answer { output: encode(&AttemptAnswered { answer, model: offer.model.clone(), locality, cost, attempt: act.cx.act }), batch, ..Answer::default() })
}
