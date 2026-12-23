//! The issuer's side of a rented box: a proposal the placing loop wrote, one exact offer of a provider, and this
//! machine as the issuer of the line that pays. [`admit`] reserves the offer's whole maximum under the signed limits
//! in force and then makes the `gpu.box.rent` call under that very reservation, as the ticket's carrier for its lead.
//!
//! It decides nothing the Gate or the pack decides. It brings them the two facts neither reads alone, which signed
//! limits stand and what was reserved, and it brings back a reservation nothing was sent under. It declares no verb,
//! signs for nobody and sends nothing: the create leaves with a later tick, once the claim is in the store.

use crate::Host;
use crate::native_job::{attempt_key_for, order_id_for_ticket};
use crate::outside::local_scope::{StoredBinding, gpu_part, line_usage};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::effect::IntentOutcome;
use core_gate::effect::rows::read_intent;
use core_gate::meter::{End, Lease, Mode, Quote, Restriction, Scope as MeterScope, Stage};
use core_gate::types::{CallAnswer, CallId, CallReq, HeldId, Times};
use core_line::{HeldFor, HoldId, HoldRequest, IssuerRequest, LineId, LineRow, UnitClass};
use core_machine::MachineId;
use core_pack_api::ActInput;
use core_pack_api::decls::grant::Holder;
use core_people::{Challenge, PersonId, Presented};
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use pack_budget_presets::{kinds::TABLE_LIMITS, limits_snapshot, policy};
use pack_gpu_jobs::forms::all_in::{self, Offer};
use pack_gpu_jobs::forms::{BoundOrder, BoxQuote, ClaimRow, ClaimState, RentArgs, Rental};
use pack_gpu_jobs::{kinds, verbs, words};
use serde::Serialize;
use std::collections::BTreeMap;

const METER_UNAVAILABLE: Name = Name::new("gate.meter_unavailable");
const METER_NO_ROOM: Name = Name::new("gate.meter_no_room");
const NOT_SENT: Purpose = Purpose::new("host.rental.not_sent");

/// The carrier's own answer to a challenge of this host: his key never comes here.
pub type Proves<'a> = &'a dyn Fn(&Challenge) -> Presented;

/// An attempt, the box that has it or would have it, and the reservation the box is paid from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// The key the attempt's workload is launched under.
    pub key: Id,
    /// The key the provider knows the box by.
    pub box_id: Id,
    pub lease: Lease,
}

/// What became of an offer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Admitted {
    /// The box has the attempt and no home takes it. Its create leaves with a later tick.
    Claimed(Attempt),
    /// The rent waits for an answer in Check-in, with its reservation. Nobody has the attempt: a home that is free
    /// first takes it, and every condition is read again when the answer comes.
    Asked { held: HeldId, attempt: Attempt },
    /// The order stays held for `why`, which is about this account alone. No other account is tried.
    Held {
        why: Refusal,
        provider: Name,
        account: Id,
    },
}

fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

fn unavailable(why: &str) -> Refusal {
    Refusal::new(METER_UNAVAILABLE, why)
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a rental's forms are plain data")
}

/// The provider's exact offer for an attempt a box is proposed for, read with `gpu.box.quote`.
pub fn quote(
    host: &mut Host,
    bound: &BoundOrder,
    args: &RentArgs,
    prove: Proves<'_>,
) -> Result<Offer, Refusal> {
    let input = ActInput {
        args: encode(args),
        ..ActInput::default()
    }
    .encode();
    let now = host.clock.now().recording.0.to_le_bytes();
    let call = CallId::of(&[b"gpu.box.quote", &input, &now]);
    let presented = prove(&host.challenge(call));
    let answered = host.call(CallReq {
        call,
        verb: verbs::BOX_QUOTE,
        input,
        presented,
        for_whom: Some(Holder::person(PersonId(bound.ticket.target.lead))),
        place: bound.ticket.target.place,
    });
    let unread = || refuse(words::RENT_TERMS_CHANGED, "the quote holds no exact offer");
    match answered {
        CallAnswer::Done { output, .. } => {
            let read: (BoxQuote, Offer) = postcard::from_bytes(&output).map_err(|_| unread())?;
            (encode(&read) == output)
                .then_some(read.1)
                .ok_or_else(unread)
        }
        CallAnswer::Refused { refusal, .. } => Err(refusal),
        CallAnswer::Held { .. } => Err(unread()),
    }
}

