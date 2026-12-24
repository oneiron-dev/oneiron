//! The issuer's side of a rented box: a proposal the placing loop wrote, one exact offer of a provider, and this
//! machine as the issuer of the line that pays. [`admit`] reserves the offer's whole maximum under the signed limits
//! in force and then makes the `gpu.box.rent` call under that very reservation, as the ticket's carrier for its lead.
//!
//! It decides nothing the Gate or the pack decides. It brings them the two facts neither reads alone, which signed
//! limits stand and what was reserved, and it brings back a reservation nothing was sent under. It declares no verb,
//! signs for nobody and sends nothing: the create leaves with a later tick, once the claim is in the store.
//!
//! Once a box is over [`settle`] says what it cost. [`ledger`] is one read of a project's rents: what was offered,
//! reserved and spent, when and why each ended, and what they come to against the signed limits.

use crate::Host;
use crate::native_job::{attempt_key_for, order_id_for_ticket};
use crate::outside::local_scope::{StoredBinding, gpu_part, line_usage};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::core_body::part_b::line::{self, LineArgs, LineSeen};
use core_gate::effect::IntentOutcome;
use core_gate::effect::rows::read_intent;
use core_gate::meter::{End, Lease, Mode, Quote, Restriction, Scope as MeterScope, Stage};
use core_gate::types::{CallAnswer, CallId, CallReq, HeldId, Times};
use core_line::{
    HeldFor, HoldId, HoldRequest, HoldStage, IssuerRequest, LineId, LineRow, UnitClass,
};
use core_machine::MachineId;
use core_pack_api::ActInput;
use core_pack_api::decls::grant::Holder;
use core_people::{Challenge, PersonId, Presented};
use core_rows::scope::{Moment, Place};
use core_rows::store::{RowKey, View};
use pack_budget_presets::{self as budget, kinds::TABLE_LIMITS, limits_snapshot, policy};
use pack_gpu_jobs::fleet::boxes::{BoxPage, BoxSeen, HISTORY, HistoryAsk, Loss};
use pack_gpu_jobs::forms::all_in::{self, Offer};
use pack_gpu_jobs::forms::{
    AttemptRow, BoundOrder, BoxQuote, BoxRow, BoxState, ClaimRow, ClaimState, PlacementRow,
    RentArgs, Rental,
};
use pack_gpu_jobs::{kinds, verbs, words};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

const METER_UNAVAILABLE: Name = Name::new("gate.meter_unavailable");
const METER_NO_ROOM: Name = Name::new("gate.meter_no_room");
const NOT_SENT: Purpose = Purpose::new("host.rental.not_sent");
const OVER: Purpose = Purpose::new("host.rental.over");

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

/// One rent of a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rent {
    pub box_id: Id,
    /// The attempt the box is for.
    pub order: Id,
    pub n: u16,
    pub provider: Name,
    pub account: Id,
    /// The line that pays.
    pub line: Id,
    /// What stays of the offer it was taken at: the most everything of the box may bill, the end its provider keeps by
    /// itself, and until when its disk is paid for inside that maximum.
    pub maximum: u64,
    pub ends_at: Moment,
    pub custody_until: Option<Moment>,
    /// The offer itself. `None` for a box no claim paid for, and once another claim has the attempt: a box that ran
    /// nothing gives it back.
    pub offer: Option<Offer>,
    pub start: Option<Moment>,
    /// `None` while the box stands.
    pub end: Option<Ending>,
    /// What the line held for it: nothing, once that went back.
    pub reserved: u64,
    /// What the line spent for it. `None` until the rent is settled: all that is reserved counts for it till then.
    pub spent: Option<u64>,
}

/// When and why a rent ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ending {
    pub at: Moment,
    /// Who ended the box, as far as somebody said so.
    pub by: Loss,
    /// The word its attempt ended with, or `gpu.never_started`: nothing ran on it, and its card was not used.
    pub why: Name,
}

/// What the rents of a project at one account come to on one line, against the signed limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counted {
    pub provider: Name,
    pub account: Id,
    pub line: Id,
    /// What was spent for the rents that are settled, with what is reserved for the others.
    pub sum: u64,
    /// The least cap of the signed limits in force there for the whole project; `None`: none is.
    pub limit: Option<u64>,
    /// What those limits leave, with all they count: a limit of a wider place counts the rents of others too.
    pub left: Option<u64>,
}

/// The rents of one project, in the order they began.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ledger {
    pub rents: Vec<Rent>,
    pub counted: Vec<Counted>,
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

