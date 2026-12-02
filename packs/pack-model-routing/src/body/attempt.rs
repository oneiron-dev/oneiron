//! One attempt at one offer: the request handed to the ONE filler the offer's provider names, its answer, and the
//! offer's cooldown row. Nothing here sends again: a next offer is another act of this verb.
//!
//! THE PAID PATH IS CLOSED: a paid request cannot be sent and answered inside its act yet, so the two paid attempt
//! verbs refuse before anything is read or sent, and the Gate gives the hold of the refused act back. The pack's
//! notes list what the paid attempt must do when the core carries it.

use super::catalogue::{ATTESTED_ROUTE, cooldown_key, recovered_key};
use super::{Act, bounded_name, encode, read, read_with_last_flag, unreadable};
use crate::call_deadline::CallDeadline;
use crate::cooldown::{self, AfterAnswer};
use crate::forms::{AttemptAnswered, AttemptAsked, Bound, Cooldown, CooldownWhy, Failure, FailureClass, Finish, Locality, ModelLimits, OffersAsked, Route, SlotAnswer, SlotRequest, Terminal, Unable, bounds, raw_control_needs, raw_controls_admitted, wire_params};
use crate::{kinds, port, verbs, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft};
use core_pack_api::{ActInput, Answer, BoundEnvelope, InnerCall, PortAnswer, PortCall};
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

/// The refusal of a run of an attempt that starts no request and cannot say that none left. A body is not told whether
/// it runs for the first time or again after it waited on its filler's held entry; it reads it from its kept binding
/// (withheld, or of an earlier moment than this run), and after a wait the fill HAS run: so such a run never says
/// "nothing is sent". The walk hands on to no other offer after this word.
fn not_confirmed(what: &str) -> Refusal {
    Refusal::new(words::NOT_CONFIRMED, format!("{what}: this run starts no request; a request this attempt waited on before may have left, and nothing is sent again"))
}