/// Takes attempt `n` of `bound` for a box at exactly `offer`, or says why the order stays held. Asked again with the
/// same offer it answers the same attempt and reserves nothing more. A changed offer, a cheaper one too, is not the
/// one that was authorised: what was reserved for the earlier one goes back, and the changed one is authorised under
/// the next round the loop proposes. Whoever was answered anything but `Held` asks again until the box is made or the
/// answer is `Held`: that is when a reservation nothing was sent under, for a question a home overtook, a proposal
/// that was taken back or went with its wait or its order, or a create that did not leave or did not take, goes back.
pub fn admit(
    host: &mut Host,
    bound: &BoundOrder,
    n: u16,
    offer: &Offer,
    prove: Proves<'_>,
) -> Admitted {
    take(host, bound, n, offer, prove).unwrap_or_else(|why| Admitted::Held {
        why,
        provider: offer.pack.clone(),
        account: offer.ask.rent.account,
    })
}

fn take(
    host: &mut Host,
    bound: &BoundOrder,
    n: u16,
    offer: &Offer,
    prove: Proves<'_>,
) -> Result<Admitted, Refusal> {
    host.speakers_now();
    let times = host.clock.now();
    let view = host.gate.store_snapshot();
    let order = standing(&view, bound)?;
    let claim: Option<ClaimRow> = view
        .get(&ClaimRow::key(order, n))
        .and_then(|row| row.read_in_form().ok());
    let rent = &offer.ask.rent;
    let effect_of = |round| all_in::create_effect(order, n, round, &offer.pack, rent.account);
    // Nothing stays reserved under a round no box is proposed under, whatever is answered below and whatever the signed
    // limits say by now: each one before a proposal's own, and the last one too once the proposal was taken back, the
    // claim is gone or somebody has the attempt.
    let over = match &claim {
        Some(claim) if claim.state == ClaimState::Proposed => claim.round.saturating_sub(1),
        _ => ClaimRow::last_round(&view, order, n),
    };
    for round in 1..=over {
        if let Some(reading) = host.gate.read_metered(effect_of(round), times)? {
            give_back(host, &reading.admission.lease, times)?;
        }
    }
    let claim = claim.ok_or_else(|| {
        refuse(
            words::INVALID_BINDING,
            "no box is proposed for this attempt",
        )
    })?;
    if let ClaimState::Rented(rental) = &claim.state {
        let attempt = kept(rental);
        if give_back(host, &attempt.lease, times)? {
            return Err(refuse(
                words::RENT_TERMS_CHANGED,
                "the create of the box never left: a home or the next round takes the attempt",
            ));
        }
        return (rental.offer == *offer && !rental.stopped)
            .then_some(Admitted::Claimed(attempt))
            .ok_or_else(|| refuse(words::BOX_STANDS, "a box has the attempt"));
    }

    let args = RentArgs {
        order,
        n,
        provider: offer.pack.clone(),
        account: rent.account,
        class: rent.class.clone(),
        region: rent.region.clone(),
    };
    if claim.state != ClaimState::Proposed {
        // The pack says why none is proposed.
        let why = self::quote(host, bound, &args, prove).err();
        return Err(why.unwrap_or_else(|| {
            refuse(
                words::RENT_TERMS_CHANGED,
                "the proposal changed while it was read",
            )
        }));
    }
    let effect = effect_of(claim.round);
    // Read again: what an earlier round held may have gone back just now, and counts against no limit any more.
    let view = host.gate.store_snapshot();
    let line = paying_line(host, &view, bound, offer)?;
    let input = ActInput {
        payer: Some(line.line.0),
        amount: Some(offer.maximum),
        args: [encode(&args), encode(offer)].concat(),
        ..ActInput::default()
    }
    .encode();
    // The call is the offer's own: asked again it is the same act, and another offer is another one.
    let call = CallId::of(&[b"gpu.box.rent", effect.as_bytes(), &input]);
    let quote = Quote {
        request: IssuerRequest {
            issuer: MachineId(host.gate.machine()),
            generation: line.generation,
            hold: HoldRequest {
                line: line.line,
                amount: offer.maximum,
                unit: line.unit.clone(),
                held_for: HeldFor::Act(call.0),
            },
        },
        effect,
        client: MachineId(host.gate.machine()),
        person: bound.ticket.target.lead,
        provider: args.provider.to_string(),
        account: args.account.to_hex(),
        parents: Vec::new(),
        mode: Mode::Measured,
        // The maximum is one price for everything the box bills until its disk is let go, never a rate by the second.
        quantum_ms: offer.custody_until.0.saturating_sub(offer.read_at.0).max(1),
        units: offer.maximum,
        restrictions: signed_limits(&view, &line, bound, offer, effect, times.authority)?,
    };
    let req = CallReq {
        call,
        verb: verbs::BOX_RENT,
        input,
        presented: prove(&host.gate.challenge_for(call, times)),
        for_whom: Some(Holder::person(PersonId(bound.ticket.target.lead))),
        place: bound.ticket.target.place,
    };
    let admission = match host.gate.reserve_metered(&req, &quote, times) {
        Ok(admission) => admission,
        Err(no_room) if no_room.word == METER_NO_ROOM => {
            let account = format!("{}/{}", args.provider, quote.account);
            let why = format!("the box's maximum does not fit a limit of {account}");
            return Err(refuse(words::RENTED_CAP_REACHED, why));
        }
        Err(other) => {
            let Some(earlier) = host.gate.read_metered(effect, times)? else {
                return Err(other);
            };
            // Whoever gives it back is the carrier of a proposal that stands: the pack and the Gate say so again.
            self::quote(host, bound, &args, prove)?;
            give_back(host, &earlier.admission.lease, times)?;
            return Err(refuse(
                words::RENT_TERMS_CHANGED,
                "an earlier offer's reservation went back: this one waits for the next round",
            ));
        }
    };
    let attempt = Attempt {
        key: attempt_key_for(order, n),
        box_id: all_in::box_of(order, n, claim.round),
        lease: admission.lease.clone(),
    };
    match host.gate.call_metered(req, &quote, &admission, times) {
        CallAnswer::Done { .. } => Ok(Admitted::Claimed(attempt)),
        CallAnswer::Held { held, .. } => Ok(Admitted::Asked { held, attempt }),
        CallAnswer::Refused { refusal, .. } => {
            give_back(host, &admission.lease, times)?;
            Err(refusal)
        }
    }
}

