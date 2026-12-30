//! One attempt at one offer: the request handed to the ONE filler the offer's provider names, its answer, and the
//! offer's cooldown row. Nothing here sends again: a next offer is another act of this verb.
//!
//! Before a new send, check that the verb fits the offer and the Gate holds at least the quote.
//! A run that finds a standing fill settles that answer instead of asking for a new quote.

use super::catalogue::{ATTESTED_ROUTE, Catalogue, cooldown_key, fill_turn_key, no_role, recovered_key};
use super::{Act, bounded_name, encode, read_with_last_flag, unreadable};
use crate::call_deadline::CallDeadline;
use crate::cooldown::{self, AfterAnswer};
use crate::forms::{
    AttemptAnsweredWithHost, Cooldown, CooldownWhy, Failure, FailureClass, Finish, Locality,
    ModelLimits, PaidBy, Prices, Route, RungAsked, SlotAnswer, SlotRequest, SlotRequestOnRoute,
    Terminal, Unable, bounds, limits_of, of_refused_fill, raw_control_needs, raw_controls_admitted,
    wire_params,
};
use crate::{UNIT_MICRO_USD, keys, kinds, port, quote, role_binding, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft};
use core_pack_api::{Amount, Answer, BoundEnvelope, Cost, MoneyRead, PortAnswer, PortCall};
use std::collections::BTreeMap;

/// The Gate's word for a fill whose ask a person answered with a no.
const ASK_DENIED: &str = "gate.ask_denied";

/// A failure as this pack keeps it: its lists and its text cut to the bounds.
fn bounded(mut failure: Failure) -> Failure {
    failure.resets_at.truncate(bounds::RESETS);
    failure.detail = failure.detail.chars().take(bounds::NAME_BYTES / 4).collect();
    failure
}

fn failed(class: FailureClass, detail: &str) -> SlotAnswer {
    SlotAnswer::Failed(bounded(Failure { detail: detail.to_string(), ..Failure::of(class) }))
}

/// The Gate's word for a call of an operation that this act had filled before by another pack than the call names.
const FILL_CHANGED: &str = "gate.fill_changed";

/// The refusal of a run again of an attempt whose fill stands and whose outcome this run cannot take. It says what
/// is not known, never "nothing is sent": the walk hands on to no other offer after this word.
fn not_confirmed(what: &str) -> Refusal {
    Refusal::new(words::NOT_CONFIRMED, format!("{what}: a request this attempt waited on before may have left, and nothing is sent again"))
}

/// The Gate's word for a held fill it DROPPED because the row the fill was bound to was changed or erased.
const ENVELOPE_CHANGED: &str = "gate.envelope_changed";

/// What a REFUSED outcome of a fill this act started before ends the attempt as. Only a refusal by which the Gate
/// dropped the held fill before its entry ran proves that nothing left: the bound offer's row changed or erased
/// (one event, one word), or a person's no (handed as it is). Every other word (the filler's route shut since, the
/// nesting, any word a later core gives) says nothing about whether the fill ran: not confirmed, never "not sent",
/// so no rest is counted and no walk hands on.
fn of_refused_standing(refusal: Refusal) -> Refusal {
    match refusal.word.as_str() {
        ENVELOPE_CHANGED => Refusal::new(words::OFFER_CHANGED, "the offer was changed or erased while its filler's entry was held: nothing was sent under the old request"),
        ASK_DENIED => refusal,
        // The fill stands and its kept answer is asked for with a request made from rows that changed since it was
        // started (the core tells no body the request a fill was started with): its answer is not at hand.
        FILL_CHANGED => not_confirmed("the rows this attempt's request is made from changed while it waited, and the kept answer of its fill is handed only for the same request"),
        word => not_confirmed(&format!("the fill this attempt started is refused now with {word}, which does not say whether it ran")),
    }
}