fn read<T: Serialize + DeserializeOwned>(view: &dyn View, key: &RowKey) -> Option<T> {
    view.get(key).and_then(|row| row.read_in_form().ok())
}

/// What `verb` answers whoever proves the call, for himself or for the person he carries. An answer that waits in
/// Check-in, or that has another form, is none.
fn answered<T: Serialize + DeserializeOwned>(
    host: &mut Host,
    (verb, args): (Name, &impl Serialize),
    for_whom: Option<Holder>,
    place: Place,
    prove: Proves<'_>,
) -> Result<Option<T>, Refusal> {
    let input = ActInput {
        args: encode(args),
        ..ActInput::default()
    }
    .encode();
    let now = host.clock.now().recording.0.to_le_bytes();
    let call = CallId::of(&[verb.as_str().as_bytes(), &input, &now]);
    let presented = prove(&host.challenge(call));
    let answered = host.call(CallReq {
        call,
        verb,
        input,
        presented,
        for_whom,
        place,
    });
    match answered {
        CallAnswer::Done { output, .. } => {
            let read: Option<T> = postcard::from_bytes(&output).ok();
            Ok(read.filter(|read| encode(read) == output))
        }
        CallAnswer::Refused { refusal, .. } => Err(refusal),
        CallAnswer::Held { .. } => Ok(None),
    }
}