fn kept(rental: &Rental) -> Attempt {
    let lease = &rental.lease;
    Attempt {
        key: rental.attempt,
        box_id: rental.box_id,
        lease: Lease {
            line: LineId(lease.line),
            generation: lease.generation,
            hold: HoldId(lease.hold),
            take: lease.take,
            effect: lease.effect,
        },
    }
}

/// The order of `bound`, when this machine's store holds the same ticket under the same authority, and placed.
fn standing(view: &dyn View, bound: &BoundOrder) -> Result<Id, Refusal> {
    let order = order_id_for_ticket(&bound.ticket);
    view.get(&gpu_part(kinds::BINDING, order, &[]))
        .and_then(|row| row.read_in_form::<StoredBinding>().ok())
        .filter(|kept| {
            kept.placed && kept.ticket == bound.ticket && kept.authorised_by == bound.authorised_by
        })
        .map(|_| order)
        .ok_or_else(|| {
            refuse(
                words::INVALID_BINDING,
                "no such authorised order is placed here",
            )
        })
}

/// The line the lead named for a rent, when this machine is the one that counts it.
fn paying_line(
    host: &Host,
    view: &dyn View,
    bound: &BoundOrder,
    offer: &Offer,
) -> Result<LineRow, Refusal> {
    let named = bound.ticket.order.rent_from.ok_or_else(|| {
        refuse(
            words::NOT_THE_ORDERS_LINE,
            "the order names no line to rent from: it never rents",
        )
    })?;
    let line = core_line::read_line(view, &LineId(named))
        .filter(|line| line.issuer == MachineId(host.gate.machine()))
        .filter(|line| line.unit.class != UnitClass::ComputeSeconds)
        .ok_or_else(|| unavailable("this machine counts no such line for a rented box"))?;
    if line.unit.name != offer.ask.currency {
        return Err(refuse(
            words::RENT_TERMS_CHANGED,
            "the offer is in another unit than the line that pays",
        ));
    }
    Ok(line)
}