/// The fill THIS act already started (it waited on its filler's held entry and runs again), asked of the core
/// before any row decides: the filler it stands at and its outcome. `None`: this act started none that stands, so
/// this run may refuse with a word a walk hands on for, or start one. The filler the offer's rows name now is asked
/// first; when the Gate says that the fill stands at another filler, every other filler a provider's row or a
/// report names here is asked. A fill that stands at a filler no row names any more is not found: not confirmed.
fn standing_fill(act: &Act<'_>, catalogue: &Catalogue, named: Option<&Name>) -> Result<Option<(Name, PortAnswer)>, Refusal> {
    let line = PortCall::new(port::SLOT, port::SERVE);
    let Some(first) = named.or_else(|| catalogue.providers.values().map(|provider| &provider.filler).next()) else {
        // No filler is named here at all: a call that names none is told whether a fill stands, not where. A fill
        // the Gate dropped, or one whose refusal is not about the filler, is read by its word as everywhere.
        return match act.core.fill_outcome(&line) {
            None => Ok(None),
            Some(PortAnswer::Refused(refusal)) if refusal.word.as_str() != FILL_CHANGED => Err(of_refused_standing(refusal)),
            Some(_) => Err(not_confirmed("the fill this attempt started stands at a filler no row names here any more")),
        };
    };
    let others = catalogue.providers.values().map(|provider| &provider.filler).chain(catalogue.here.keys()).filter(|filler| *filler != first);
    for filler in [first].into_iter().chain(others.collect::<std::collections::BTreeSet<_>>()) {
        match act.core.fill_outcome(&line.clone().filled_by(filler.clone())) {
            None => return Ok(None),
            Some(PortAnswer::Refused(refusal)) if refusal.word.as_str() == FILL_CHANGED => {}
            Some(outcome) => return Ok(Some((filler.clone(), outcome))),
        }
    }
    Err(not_confirmed("the fill this attempt started stands at a filler no row names here any more"))
}

/// The same choice for a walk and for the evidence its window must verify.
pub(super) fn verb(paid: PaidBy, unkept: bool) -> Name {
    match (paid, unkept) {
        (PaidBy::Use, false) => verbs::ATTEMPT_PAID,
        (PaidBy::Use, true) => verbs::ATTEMPT_PAID_UNKEPT,
        (PaidBy::Free | PaidBy::Plan, false) => verbs::ATTEMPT_FREE,
        (PaidBy::Free | PaidBy::Plan, true) => verbs::ATTEMPT_FREE_UNKEPT,
    }
}

/// Only a paid attempt has both the Gate's hold and the prices to settle it at.
struct Payment<'a> {
    held_quote: u64,
    // A standing fill can outlive the rows needed to price a served answer.
    priced: Option<(&'a Prices, quote::AtMost)>,
}

impl Payment<'_> {
    fn cost(&self, answer: &SlotAnswer) -> Option<Cost> {
        use FailureClass::*;
        match answer {
            SlotAnswer::Served { terminal, .. } => {
                let usage = terminal.usage.as_ref();
                let (prices, units) = self.priced?;
                let settled = quote::settled_with_media(prices, usage, self.held_quote, &units);
                Some(if usage.is_some_and(|u| crate::cache_usage::checked(u).is_ok()) {
                    Cost::actual(UNIT_MICRO_USD, settled)
                } else {
                    Cost::estimated(UNIT_MICRO_USD, settled)
                })
            }
            SlotAnswer::Failed(failure) => match failure.class {
                NotSent | RouteRefused | InvalidRequest | Unsupported | Auth | SeatSignedOut
                | RateLimited | QuotaSpent | ContextExceeded => Some(Cost::actual(UNIT_MICRO_USD, 0)),
                // No proof that nothing was billed: the Gate counts the entire hold.
                CutAfterSend | Timeout | ServerError | Empty | ContentFiltered => None,
            },
        }
    }
}