pub(super) fn attempt(act: &Act<'_>) -> Result<Answer, Refusal> {
    let asked: AttemptAsked = read_with_last_flag(&act.input.args, "the attempt")?;
    super::walk::check(&asked.call)?;
    bounded_name(&asked.offer, "the offer's name")?;
    if act.name == &verbs::ATTEMPT_PAID || act.name == &verbs::ATTEMPT_PAID_UNKEPT {
        return Err(Refusal::new(words::PAID_NOT_CARRIED, format!("a paid request cannot be sent and answered inside its act yet: nothing is sent and nothing stays held; {} tries an offer that is free or paid by a plan", verbs::ATTEMPT_FREE)));
    }
    let (now, health) = (act.cx.at, act.health_bounds());
    let deadline = CallDeadline::of_caller(asked.call.deadline);
    let catalogue = act.catalogue();
    // It binds again itself: the caller's word that an offer is bound to the role is not taken. The binding is a
    // nested `model.bind` of its own, kept by the Gate with this act: an attempt that waited on a held fill and runs
    // again decides as its first run did, so an offer that began to rest during the hold does not lose the answer
    // of the request that was sent. The kept binding carries the moment of the first run.
    let (able, unable, bound_at): (Vec<String>, _, Option<Moment>) = match act.core.call_verb(&verbs::BIND, &ActInput { args: encode(&OffersAsked { bind: asked.call.bind.clone(), kind: asked.kind }), ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => {
            let bound: Bound = read(&bytes, "the binding")?;
            (bound.offers.able.into_iter().map(|able| able.offer).collect(), bound.offers.unable, Some(bound.at))
        }
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        // The kept binding is withheld (a row it read was erased since): the rows as they stand now decide. This act
        // RAN BEFORE, so an offer the rows now pass over is no leave to try another: its request may have left.
        InnerCall::DoneNotAtHand(_) => {
            let binding = act.binding(&catalogue, &asked.call.bind, asked.kind).ok_or_else(|| not_confirmed("the role this attempt was bound under is bound to no offer any more"))?;
            (binding.able, binding.unable, None)
        }
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    // The one deadline of the call binds every attempt (old `ladder/sends.rs`: checked before each send): no request
    // is STARTED past it. It is tested against the moment of the bind. Past it at the bind: the first run ended here
    // and started no fill, so the timeout's word is true at every run. Passed SINCE the bind: this is a run again
    // of an attempt that waited, its fill may have run, and the fill is asked for FIRST (`late`, below). A run again
    // whose binding is withheld has no moment to test: it starts nothing and says what it cannot know.
    match bound_at {
        Some(at) if deadline.expired(at) => return Err(Refusal::new(FailureClass::Timeout.word(), "the call's deadline had passed when this attempt was bound: no request was started")),
        None if deadline.expired(now) => return Err(not_confirmed("the call's deadline has passed")),
        _ => {}
    }
    let late = deadline.expired(now);
    // A run again that this body can tell: its kept binding is withheld, or is of an earlier moment than this run.
    let (rebound, ran_before) = (bound_at.is_none(), bound_at.is_none_or(|at| at < now));
    // An offer marked as an outside agent is among those passed over for every walk, and for that reason alone: an
    // attempt of a caller's own names it, so it is served. A RUNG OF A WALK is not: the walk's binding may be from
    // before the mark (it waited on an earlier rung), and this attempt's own binding is of the moment of the rung.
    let passed = unable.iter().find(|passed| passed.offer == asked.offer).map(|passed| &passed.why);
    let marked_rung = passed == Some(&Unable::OutsideAgent) && asked.rung_of_walk;
    let not_bound = !able.contains(&asked.offer) && passed != Some(&Unable::OutsideAgent);
    // FIRST, before any word a walk hands on for: a run whose kept binding is withheld RAN BEFORE, and the rows as
    // they stand now are no proof that its fill was not started. It says so, and no next offer is tried. (A kept
    // binding decides as the first run did: a word it gives below was the first run's end, before any fill.)
    if rebound && (marked_rung || not_bound) {
        return Err(not_confirmed("the offer cannot be tried by the rows as they stand now"));
    }
    if marked_rung {
        return Err(Refusal::new(words::OFFER_OUTSIDE_AGENT, "this offer is marked as an outside agent: a walk hands it no call, and nothing is sent"));
    }
    if not_bound {
        return Err(match passed {
            Some(Unable::Cooling { until, .. }) => Refusal::new(words::OFFER_COOLING, format!("this offer rests until {} ms; {} puts it back", until.0, verbs::COOLDOWN_CLEAR)),
            Some(Unable::PaidNotCarried) => Refusal::new(words::OFFER_PAID_BY_USE, format!("this offer is paid by use, and a paid request cannot be sent and answered inside its act yet ({})", words::PAID_NOT_CARRIED)),
            _ => Refusal::new(words::OFFER_NOT_BOUND, "this offer is not among those the caller's role is bound to here"),
        });
    }
    // The rows as they stand now: a binding kept from before a hold may name an offer whose row, whose provider's
    // row or whose codec has gone since. A binding of this same run names none of those (it read the same rows), so
    // each of the three is met only by a run AFTER a wait: the fill may have run.
    let gone = || not_confirmed("the offer's row or its provider's does not stand here any more");
    let offer = catalogue.offers.get(&asked.offer).ok_or_else(gone)?;
    let provider = catalogue.providers.get(&offer.provider).ok_or_else(gone)?;
    let (Some(locality), Some(codec)) = (catalogue.locality(offer), provider.codecs.get(&asked.kind)) else {
        return Err(not_confirmed("this offer's provider names no codec for this kind of call any more"));
    };
    // Off the record: only a filler that said of its own entry that the Gate keeps no answer of it is asked (the
    // port's contract, `SlotDescribed::serve_keeps_no_answer`, as its last report here has it). Every other filler
    // would leave the model's words in a kept answer: it is not called.
    let unkept = act.name == &verbs::ATTEMPT_FREE_UNKEPT || act.name == &verbs::ATTEMPT_PAID_UNKEPT;
    if unkept && !catalogue.here.get(&provider.filler).is_some_and(|here| here.serve_keeps_no_answer) {
        // The filler's report is read as it stands NOW. On a run again the first run read an earlier one and may have
        // started its fill: the word below would let a walk try the next offer after a request had left.
        if ran_before {
            return Err(not_confirmed("the filler of this offer does not say any more that its entry keeps no answer"));
        }
        return Err(Refusal::new(words::ANSWER_KEPT, format!("the filler of this offer has not said that its entry keeps no answer ({} asks it): a call off the record is not handed to it", verbs::HERE_REPORT)));
    }
    // EVERY fill is bound to the offer's own row, at the version this act read: a change, a remove or an erase of
    // the offer ends a held fill refused.
    let (bound_row, revision) = act.offer_row(&asked.offer).ok_or_else(gone)?;
    let envelope = BoundEnvelope::of_row(bound_row, revision, act.cx.actor.id);
    // The offer's rest as this act counts it, whatever place's row carries it: a rest written above this place
    // binds an act here that has no row of its own (old `cooldown/offer_core.rs`: one state an offer). On probation
    // this attempt is the offer's one probe: the Gate runs one act at a time on a machine, and the request and its
    // answer are inside this act.
    let earlier = catalogue.cooldowns.get(&asked.offer);
    let route = Route { provider: provider.name.clone(), codec: codec.clone(), host: provider.host.clone(), base_path: provider.base_path.clone(), login: provider.login };
    let AttemptAsked { kind, call, .. } = asked.clone();
    let limits = ModelLimits { provider_max_output_tokens: provider.max_output_tokens, ..catalogue.models.get(&offer.model).map(ModelLimits::of).unwrap_or_default() };
    // No route is attested: the parameters kept for an own server are stripped for every filler.
    let params = wire_params(&call.params, ATTESTED_ROUTE.unwrap_or(Locality::ThirdParty)).unwrap_or_default();
    let answered = |answer: SlotAnswer, batch: Batch| Ok(Answer { output: encode(&AttemptAnswered { answer, model: offer.model.clone(), locality, cost: None, attempt: act.cx.act }), batch, ..Answer::default() });
    // A raw spelling of a typed control needs the ability the typed field needs (old `admit_raw_controls`): a
    // parameter this model's row does not admit fails the request before the filler is called.
    let lacks = |ability| !catalogue.models.get(&offer.model).is_some_and(|model| model.abilities.contains(&ability));
    if let Some((name, _)) = params.iter().find(|(name, value)| raw_control_needs(name, value).is_some_and(lacks)) {
        // The model's row is read as it stands NOW: on a run again the first run may have started its fill.
        if ran_before {
            return Err(not_confirmed("a parameter of the call is not admitted by the model's row as it stands now"));
        }
        let shown: String = name.chars().take(bounds::NAME_BYTES / 4).collect();
        return answered(failed(FailureClass::Unsupported, &shown), Batch::new());
    }
    let request = SlotRequest { kind, model: offer.wire_model.clone(), route, messages: call.messages, tools: call.tools, params, provider_options: BTreeMap::new(), schema: call.schema, deadline: call.deadline, limits, voice: call.voice, raw_controls: raw_controls_admitted(&limits) };
    let answer = match act.core.call_port(&PortCall::new(port::SLOT, port::SERVE).filled_by(provider.filler.clone()), &encode(&request), Some(&envelope)) {
        PortAnswer::Answered(bytes) => match postcard::from_bytes::<SlotAnswer>(&bytes) {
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
        // The person asked said no: the filler's entry did not run, nothing was sent, and the no is the caller's to
        // read as it is. No rest is counted against the offer.
        PortAnswer::Refused(refusal) if refusal.word.as_str() == ASK_DENIED => return Err(refusal),
        // The row the fill was bound to is gone or was changed while it was held: it was not done.
        PortAnswer::Refused(refusal) if refusal.word.as_str() == "gate.envelope_changed" => return Err(Refusal::new(words::OFFER_CHANGED, "the offer was changed or erased while its filler's entry was held: nothing was sent under the old request")),
        // The filler's act was refused: only a word of the Gate from before its entry proves that nothing left.
        PortAnswer::Refused(refusal) => failed(FailureClass::of_refused_fill(refusal.word.as_str()), refusal.word.as_str()),
        // The filler was asked before in this act and its answer is not at hand.
        _ => return Err(Refusal::new(words::NOT_CONFIRMED, "the filler was asked before and its answer is not at hand: nothing is sent again")),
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
    // No cost is read back: only a paid attempt has one, and the paid path is closed.
    answered(answer, batch)
}