/// The provider's exact offer for an attempt a box is proposed for, read with `gpu.box.quote`.
pub fn quote(
    host: &mut Host,
    bound: &BoundOrder,
    args: &RentArgs,
    prove: Proves<'_>,
) -> Result<Offer, Refusal> {
    let target = &bound.ticket.target;
    let lead = Some(Holder::person(PersonId(target.lead)));
    let asked = (verbs::BOX_QUOTE, args);
    let read: Option<(BoxQuote, Offer)> = answered(host, asked, lead, target.place, prove)?;
    let unread = || refuse(words::RENT_TERMS_CHANGED, "the quote holds no exact offer");
    read.map(|read| read.1).ok_or_else(unread)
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
    // Nothing stays reserved under a round no box was made or is proposed under, whatever is answered below and whatever
    // the signed limits say by now: each one before a proposal's own, and the last one too once the proposal was taken
    // back, the claim is gone or somebody has the attempt.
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
    let (restrictions, over) = signed_limits(&view, &line, bound, offer, effect, times.authority)?;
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
        restrictions,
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
            return Err(refuse(words::RENTED_CAP_REACHED, over));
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

/// Settles what was reserved for a box once the box is over: it went, or its provider took it away. `billed` is what
/// the provider billed for all of it, where it says so, and what was reserved above that goes back. Without it the whole
/// maximum is spent, since an offer is one price for everything its box bills until the disk is let go. Nothing more is
/// ever drawn under that reservation. Answers what was spent, the first answer again when it is asked again: `None`
/// while the box stands, and for one that was never made or that no claim paid for.
pub fn settle(host: &mut Host, box_id: Id, billed: Option<u64>) -> Result<Option<u64>, Refusal> {
    let times = host.clock.now();
    let view = host.gate.store_snapshot();
    let row: Option<BoxRow> = read(&view, &RowKey::by_id(kinds::BOX, box_id));
    let paid = |row: &BoxRow| is_over(row) && row.up_told == Some(true) && row.hold.is_some();
    let Some(row) = row.filter(paid) else {
        return Ok(None);
    };
    let mut rounds = 1..=ClaimRow::last_round(&view, row.order, row.n);
    let Some(round) = rounds.find(|n| all_in::box_of(row.order, row.n, *n) == box_id) else {
        return Ok(None);
    };
    let effect = all_in::create_effect(row.order, row.n, round, &row.provider, row.account);
    let Some(reading) = host.gate.read_metered(effect, times)? else {
        return Ok(None);
    };
    match reading.stage {
        Stage::Settled => return Ok(Some(reading.hold.charged)),
        Stage::Returned => return Ok(None),
        Stage::Held | Stage::Intended | Stage::Unknown | Stage::Accepted => {}
    }
    let amount = billed.unwrap_or(row.quote);
    let end = End::Invoiced {
        evidence: Id::of(OVER, &[effect.as_bytes(), box_id.as_bytes()]),
        amount,
    };
    let lease = &reading.admission.lease;
    host.gate.finish_metered(lease, &end, times)?;
    Ok(Some(amount))
}

fn is_over(row: &BoxRow) -> bool {
    matches!(row.state, BoxState::Gone | BoxState::Lost)
}

/// The rents of the project at `place`, read once: each box there with its offer, its start and its end and what the
/// line says of it, and what they come to against the signed limits in force. Whoever proves the read is told nothing the
/// Gate does not tell him: it is refused to one who may not read the boxes there (`gpu.box.history`), the signed limits
/// (`budget.limits.read`) and each line that pays (`line.read`). A box whose create was not sent was never rented.
pub fn ledger(host: &mut Host, place: Place, prove: Proves<'_>) -> Result<Ledger, Refusal> {
    let limits = (budget::verbs::LIMITS_READ, &());
    let signed: Option<policy::Snapshot> = answered(host, limits, None, place, prove)?;
    signed.ok_or_else(|| unavailable("the signed limits were not read"))?;
    let mut boxes: Vec<BoxSeen> = Vec::new();
    let mut next = Some(0);
    while let Some(offset) = next {
        let ask = HistoryAsk {
            since: None,
            offset,
            limit: u32::MAX,
        };
        let page: Option<BoxPage> = answered(host, (HISTORY, &ask), None, place, prove)?;
        let page = page.ok_or_else(|| unavailable("the boxes of the project were not read"))?;
        let accounts = page.accounts.into_iter();
        boxes.extend(accounts.flat_map(|account| account.boxes));
        next = page.next;
    }
    let view = host.gate.store_snapshot();
    let mut rents: Vec<Rent> = boxes.iter().filter_map(|seen| rent(&view, seen)).collect();
    rents.sort_by_key(|rent| (rent.start, rent.box_id));
    let mut sums = BTreeMap::<(Name, Id, Id), u64>::new();
    for rent in &rents {
        let own = (rent.provider.clone(), rent.account, rent.line);
        let sum = sums.entry(own).or_default();
        *sum = sum.saturating_add(rent.spent.unwrap_or(rent.reserved));
    }
    let mut counted = Vec::new();
    for ((provider, account, line), sum) in sums {
        let pays = (line::READ, &LineArgs { line: LineId(line) });
        let pays: Option<LineSeen> = answered(host, pays, None, place, prove)?;
        let pays = pays.ok_or_else(|| unavailable("the line that pays a rent was not read"))?;
        let (at, now) = ((&provider, account), host.clock.now().authority);
        let (shown, _) = shown(&view, &pays.line, at, (place, None), (1, 1), None, now)?;
        counted.push(Counted {
            limit: least_cap(&shown),
            left: shown.room,
            provider,
            account,
            line,
            sum,
        });
    }
    Ok(Ledger { rents, counted })
}

fn rent(view: &dyn View, seen: &BoxSeen) -> Option<Rent> {
    let row: BoxRow = read(view, &RowKey::by_id(kinds::BOX, seen.key))?;
    if row.up_told == Some(false) {
        return None;
    }
    let hold = |id| core_line::read_hold_row(view, &HoldId(id));
    let (reserved, spent) = match row.hold.map(hold) {
        // A rent no claim paid for spent its amount with the act.
        None => (row.quote, Some(row.quote)),
        Some(Some(hold)) => match hold.stage {
            HoldStage::Spent => (row.quote, Some(hold.charged)),
            HoldStage::GivenBack | HoldStage::WrittenOff => (0, None),
            _ => (row.quote, None),
        },
        Some(None) => (row.quote, None),
    };
    let claim: Option<ClaimRow> = read(view, &ClaimRow::key(row.order, row.n));
    let offer = claim.and_then(|claim| match claim.state {
        ClaimState::Rented(rental) if rental.box_id == seen.key => Some(rental.offer),
        _ => None,
    });
    let numbered = |kind| gpu_part(kind, row.order, &row.n.to_be_bytes());
    let attempt: Option<AttemptRow> = read(view, &numbered(kinds::ATTEMPT));
    let placed: Option<PlacementRow> = read(view, &numbered(kinds::PLACEMENT));
    // A box a claim paid for that ran nothing gave its attempt back: what became of it elsewhere is not this box's end.
    let ran = |own: &PlacementRow| row.hold.is_none() || own.box_id == Some(seen.key);
    let attempt = attempt.filter(|_| placed.as_ref().is_some_and(ran));
    let why = attempt.map_or(words::NEVER_STARTED, |own| {
        own.end.map_or(words::ATTEMPT_UNCONFIRMED, |end| end.cause)
    });
    // A provider that could not be asked says nothing of the box.
    let told = |loss| loss != Loss::TransportInterruption;
    let last = seen.operations.iter().rev().find(|one| told(one.loss));
    let end = last.filter(|_| is_over(&row)).map(|one| Ending {
        at: one.at,
        by: one.loss,
        why,
    });
    Some(Rent {
        box_id: seen.key,
        order: row.order,
        n: row.n,
        provider: row.provider,
        account: row.account,
        line: row.line,
        maximum: row.quote,
        ends_at: row.ends_at,
        custody_until: row.keep_until,
        offer,
        start: row.rented_at,
        end,
        reserved,
        spent,
    })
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

/// What the signed limits in force at `place` say of `price`, a whole amount over a run of so many milliseconds, on
/// this line at this account, for `person` when it names one. Every hold on the line counts but the one of `effect`.
/// Beside it, what those at this account come to.
fn shown(
    view: &dyn View,
    line: &LineRow,
    (provider, account): (&Name, Id),
    (place, person): (Place, Option<Id>),
    (span, price): (u64, u64),
    effect: Option<Id>,
    now: Moment,
) -> Result<(policy::Shown, u64), Refusal> {
    let account = account.to_hex();
    let scope = policy::Scope {
        line: policy::LineKey {
            provider: provider.to_string(),
            payer: line.payer,
            class: match line.unit.class {
                UnitClass::Cash => policy::Class::Cash,
                UnitClass::Credit => policy::Class::Credit,
                UnitClass::ComputeSeconds => policy::Class::ComputeSeconds,
            },
            unit: line.unit.name.clone(),
        },
        place,
        account: Some(account.clone()),
        person,
        tree: None,
        project: None,
        purpose: None,
    };
    // A hold on the line that names no account is counted at this one.
    let at_account = |quote: Option<&Quote>| {
        Some(quote.map_or_else(|| account.clone(), |quote| quote.account.clone()))
    };
    let (mut usage, _) = line_usage(view, &scope.place, line, &scope.line, at_account);
    usage.retain(|used| Some(used.key) != effect);
    let here = usage.iter().filter(|used| {
        used.scope.account == scope.account && used.scope.line.provider == scope.line.provider
    });
    let counted = here.map(|used| used.held.saturating_add(used.spent));
    let counted = counted.fold(0, u64::saturating_add);
    let query = policy::Query {
        scope,
        ancestors: Vec::new(),
        at: now,
        line_cap: None,
        duration_ms: span,
        price: policy::Tariff {
            quantum_ms: span,
            units: price,
        },
        usage,
    };
    let shown = limits_snapshot(view)
        .and_then(|signed| {
            policy::show(&signed, &query).map_err(|_| unavailable("the signed limits do not read"))
        })
        .map_err(|_| unavailable("the signed limits cannot be evaluated"))?;
    Ok((shown, counted))
}

/// The least cap among the limits that bound what is spent.
fn least_cap(shown: &policy::Shown) -> Option<u64> {
    let limits = shown.effective.iter().flat_map(|own| &own.change.limits);
    let bounds =
        |of: &&policy::Limit| matches!(of.kind, policy::Kind::Authority | policy::Kind::Ceiling);
    limits.filter(bounds).map(|of| of.cap).min()
}

/// Each signed limit in force for this lead at this account, as the Gate's meter keeps it: its row, the version read
/// and its cap. The policy judges the whole maximum over the run it is for. What it leaves is the cap where that is
/// too little, so the issuer itself refuses the draw and keeps that it did. Beside them, what a draw that has no room
/// is refused with: what the rents at the account would come to, and what the limits leave.
fn signed_limits(
    view: &dyn View,
    line: &LineRow,
    bound: &BoundOrder,
    offer: &Offer,
    effect: Id,
    now: Moment,
) -> Result<(Vec<Restriction>, String), Refusal> {
    let at = (&offer.pack, offer.ask.rent.account);
    let target = &bound.ticket.target;
    let whom = (target.place, Some(target.lead));
    let price = (offer.ask.span, offer.maximum);
    let (shown, counted) = shown(view, line, at, whom, price, Some(effect), now)?;
    let over = format!(
        "the rents at {}/{} would come to {} with this box's maximum of {}: of a signed limit of {} there is {} left",
        offer.pack,
        offer.ask.rent.account.to_hex(),
        counted.saturating_add(offer.maximum),
        offer.maximum,
        least_cap(&shown).unwrap_or_default(),
        shown.room.unwrap_or_default(),
    );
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
    Ok((restrictions, over))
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