/// Each signed limit in force for this lead at this account, as the Gate's meter keeps it: its row, the version read
/// and its cap. The policy judges the whole maximum over the run it is for. What it leaves is the cap where that is
/// too little, so the issuer itself refuses the draw and keeps that it did.
fn signed_limits(
    view: &dyn View,
    line: &LineRow,
    bound: &BoundOrder,
    offer: &Offer,
    effect: Id,
    now: Moment,
) -> Result<Vec<Restriction>, Refusal> {
    let account = offer.ask.rent.account.to_hex();
    let scope = policy::Scope {
        line: policy::LineKey {
            provider: offer.pack.to_string(),
            payer: line.payer,
            class: match line.unit.class {
                UnitClass::Cash => policy::Class::Cash,
                UnitClass::Credit => policy::Class::Credit,
                UnitClass::ComputeSeconds => policy::Class::ComputeSeconds,
            },
            unit: line.unit.name.clone(),
        },
        place: bound.ticket.target.place,
        account: Some(account.clone()),
        person: Some(bound.ticket.target.lead),
        tree: None,
        project: None,
        purpose: None,
    };
    // A hold on the line that names no account is counted at this one.
    let at_account = |quote: Option<&Quote>| {
        Some(quote.map_or_else(|| account.clone(), |quote| quote.account.clone()))
    };
    let (mut usage, _) = line_usage(view, &scope.place, line, &scope.line, at_account);
    usage.retain(|used| used.key != effect);
    let query = policy::Query {
        scope,
        ancestors: Vec::new(),
        at: now,
        line_cap: None,
        duration_ms: offer.ask.span,
        price: policy::Tariff {
            quantum_ms: offer.ask.span,
            units: offer.maximum,
        },
        usage,
    };
    let shown = limits_snapshot(view)
        .and_then(|signed| {
            policy::show(&signed, &query).map_err(|_| unavailable("the signed limits do not read"))
        })
        .map_err(|_| unavailable("the signed limits cannot be evaluated"))?;
    let mut in_force = shown
        .effective
        .iter()
        .flat_map(|entry| &entry.change.limits);
    if !in_force
        .clone()
        .any(|limit| limit.kind == policy::Kind::Authority)
    {
        return Err(unavailable(
            "no signed limit gives authority over this account",
        ));
    }
    if in_force.any(|limit| limit.kind == policy::Kind::Pause) {
        return Err(unavailable("a signed limit pauses this account"));
    }
    let left = shown.room.filter(|left| shown.quote > *left);
    if shown.slots_left == Some(0) {
        let why = "every slot of a signed limit is taken";
        return Err(refuse(words::RENTED_CAP_REACHED, why));
    }
    if !shown.allowed && left.is_none() {
        return Err(unavailable("a signed price ceiling refuses the maximum"));
    }

    let rows: BTreeMap<Id, (RowKey, Id)> = view
        .scan(&TABLE_LIMITS, &[])
        .into_iter()
        .filter_map(|(key, row)| {
            let entry: policy::Entry = row.read_in_form().ok()?;
            let key = RowKey::new(TABLE_LIMITS, key);
            Some((entry.signed.act, (key, row.version())))
        })
        .collect();
    let mut restrictions = Vec::new();
    for entry in &shown.effective {
        let (row, version) = rows
            .get(&entry.signed.act)
            .ok_or_else(|| unavailable("a signed limit in force has no row"))?;
        for limit in &entry.change.limits {
            if !matches!(limit.kind, policy::Kind::Authority | policy::Kind::Ceiling) {
                continue;
            }
            // The meter counts by one of the two: a limit of a person at an account counts all of that person's.
            let scope = match (limit.scope.person, &limit.scope.account) {
                (Some(person), _) => MeterScope::Person(person),
                (None, Some(_)) => MeterScope::Account,
                (None, None) => MeterScope::Provider,
            };
            restrictions.push(Restriction {
                scope,
                row: row.clone(),
                version: *version,
                cap: left.map_or(limit.cap, |left| left.min(limit.cap)),
            });
        }
    }
    Ok(restrictions)
}

/// Gives a reservation back when nothing was sent under it, and answers whether it is back: no request was written,
/// or the Gate itself recorded of the one that was that it did not leave. Any other may have left, and an unknown
/// send keeps its exposure.
fn give_back(host: &mut Host, lease: &Lease, times: Times) -> Result<bool, Refusal> {
    let Some(reading) = host.gate.read_metered(lease.effect, times)? else {
        return Ok(false);
    };
    if reading.stage == Stage::Returned {
        return Ok(true);
    }
    let view = host.gate.store_snapshot();
    let mut unsent = matches!(reading.stage, Stage::Held | Stage::Unknown);
    for (key, _) in &reading.intents {
        let outcome = read_intent(&view, key)?.and_then(|row| row.outcome);
        unsent &= matches!(outcome, Some(IntentOutcome::Failed { .. }));
    }
    if unsent {
        let evidence = Id::of(
            NOT_SENT,
            &[lease.effect.as_bytes(), lease.hold.0.as_bytes()],
        );
        host.gate
            .finish_metered(lease, &End::NotSent { evidence }, times)?;
    }
    Ok(unsent)
}