pub(super) fn attempt(act: &Act<'_>) -> Result<Answer, Refusal> {
    if act.name == &verbs::ATTEMPT_FREE
        && act.input.args.first() == Some(&0)
        && act.core.calling_pack() == Some(crate::PACK)
    {
        return super::walk::record(act);
    }
    let asked: RungAsked = read_with_last_flag(&act.input.args, "the attempt")?;
    super::walk::check(&asked.call)?;
    bounded_name(&asked.offer, "the offer's name")?;
    let (now, health) = (act.cx.at, act.health_bounds());
    let late = CallDeadline::of_caller(asked.call.deadline).expired(now);
    let catalogue = act.catalogue();
    let offer = catalogue.offers.get(&asked.offer);
    let provider = offer.and_then(|offer| catalogue.providers.get(&offer.provider));
    let model = offer.and_then(|offer| catalogue.models.get(&offer.model));
    let is_paid = act.name == &verbs::ATTEMPT_PAID || act.name == &verbs::ATTEMPT_PAID_UNKEPT;
    // Price only the parameters the filler will see, never a stripped output cap.
    let params = wire_params(&asked.call.params, ATTESTED_ROUTE.unwrap_or(Locality::ThirdParty))
        .unwrap_or_default();
    let payment = if is_paid {
        let Some(MoneyRead { amount: Amount::Given(held_quote), .. }) = &act.input.money else {
            return Err(unreadable("the paid attempt's quote"));
        };
        let priced = model.zip(provider).map(|(model, provider)| {
            let units = quote::request_units(model, provider, asked.kind, &asked.call, &params);
            (&model.prices, units)
        });
        Some(Payment { held_quote: *held_quote, priced })
    } else {
        None
    };
    // A failure can have lost even its catalogue rows. Never claim a local route in that case.
    let answered = |answer: SlotAnswer, batch: Batch| {
        let served = matches!(answer, SlotAnswer::Served { .. });
        let cost = payment.as_ref().and_then(|payment| payment.cost(&answer));
        let model = offer.map_or("", |offer| &offer.model);
        let locality = offer.and_then(|offer| catalogue.locality(offer));
        let done = Answer {
            output: encode(&AttemptAnsweredWithHost {
                answer,
                model: model.to_string(),
                locality: locality.unwrap_or(Locality::ThirdParty),
                cost: cost.as_ref().map(|cost| cost.amount),
                attempt: act.cx.act,
                host: provider.and_then(|provider| provider.host.clone()),
            }),
            batch,
            cost,
            ..Answer::default()
        };
        Ok(if served { super::served_by(done, model) } else { done })
    };
    // A refusal would give back the hold. Only a known pre-send refusal can do that:
    // otherwise finish the paid act and let the walk report the unknown end.
    let not_taken = |refusal: Refusal| {
        if is_paid && refusal.word == words::NOT_CONFIRMED {
            answered(failed(FailureClass::CutAfterSend, &refusal.why), Batch::new())
        } else {
            Err(refusal)
        }
    };
    // FIRST, before an offer is chosen: a body is not told whether it runs for the first time or again after it
    // waited on its filler's held entry, so it asks the core for the fill this act already started. Where one
    // stands, ITS outcome is this attempt's answer, whatever the rows say now (the offer rests since, the filler's
    // report changed, the model lost an ability): the request left, and its answer is handed, not dropped. No word
    // a walk hands on for is given by such a run, and no second fill is started.
    let standing = match standing_fill(act, &catalogue, provider.map(|provider| &provider.filler)) {
        Ok(standing) => standing,
        Err(refusal) => return not_taken(refusal),
    };
    let ran_before = standing.is_some();
    // It binds again itself, from the rows as they stand: the caller's word that an offer is bound to the role is
    // not taken. No nested call: one act of each verb in one attempt's chain.
    let binding = act.binding(&catalogue, &asked.call.bind, asked.kind);
    // An offer marked as an outside agent is among those passed over for every walk, and for that reason alone: an
    // attempt of a caller's own names it, so it is served. A RUNG OF A WALK is not: the walk's binding may be from
    // before the mark (it waited on an earlier rung), and this attempt's own binding is of the moment of the rung.
    let passed = binding.as_ref().and_then(|binding| binding.unable.iter().find(|passed| passed.offer == asked.offer)).map(|passed| &passed.why);
    let marked_rung = asked.rung_of_walk && catalogue.outside_agents.contains(&asked.offer);
    if let Some((_, outcome)) = &standing {
        // A dropped envelope or a denied ask is proof of no send, even if the offer is gone.
        if let PortAnswer::Refused(refusal) = outcome {
            return not_taken(of_refused_standing(refusal.clone()));
        }
        if is_paid && matches!(outcome, PortAnswer::DoneNotAtHand(_)) {
            return not_taken(not_confirmed("the paid fill's answer is not at hand"));
        }
        if marked_rung {
            // A held fill ends without running. A paid answer we must discard can still be billed.
            if matches!(outcome, PortAnswer::Held(_))
                || (!is_paid && matches!(outcome, PortAnswer::Answered(_)))
            {
                return Err(Refusal::new(
                    words::OFFER_OUTSIDE_AGENT,
                    "the offer was marked as an outside agent while this rung waited",
                ));
            }
            return not_taken(not_confirmed("the offer is now marked as an outside agent"));
        }
    } else {
        // No fill of this act stands: every word below is true of this act, at its first run and at any later one.
        // The one deadline of the call binds every attempt (old `ladder/sends.rs`: checked before each send).
        if late {
            return Err(Refusal::new(FailureClass::Timeout.word(), "the call's deadline has passed: no request was started"));
        }
        let binding = binding.as_ref().ok_or_else(|| no_role(&asked.call.bind))?;
        if marked_rung {
            return Err(Refusal::new(words::OFFER_OUTSIDE_AGENT, "this offer is marked as an outside agent: a walk hands it no call, and nothing is sent"));
        }
        // A voice written with its provider (`<provider>/<voice>`) is spoken by no other provider's offer, at a rung
        // or at an attempt of a caller's own: the first part is held against this offer's own provider, whatever
        // providers' rows stand.
        if let (Some((voice_at, _)), Some(offer)) = (asked.call.voice.as_deref().and_then(|voice| voice.split_once('/')), offer) {
            if voice_at != offer.provider {
                return Err(Refusal::new(words::VOICE_NOT_SERVED, "this offer is not of the provider the call's voice names: nothing is sent"));
            }
        }
        if !binding.able.contains(&asked.offer) && passed != Some(&Unable::OutsideAgent) {
            return Err(match passed {
                Some(Unable::Cooling { until, .. }) => Refusal::new(words::OFFER_COOLING, format!("this offer rests until {} ms; {} puts it back", until.0, verbs::COOLDOWN_CLEAR)),
                // The one failure a BINDING tells: the role or call is kept on this machine (`role_binding::kept_on_device`).
                Some(Unable::Failed(FailureClass::RouteRefused)) => {
                    let why = if role_binding::kept_here(
                        &act.body.value(act.cx, &keys::LOCAL_ONLY),
                        &binding.role,
                    ) {
                        format!(
                            "the role {} is kept on this machine ({}) and this offer is not on it: nothing is sent",
                            binding.role,
                            keys::LOCAL_ONLY
                        )
                    } else {
                        format!(
                            "this call for role {} is kept on this machine and this offer is not on it: nothing is sent",
                            binding.role
                        )
                    };
                    Refusal::new(FailureClass::RouteRefused.word(), why)
                }
                _ => Refusal::new(words::OFFER_NOT_BOUND, "this offer is not among those the caller's role is bound to here"),
            });
        }
    }
    let gone = |what: &str| {
        if ran_before && !matches!(&standing, Some((_, PortAnswer::Held(_)))) {
            not_taken(not_confirmed(what))
        } else {
            Err(Refusal::new(words::OFFER_NOT_BOUND, format!("{what}: nothing is sent")))
        }
    };
    let (Some(offer), Some(provider)) = (offer, provider) else {
        return gone("the offer's row or its provider's does not stand here");
    };
    let Some(codec) = provider.codecs.get(&asked.kind) else {
        return gone("this offer's provider names no codec for this kind of call");
    };
    if !ran_before && !is_paid && offer.paid == PaidBy::Use {
        return Err(Refusal::new(
            words::OFFER_PAID_BY_USE,
            "this offer is paid by use: a free attempt sends it nothing",
        ));
    }
    if !ran_before && is_paid && offer.paid != PaidBy::Use {
        return Err(Refusal::new(
            words::OFFER_NOT_PAID_BY_USE,
            "this offer is free or paid by a plan: a paid attempt sends it nothing",
        ));
    }
    if let Some(Payment { held_quote, priced }) = &payment {
        let Some((prices, units)) = priced else {
            return gone("the offer's model is missing");
        };
        if !ran_before {
            let required = quote::required_quote(prices, units);
            if *held_quote < required {
                return Err(Refusal::new(
                    words::QUOTE_BELOW_COST,
                    format!("the hold of {held_quote} is below the quote of {required}: nothing sent"),
                ));
            }
        }
    }
    // Off the record: only a filler that said of its own entry that the Gate keeps no answer of it is asked (the
    // port's contract, `SlotDescribed::serve_keeps_no_answer`, as its last report here has it). Every other filler
    // would leave the model's words in a kept answer: it is not called. (A fill that stands was started under the
    // report of its first run: what the report says now does not take its answer away.)
    let unkept = act.name == &verbs::ATTEMPT_FREE_UNKEPT || act.name == &verbs::ATTEMPT_PAID_UNKEPT;
    if !ran_before && unkept && !catalogue.here.get(&provider.filler).is_some_and(|here| here.serve_keeps_no_answer) {
        return Err(Refusal::new(words::ANSWER_KEPT, format!("the filler of this offer has not said that its entry keeps no answer ({} asks it): a call off the record is not handed to it", verbs::HERE_REPORT)));
    }
    // EVERY fill is bound to ONE row of this pack, at the version this act read (an envelope holds one row). It is
    // the place's FILL TURN wherever one stands: every verb of this machine that changes or removes a row a request
    // is made from (an offer's, a provider's, a model's row, a filler's report), at this place or at one this place
    // is inside, puts the turn again, so a held fill ends refused with nothing sent after ANY such change, a mark
    // put at an inner place among them. It is the one row a caller that is held first can name
    // (`ActInput::binds`), so that a person's one yes carries the fills. The turn is one machine's: a change that
    // arrives from another machine does not end a fill bound to it (the need MR-10, pinned as today's). Only where
    // NO turn stands at the place (an attempt of a caller's own where no walk bound before) is the fill bound to the
    // offer's own row: a change or a remove of that very row ends it, a provider's or a model's row does not.
    let turn = fill_turn_key(&act.cx.place);
    let on_the_turn = act.view.get(&turn).map(|row| (turn, row.version()));
    let Some((bound_row, revision)) = on_the_turn.or_else(|| act.offer_row(&asked.offer)) else {
        return gone("the offer's row does not stand here");
    };
    let envelope = BoundEnvelope::of_row(bound_row, revision, act.cx.actor.id);
    // The offer's rest as this act counts it, whatever place's row carries it: a rest written above this place
    // binds an act here that has no row of its own (old `cooldown/offer_core.rs`: one state an offer). On probation
    // this attempt is the offer's one probe: the Gate runs one act at a time on a machine, and the request and its
    // answer are inside this act.
    let earlier = catalogue.cooldowns.get(&asked.offer);
    let route = Route { provider: provider.name.clone(), codec: codec.clone(), host: provider.host.clone(), base_path: provider.base_path.clone(), login: provider.login };
    let RungAsked { kind, call, .. } = asked.clone();
    let limits = ModelLimits {
        provider_max_output_tokens: provider.max_output_tokens,
        ..model.map(limits_of).unwrap_or_default()
    };
    // A raw spelling of a typed control needs the ability the typed field needs (old `admit_raw_controls`): a
    // parameter this model's row does not admit fails the request before the filler is called.
    let lacks = |ability| !model.is_some_and(|model| model.abilities.contains(&ability));
    // (A fill that stands was started when the model's row admitted the call's parameters.)
    if let Some((name, _)) = params.iter().find(|(name, value)| !ran_before && raw_control_needs(name, value).is_some_and(lacks)) {
        return answered(failed(FailureClass::Unsupported, name), Batch::new());
    }
    let request = SlotRequest { kind, model: offer.wire_model.clone(), route, messages: call.messages, tools: call.tools, params, provider_options: BTreeMap::new(), schema: call.schema, deadline: call.deadline, limits, voice: call.voice.as_deref().map(|voice| voice.split_once('/').filter(|(named, _)| *named == offer.provider).map_or(voice, |(_, own)| own).to_string()), raw_controls: raw_controls_admitted(&limits) };
    // The request names its route, the catalogue's name for it (`model.route.<offer>`), after the request's bytes.
    let request = SlotRequestOnRoute { request, route_name: crate::forms::route_name_of(&offer.name) };
    let fill = |filler: &Name| act.core.call_port(&PortCall::new(port::SLOT, port::SERVE).filled_by(filler.clone()), &encode(&request), Some(&envelope));
    let outcome = match standing {
        None => fill(&provider.filler),
        // Done, its answer not at hand: the same call hands the kept answer or withholds it, and fills nothing twice.
        Some((filler, PortAnswer::DoneNotAtHand(_))) => fill(&filler),
        Some((_, outcome)) => outcome,
    };
    let answer = match outcome {
        PortAnswer::Answered(bytes) => match super::exactly::<SlotAnswer>(&bytes) {
            // The filler's entry is done, so its request left: an answer this pack cannot take is an end that
            // is not known. Nothing is sent to a next offer.
            Ok(SlotAnswer::Served { parts, .. }) if parts.len() > bounds::PARTS => failed(FailureClass::CutAfterSend, "the answer has more parts than the bound"),
            // Two terminals that disagree: whether the answer is whole is not known, and no health is credited.
            Ok(SlotAnswer::Served { terminal: Terminal { finish: Finish::Incomplete, .. }, .. }) => failed(FailureClass::CutAfterSend, "the answer's terminal is marked incomplete"),
            Ok(SlotAnswer::Failed(failure)) => SlotAnswer::Failed(bounded(failure)),
            Ok(SlotAnswer::Served { parts, terminal: Terminal { finish, usage, model_answered, partial } }) => {
                // A reason of the provider's own never reads as one the engine wrote, whatever the filler did.
                let finish = if let Finish::Other { name } = finish { Finish::of_provider(&name) } else { finish };
                let model_answered = model_answered.map(|name| name.chars().take(bounds::NAME_BYTES / 4).collect());
                SlotAnswer::Served { parts, terminal: Terminal { finish, usage, model_answered, partial: partial.map(bounded) } }
            }
            Err(_) => failed(FailureClass::CutAfterSend, "the filler's answer does not read as the port's form"),
        },
        // The filler's act waits for an ask and this attempt's caller said it does not wait: the attempt ends
        // REFUSED, and the Gate ends the held fill and withdraws its ask with it (`gate.outer_act_ended`). Nobody
        // is asked for a fill nobody waits for.
        PortAnswer::Held(_) if asked.ends_when_held => return Err(Refusal::new(FailureClass::RouteRefused.word(), "the filler's entry waits for a person's yes and this attempt does not wait: nothing is sent and no ask stands")),
        // A run again past the deadline asked for its fill first, and the fill has not run: nothing is waited for
        // past the deadline. The attempt ends REFUSED, and the Gate ends the held fill and its ask with it.
        PortAnswer::Held(_) if late => return Err(not_confirmed("the call's deadline has passed and the fill this attempt asked for has not run")),
        // The filler's act waits for an ask: this act waits on it. After the yes this body runs again and this same
        // call is the fill's answer (handed once when the filler keeps none); after the no it is the refusal below.
        PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
        // A fill that stands (done, its answer asked for again) comes back refused: read by its word alone.
        PortAnswer::Refused(refusal) if ran_before => {
            return not_taken(of_refused_standing(refusal));
        }
        // The person asked said no: the filler's entry did not run, nothing was sent, and the no is the caller's to
        // read as it is. No rest is counted against the offer.
        PortAnswer::Refused(refusal) if refusal.word.as_str() == ASK_DENIED => return Err(refusal),
        // The row the fill would be bound to changed under this act: it was not done.
        PortAnswer::Refused(refusal) if refusal.word.as_str() == ENVELOPE_CHANGED => return Err(of_refused_standing(refusal)),
        // THE FIRST CALL of this act's fill was refused: only a word of the Gate from before its entry proves that
        // nothing left.
        PortAnswer::Refused(refusal) => failed(of_refused_fill(refusal.word.as_str()), refusal.word.as_str()),
        // The filler was asked before in this act and its answer is not at hand.
        _ => return not_taken(not_confirmed("the filler's answer is not at hand")),
    };
    // The offer's cooldown row of this act's own place, in this act's batch. The jitter of a rest comes from the
    // act's id, so the same act gives the same row.
    let jitter = u64::from_le_bytes(act.cx.act.as_bytes()[..8].try_into().expect("eight bytes"));
    let put = |batch: Batch, row: &Cooldown| Ok::<Batch, Refusal>(batch.put(Draft::in_form(cooldown_key(&row.offer, &act.cx.place), kinds::COOLDOWN, act.cx.place, row).map_err(|_| unreadable("the cooldown row"))?));
    let mut batch = Batch::new();
    match &answer {
        SlotAnswer::Served { .. } => match cooldown::after_answer(earlier, now, &health) {
            AfterAnswer::Put(row) => batch = put(batch, &row)?,
            // Stable again: a recovery is PUT at this place, beside its rest row. It ends every health rest of the
            // offer that counted toward it, at this place, above it and inside it, on every machine; nothing is deleted.
            AfterAnswer::Recovered => {
                let row = Cooldown { offer: asked.offer.clone(), until: now, why: CooldownWhy::Recovered, strikes: 0, answers: 0, first_answer_at: None, probe_since: None };
                batch = batch.put(Draft::in_form(recovered_key(&asked.offer, &act.cx.place), kinds::COOLDOWN, act.cx.place, &row).map_err(|_| unreadable("the cooldown row"))?);
            }
            AfterAnswer::Keep => {}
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
    answered(answer, batch)
}
