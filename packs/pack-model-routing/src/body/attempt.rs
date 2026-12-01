//! One attempt at one offer: the request handed to the ONE filler the offer's provider names, its answer, and the
//! offer's cooldown row. Nothing here sends again: a next offer is another act of this verb.
//!
//! THE PAID PATH IS CLOSED: a paid request cannot be sent and answered inside its act yet, so the two paid attempt
//! verbs refuse before anything is read or sent, and the Gate gives the hold of the refused act back. The pack's
//! notes list what the paid attempt must do when the core carries it.

use super::catalogue::{cooldown_key, no_role};
use super::{Act, bounded_name, encode, read, unreadable};
use crate::call_deadline::CallDeadline;
use crate::cooldown::{self, AfterAnswer};
use crate::forms::{AttemptAnswered, AttemptAsked, Cooldown, Failure, FailureClass, Finish, ModelLimits, Route, SlotAnswer, SlotRequest, Terminal, Unable, bounds, wire_params};
use crate::{kinds, port, verbs, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft};
use core_pack_api::{Answer, PortAnswer, PortCall};
use std::collections::BTreeMap;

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
    if act.name == &verbs::ATTEMPT_PAID || act.name == &verbs::ATTEMPT_PAID_UNKEPT {
        return Err(Refusal::new(words::PAID_NOT_CARRIED, format!("a paid request cannot be sent and answered inside its act yet: nothing is sent and nothing stays held; {} tries an offer that is free or paid by a plan", verbs::ATTEMPT_FREE)));
    }
    let (now, health) = (act.cx.at, act.health_bounds());
    // The one deadline of the call binds every attempt (old `ladder/sends.rs`: checked before each send).
    if CallDeadline::of_caller(asked.call.deadline).expired(now) {
        return Err(Refusal::new(FailureClass::Timeout.word(), "the call's deadline has passed: nothing is sent"));
    }
    let catalogue = act.catalogue();
    // It binds again itself: the caller's word that an offer is bound to the role is not taken.
    let binding = act.binding(&catalogue, &asked.call.bind, asked.kind).ok_or_else(|| no_role(&asked.call.bind))?;
    if !binding.able.contains(&asked.offer) {
        return Err(match binding.unable.iter().find(|passed| passed.offer == asked.offer).map(|passed| &passed.why) {
            Some(Unable::Cooling { until, .. }) => Refusal::new(words::OFFER_COOLING, format!("this offer rests until {} ms; {} puts it back", until.0, verbs::COOLDOWN_CLEAR)),
            Some(Unable::PaidNotCarried) => Refusal::new(words::OFFER_PAID_BY_USE, format!("this offer is paid by use, and a paid request cannot be sent and answered inside its act yet ({})", words::PAID_NOT_CARRIED)),
            _ => Refusal::new(words::OFFER_NOT_BOUND, "this offer is not among those the caller's role is bound to here"),
        });
    }
    let offer = &catalogue.offers[&asked.offer];
    let provider = &catalogue.providers[&offer.provider];
    let (Some(locality), Some(codec)) = (catalogue.locality(offer), provider.codecs.get(&asked.kind)) else {
        return Err(Refusal::new(words::OFFER_NOT_BOUND, "this offer's provider names no codec for this kind of call"));
    };
    // The offer's rest as this act counts it, whatever place's row carries it: a rest written above this place
    // binds an act here that has no row of its own (old `cooldown/offer_core.rs`: one state an offer). On probation
    // this attempt is the offer's one probe: the Gate runs one act at a time on a machine, and the request and its
    // answer are inside this act.
    let earlier = catalogue.cooldowns.get(&asked.offer);
    let route = Route { provider: provider.name.clone(), codec: codec.clone(), host: provider.host.clone(), base_path: provider.base_path.clone(), login: provider.login };
    let AttemptAsked { kind, call, .. } = asked.clone();
    let limits = catalogue.models.get(&offer.model).map(ModelLimits::of).unwrap_or_default();
    let request = SlotRequest { kind, model: offer.wire_model.clone(), route, messages: call.messages, tools: call.tools, params: wire_params(&call.params, locality).unwrap_or_default(), provider_options: BTreeMap::new(), schema: call.schema, deadline: call.deadline, limits, voice: call.voice };
    let answer = match act.core.call_port(&PortCall::new(port::SLOT, port::SERVE).filled_by(provider.filler.clone()), &encode(&request), None) {
        PortAnswer::Answered(bytes) => match postcard::from_bytes::<SlotAnswer>(&bytes) {
            // The filler's entry is done, so its request left: an answer this pack cannot take is an end that
            // is not known. Nothing is sent to a next offer.
            Ok(SlotAnswer::Served { parts, .. }) if parts.len() > bounds::PARTS => failed(FailureClass::CutAfterSend, "the answer has more parts than the bound"),
            // Two terminals that disagree: whether the answer is whole is not known, and no health is credited.
            Ok(SlotAnswer::Served { terminal: Terminal { finish: Finish::Incomplete, .. }, .. }) => failed(FailureClass::CutAfterSend, "the answer's terminal is marked incomplete"),
            Ok(SlotAnswer::Failed(failure)) => SlotAnswer::Failed(bounded(failure)),
            // A reason of the provider's own never reads as one the engine wrote, whatever the filler did.
            Ok(SlotAnswer::Served { parts, terminal: Terminal { finish: Finish::Other { name }, usage, model_answered } }) => SlotAnswer::Served { parts, terminal: Terminal { finish: Finish::of_provider(&name), usage, model_answered } },
            Ok(served) => served,
            Err(_) => failed(FailureClass::CutAfterSend, "the filler's answer does not read as the port's form"),
        },
        // The filler's act waits for an ask: this act waits on it, and this body runs again when it is decided.
        PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
        // The filler's act was refused: the word says whether its request may have left all the same.
        PortAnswer::Refused(refusal) => failed(FailureClass::of_refused_fill(refusal.word.as_str()), refusal.word.as_str()),
        // The filler was asked before in this act and its answer is not at hand.
        _ => return Err(Refusal::new(words::NOT_CONFIRMED, "the filler was asked before and its answer is not at hand: nothing is sent again")),
    };
    // The offer's cooldown row of this act's own place, in this act's batch. The jitter of a rest comes from the
    // act's id, so the same act gives the same row.
    let jitter = u64::from_le_bytes(act.cx.act.as_bytes()[..8].try_into().expect("eight bytes"));
    let put = |batch: Batch, row: &Cooldown| Ok::<Batch, Refusal>(batch.put(Draft::in_form(cooldown_key(&row.offer, &act.cx.place), kinds::COOLDOWN, act.cx.place, row).map_err(|_| unreadable("the cooldown row"))?));
    let own = cooldown_key(&asked.offer, &act.cx.place);
    let mut batch = Batch::new();
    match &answer {
        SlotAnswer::Served { .. } => match cooldown::after_answer(earlier, now, &health) {
            AfterAnswer::Put(row) => batch = put(batch, &row)?,
            // Stable again: this place's own row goes. A row of another place is its own writer's to end.
            AfterAnswer::Remove if act.view.get(&own).is_some() => batch = batch.delete(own),
            AfterAnswer::Remove | AfterAnswer::Keep => {}
        },
        SlotAnswer::Failed(failure) => {
            if let Some(row) = cooldown::after_failure(&asked.offer, earlier, failure, now, &act.limit_bounds(), &health, jitter) {
                // A spent prepaid account parks all its offers.
                if provider.prepaid && cooldown::parks_account(&row) {
                    for other in catalogue.offers.values().filter(|other| other.provider == offer.provider && other.name != offer.name).take(bounds::LIST_ENTRIES) {
                        batch = put(batch, &Cooldown { offer: other.name.clone(), ..row.clone() })?;
                    }
                }
                batch = put(batch, &row)?;
            }
        }
    }
    // No cost is read back: only a paid attempt has one, and the paid path is closed.
    Ok(Answer { output: encode(&AttemptAnswered { answer, model: offer.model.clone(), locality, cost: None, attempt: act.cx.act }), batch, ..Answer::default() })
}
