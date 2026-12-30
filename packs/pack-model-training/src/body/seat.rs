//! `train.bind` and `train.unbind`: a run's seat is pointed at its result, and given back what it held.
//!
//! The seat is one role's entry in `model.roles`, and the core changes it by an act that the caller signs
//! (`setting.seat_slot`). So a bind first commits what the seat held, in an act of its own (`train.pin_seat`), then
//! asks for the change, and holds once the role's route answers with the result. One that does not come so far is
//! undone; one whose caller has yet to sign stays `Binding`, and the caller's next bind or unbind settles it.

use super::{
    Continuation, TrainBody, beside_run, decode, done, nested, nested_at, refuse, score_beside,
};
use crate::forms::{
    BindArgs, Binding, PinSeatArgs, RunOutcome, RunRef as TakeArgs, RunRow, RunState, RunsOn,
    Score, Seat, SeatOutcome,
};
use crate::{gpu, keys, kinds, models, pure, seat_keys, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::{
    SeatSlotChange, SeatSlotDone, SeatSlotPrevious, SeatSlotWrite, SettingPlace, Slot,
    SlotRevision, VERB_READ_SLOT, VERB_SEAT_SLOT, Value, ValueInForce,
};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Batch, Draft, Row, View};
use core_pack_api::{ActContext, Answer, CoreCalls, HeardChanges, InnerCall};
use forms_gpu::{OrderState, OrderStateRow};
use forms_model_call::{Bind, CallKind, Model, Offer, OffersAsked, OffersShown, PaidBy, Prices};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

/// The core's word for a change whose signer keeps their key elsewhere.
const NO_KEY_HERE: Name = Name::new("gate.no_key_here");

/// Why an act goes no further: it is refused, or a call inside it waits for a person's yes.
enum Stop {
    Refused(Refusal),
    Waits(Answer),
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Stop {
        Stop::Refused(refusal)
    }
}

fn stop<T>(word: Name, why: impl Into<String>) -> Result<T, Stop> {
    Err(Refusal::new(word, why).into())
}

fn answered(ended: Result<Answer, Stop>) -> Result<Answer, Refusal> {
    match ended {
        Ok(answer) | Err(Stop::Waits(answer)) => Ok(answer),
        Err(Stop::Refused(refusal)) => Err(refusal),
    }
}

/// What a verb of the core's, or of another pack's, answers inside this act.
fn ask<T: DeserializeOwned>(
    core: &dyn CoreCalls,
    verb: &Name,
    args: &impl Serialize,
) -> Result<T, Stop> {
    match nested(core, verb, args) {
        InnerCall::Done(bytes) => Ok(decode(&bytes, "the answer of a call inside this act")?),
        InnerCall::DoneNotAtHand(_) => stop(
            words::INPUT_UNREADABLE,
            format!("{verb} is done and its answer no longer kept: ask again, as a new act"),
        ),
        InnerCall::Held(held) => Err(Stop::Waits(Answer::waiting_on(held))),
        InnerCall::Refused(refusal) => Err(Stop::Refused(refusal)),
    }
}

/// Changes the seat under the caller's own signature: the slot's heads after it. `None`: this host does not keep the
/// caller's key, and they sign the same change by a call of their own.
fn change(
    core: &dyn CoreCalls,
    binding: &Binding,
    seen: &[Id],
    change: SeatSlotChange,
) -> Result<Option<Vec<Id>>, Stop> {
    let write = SeatSlotWrite {
        place: binding.slot,
        role: binding.role.clone(),
        seen: seen.to_vec(),
        change,
    };
    match ask::<SeatSlotDone>(core, &VERB_SEAT_SLOT, &write) {
        Ok(changed) => Ok(Some(changed.heads)),
        Err(Stop::Refused(refusal)) if refusal.word == NO_KEY_HERE => Ok(None),
        Err(stop) => Err(stop),
    }
}

/// What a role's entry holds in one slot of `model.roles`, and the slot's signed heads.
struct SeatNow {
    held: SeatSlotPrevious,
    heads: Vec<Id>,
}

impl SeatNow {
    fn of(held: SeatSlotPrevious, heads: Vec<Id>) -> SeatNow {
        SeatNow { held, heads }
    }

    fn read(core: &dyn CoreCalls, place: SettingPlace, role: &str) -> Result<SeatNow, Stop> {
        let key = seat_keys::MODEL_ROLES;
        let slot: SlotRevision = ask(core, &VERB_READ_SLOT, &Slot { key, place })?;
        let entry = match &slot.value {
            None => return Ok(SeatNow::of(SeatSlotPrevious::SlotAbsent, slot.heads)),
            Some(roles) => roles.as_map().map(|roles| roles.get(role)),
        };
        let held = match entry {
            Some(None) => SeatSlotPrevious::RoleAbsent,
            Some(Some(Value::List(offers))) => SeatSlotPrevious::Offers(offers.clone()),
            _ => {
                let why = format!("the entry of {role} in `model.roles` is not a list of offers");
                return stop(words::SEAT_UNFIT, why);
            }
        };
        Ok(SeatNow::of(held, slot.heads))
    }

    fn names_alone(&self, offer: &str) -> bool {
        pure::unbind_value(&offers_named(&self.held), offer, &()).is_some()
    }
}

/// The offers an entry names, each as the router reads it: a text, a name, or a map with the entry `model`.
fn offers_named(held: &SeatSlotPrevious) -> Vec<String> {
    let SeatSlotPrevious::Offers(entries) = held else {
        return Vec::new();
    };
    let name = |entry: &Value| match entry {
        Value::Name(name) => Some(name.as_str().to_string()),
        Value::Map(entry) => Some(entry.get("model")?.as_text()?.to_string()),
        entry => Some(entry.as_text()?.to_string()),
    };
    entries.iter().filter_map(name).collect()
}

/// The slot a run's seat stands in: its project's, or the vault's. A run of a facet or a relationship has none: either
/// slot decides for callers outside the run's place, and the catalogue lists the result inside it alone.
fn slot_at(place: &Place) -> Result<SettingPlace, Refusal> {
    match (place.facet, place.relationship, place.project) {
        (Axis::Whole, Axis::Whole, Axis::Whole) => Ok(SettingPlace::Vault),
        (Axis::Whole, Axis::Whole, Axis::One(project)) => Ok(SettingPlace::Project(project)),
        _ => refuse(
            words::SEAT_UNFIT,
            "no seat stands for a facet or a relationship alone, where this run is",
        ),
    }
}

/// The last bind of a run.
pub(super) fn binding_beside(view: &dyn View, run: Id) -> Option<Binding> {
    let row = view.get(&beside_run(run, b"binding"))?;
    row.read_in_form().ok()
}

/// A run at its own place alone, as for its files: whoever holds the power there may bind and unbind it, the run's
/// starter or not.
fn at_its_place(cx: &ActContext, view: &dyn View, run: Id) -> Result<(Row, RunRow), Refusal> {
    let (row, body) = TrainBody::run_at(cx, view, run)?;
    if row.place != cx.place {
        return Err(TrainBody::no_run());
    }
    Ok((row, body))
}

/// The state of a run whose seat does not hold its result: what the last test said of it.
fn as_scored(view: &dyn View, run: Id) -> RunState {
    let passed = score_beside(view, run).is_some_and(|score| score.passed);
    pure::settle_binding(false, passed)
}

/// A question's head is seated under the role the judge maps it to. Like a
/// directly named head or drafter, it changes only that role's signed entry.
fn role_for(core: &dyn CoreCalls, seat: &Seat) -> Result<String, Stop> {
    let role = match seat {
        Seat::Role { role } => role.clone(),
        Seat::Question { question } => {
            let heads: ValueInForce =
                ask(core, &Name::new("setting.read"), &seat_keys::JUDGE_HEAD)?;
            match heads.value.as_map().and_then(|map| map.get(question)) {
                Some(Value::Text(role)) => role.clone(),
                Some(Value::Name(role)) => role.to_string(),
                _ => {
                    return stop(
                        words::SEAT_UNFIT,
                        "judge.head names no role for this question",
                    );
                }
            }
        }
    };
    if !pure::name_shaped(&role) {
        return stop(words::SEAT_UNFIT, "a seat needs a named role");
    }
    Ok(role)
}

/// Whether the caller's choice may take the run's seat.
fn may_take_the_seat(view: &dyn View, body: &RunRow, bind: &BindArgs) -> Result<(), Refusal> {
    if body.checkpoint != Some(bind.checkpoint) {
        return refuse(words::NOT_THIS_RESULT, "the run holds no such result");
    }
    // A run that was bound before had a score to be bound by.
    let state = match &body.state {
        RunState::Binding | RunState::Bound | RunState::Unbound => as_scored(view, bind.run),
        state => state.clone(),
    };
    let overlaps = body.receipt.as_ref().map_or(0, |cut| cut.exact_overlaps);
    pure::may_bind(&state, overlaps, bind.against_the_score).or_else(|word| {
        let why = if word == words::NOT_BETTER {
            "the result did not win its comparison: only a bind that says it is against the score takes it"
        } else if word == words::OVERLAP {
            "the run trained on cases of its own test: its score counts for nothing"
        } else {
            "only a result whose last test gave it a score is bound"
        };
        refuse(word, why)
    })
}

/// Holds when the role's route, as it is for this caller here, begins with the result.
fn reaches_the_result(
    cx: &ActContext,
    core: &dyn CoreCalls,
    binding: &Binding,
) -> Result<(), Stop> {
    let (role, offer) = (&binding.role, &binding.offer);
    let asked = OffersAsked {
        bind: Bind::Role(role.clone()),
        kind: CallKind::Score,
    };
    let read = || ask::<OffersShown>(core, &models::OFFERS, &asked);
    let route = if role == "drafter" {
        super::in_time(
            cx,
            core,
            keys::DRAFTER_READY_DEADLINE_SECS,
            words::NOT_SERVED,
            read,
        )??
    } else {
        read()?
    };
    if route.able.first().is_some_and(|able| able.offer == *offer) {
        return Ok(());
    }
    let why = match route.unable.iter().find(|passed| passed.offer == *offer) {
        Some(passed) => format!("the offer {offer} serves nothing here: {:?}", passed.why),
        None => format!("another value decides the offers of {role} here"),
    };
    stop(words::NOT_SERVED, why)
}

/// The answer of a bind or an unbind that writes nothing more.
fn stands_as(run: Id, state: RunState, binding: Binding) -> Result<Answer, Stop> {
    let outcome = SeatOutcome {
        run,
        state,
        binding,
    };
    Ok(done(&outcome, Batch::new())?)
}

/// The rows of the catalogue a result is served by: a model under the name of its digest, and this machine's offer of
/// it, which costs nothing.
fn listing(checkpoint: Id) -> (Model, Offer) {
    let name = pure::offer_of(checkpoint);
    let of_the_run = "A result of the vault's own training, under the digest of its files.";
    let model = Model {
        id: name.clone(),
        kinds: vec![CallKind::Score],
        takes_images: false,
        takes_audio: false,
        context_tokens: 0,
        max_output_tokens: 0,
        prices: Prices::default(),
        descriptions: [of_the_run, "", "", ""].map(str::to_string),
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let offer = Offer {
        name: name.clone(),
        model: name.clone(),
        provider: models::THIS_MACHINE.to_string(),
        wire_model: name,
        kinds: model.kinds.clone(),
        paid: PaidBy::Free,
    };
    (model, offer)
}

/// The notice key is the order's stored id followed by a single separator.
fn terminal(key: &[u8], row: &Row) -> Option<Id> {
    let state = row.read_in_form::<OrderStateRow>().ok()?;
    match state.state {
        OrderState::Done | OrderState::GivenUp { .. } | OrderState::Cancelled => {
            Id::from_stored(key.strip_suffix(b"/")?)
        }
        OrderState::Open { .. } | OrderState::Placed { .. } => None,
    }
}

/// `train.heard`: takes terminal orders and lists in the catalogue, at its run's place, each result that was given a score. It is the pack's own
/// act, so whoever binds the result needs no power over the catalogue. A put that is refused, as where no model pack
/// is installed, is passed over: a bind then finds that nothing serves the result, and its next test lists it.
pub(super) fn heard(
    view: &dyn View,
    core: &dyn CoreCalls,
    input: &[u8],
) -> Result<Answer, Refusal> {
    let mut ended = BTreeMap::new();
    for change in HeardChanges::read(input)?.changes {
        let Some(row) = view.get(&change.key).filter(|row| row.kind == change.kind) else {
            continue;
        };
        if change.kind == gpu::ORDER_TERMINAL {
            if let Some(order) = terminal(&change.key.key, &row) {
                ended.insert(order, row.place);
            }
            continue;
        }
        if change.kind != kinds::SCORE {
            continue;
        }
        let Ok(score) = row.read_in_form::<Score>() else {
            continue;
        };
        let (at, (model, offer)) = (Some(row.place), listing(score.checkpoint));
        if let InnerCall::Held(held) = nested_at(core, &models::MODEL_PUT, at, &model) {
            return Ok(Answer::waiting_on(held));
        }
        if let InnerCall::Held(held) = nested_at(core, &models::OFFER_PUT, at, &offer) {
            return Ok(Answer::waiting_on(held));
        }
    }
    // One scan for the whole stretch, and none for nonterminal changes.
    if !ended.is_empty() {
        for (key, row) in view.scan(&kinds::TABLE_RUN, &[]) {
            if row.kind != kinds::RUN {
                continue;
            }
            let Ok(body) = row.read_in_form::<RunRow>() else {
                continue;
            };
            let RunState::Ordered { order } = body.state else {
                continue;
            };
            if body.runs_on != RunsOn::Here || ended.get(&order) != Some(&row.place) {
                continue;
            }
            let Some(run) = Id::from_stored(&key) else {
                continue;
            };
            if let InnerCall::Held(held) =
                nested_at(core, &verbs::TAKE, Some(row.place), &TakeArgs { run })
            {
                return Ok(Answer::waiting_on(held));
            }
        }
    }
    done(&(), Batch::new())
}

impl TrainBody {
    /// `train.bind`: the run's seat names its result alone, and its route is read back.
    pub(super) fn bind(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        bind: BindArgs,
    ) -> Result<Answer, Refusal> {
        answered(self.take_the_seat(cx, view, core, &bind))
    }

    fn take_the_seat(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        bind: &BindArgs,
    ) -> Result<Answer, Stop> {
        let run = bind.run;
        let (row, mut body) = at_its_place(cx, view, run)?;
        may_take_the_seat(view, &body, bind)?;
        let slot = slot_at(&cx.place)?;
        let role = role_for(core, &body.seat)?;
        let previous = binding_beside(view, run).filter(|binding| binding.undone.is_none());
        if previous
            .as_ref()
            .is_some_and(|binding| binding.role != role)
        {
            return stop(words::SEAT_UNFIT, "unbind before changing the head's role");
        }
        let seat = SeatNow::read(core, slot, &role)?;
        let stands = |binding: &Binding| binding.slot == slot && seat.names_alone(&binding.offer);
        let binding = match previous.filter(stands) {
            Some(binding) if body.state == RunState::Bound => {
                return stands_as(run, RunState::Bound, binding);
            }
            // The caller signed the change by a call of their own.
            Some(binding) => Binding {
                swapped: Some(seat.heads),
                ..binding
            },
            None => {
                let binding = Binding {
                    slot,
                    role,
                    offer: pure::offer_of(bind.checkpoint),
                    previous: seat.held,
                    revision: seat.heads,
                    swapped: None,
                    undone: None,
                };
                Self::pin(cx, core, bind, &binding, RunState::Binding)?;
                let to_the_result = SeatSlotChange::Replace(vec![binding.offer.clone()]);
                match change(core, &binding, &binding.revision, to_the_result) {
                    Ok(Some(heads)) => Binding {
                        swapped: Some(heads),
                        ..binding
                    },
                    Ok(None) => return stands_as(run, RunState::Binding, binding),
                    Err(Stop::Refused(why)) => {
                        let unchanged = binding.revision.clone();
                        return Self::not_held(cx, view, core, bind, binding, unchanged, why);
                    }
                    Err(waits) => return Err(waits),
                }
            }
        };
        if let Err(stop) = reaches_the_result(cx, core, &binding) {
            let Stop::Refused(why) = stop else {
                return Err(stop);
            };
            let swapped = binding.swapped.as_deref().unwrap_or_default();
            let back = SeatSlotChange::Restore(binding.previous.clone());
            return match change(core, &binding, swapped, back) {
                Ok(Some(heads)) => Self::not_held(cx, view, core, bind, binding, heads, why),
                Ok(None) | Err(Stop::Refused(_)) => Err(Stop::Refused(Refusal {
                    why: format!("{}; `train.unbind` gives the seat back", why.why),
                    ..why
                })),
                Err(waits) => Err(waits),
            };
        }
        body.replaced = match &binding.previous {
            SeatSlotPrevious::Offers(_) => Some(offers_named(&binding.previous)),
            SeatSlotPrevious::SlotAbsent | SeatSlotPrevious::RoleAbsent => None,
        };
        self.seated(&row, run, body, RunState::Bound, binding)
    }

    /// `train.unbind`: the seat holds again what it held before the bind, an absence too. A seat that someone changed
    /// since is theirs: nothing is set back.
    pub(super) fn unbind(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Answer, Refusal> {
        answered(self.give_the_seat_back(cx, view, core, run))
    }

    fn give_the_seat_back(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Answer, Stop> {
        let (row, body) = at_its_place(cx, view, run)?;
        let binds = [RunState::Binding, RunState::Bound].contains(&body.state);
        let stands = |binding: &Binding| binds && binding.undone.is_none();
        let Some(mut binding) = binding_beside(view, run).filter(stands) else {
            return stop(words::WRONG_STATE, "the run is not bound");
        };
        let seat = SeatNow::read(core, binding.slot, &binding.role)?;
        let named = offers_named(&seat.held);
        let heads = match pure::unbind_value(&named, &binding.offer, &binding.previous) {
            None => seat.heads,
            Some(held) => {
                let back = SeatSlotChange::Restore(held);
                match change(core, &binding, &seat.heads, back)? {
                    Some(heads) => heads,
                    None => {
                        binding.swapped = Some(seat.heads);
                        return stands_as(run, body.state, binding);
                    }
                }
            }
        };
        binding.undone = Some(heads);
        let state = match body.state {
            RunState::Bound => RunState::Unbound,
            _ => as_scored(view, run),
        };
        self.seated(&row, run, body, state, binding)
    }

    /// Commits a binding, with the state it leaves the run in, before this act goes on.
    fn pin(
        cx: &ActContext,
        core: &dyn CoreCalls,
        bind: &BindArgs,
        binding: &Binding,
        state: RunState,
    ) -> Result<(), Stop> {
        let args = PinSeatArgs {
            bind: bind.clone(),
            binding: binding.clone(),
        };
        let run = bind.run;
        let pinned = RunOutcome { run, state };
        match Continuation::new(cx, verbs::PIN_SEAT, &args).commit(core, &pinned)? {
            Some(waits) => Err(Stop::Waits(waits)),
            None => Ok(()),
        }
    }

    /// The end of a bind that did not hold: the seat is as it was, and the run says so before the refusal is given.
    fn not_held(
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        bind: &BindArgs,
        binding: Binding,
        heads: Vec<Id>,
        why: Refusal,
    ) -> Result<Answer, Stop> {
        let undone = Binding {
            undone: Some(heads),
            ..binding
        };
        Self::pin(cx, core, bind, &undone, as_scored(view, bind.run))?;
        Err(Stop::Refused(why))
    }

    /// The batch that writes a run in this state, with its binding.
    fn put_seat(&self, row: &Row, run: Id, body: &RunRow, binding: &Binding) -> Batch {
        let beside = beside_run(run, b"binding");
        let binding = Draft::in_form(beside, kinds::BINDING, row.place, binding);
        self.put_run(row, run, body)
            .put(binding.expect("a binding encodes"))
    }

    fn seated(
        &self,
        row: &Row,
        run: Id,
        mut body: RunRow,
        state: RunState,
        binding: Binding,
    ) -> Result<Answer, Stop> {
        body.state = state.clone();
        let batch = self.put_seat(row, run, &body, &binding);
        let answer = stands_as(run, state, binding)?;
        Ok(Answer { batch, ..answer })
    }

    /// `train.pin_seat`: writes the binding a bind is about to make and the state `Binding`, or, once that bind did not
    /// hold, that it is undone and what the last test said of the run. Reached from a body.
    pub(super) fn pin_seat(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: PinSeatArgs,
    ) -> Result<Answer, Refusal> {
        if !core.called_by_a_body() {
            return refuse(
                words::NO_SUCH_ENTRY,
                "train.pin_seat is reached from train.bind alone",
            );
        }
        Continuation::new(cx, verbs::PIN_SEAT, &args).consume(cx, core, &[verbs::BIND])?;
        let PinSeatArgs { bind, binding } = args;
        let run = bind.run;
        let (row, mut body) = at_its_place(cx, view, run)?;
        may_take_the_seat(view, &body, &bind)?;
        let state = match binding.undone {
            None => RunState::Binding,
            Some(_) => as_scored(view, run),
        };
        body.state = state.clone();
        let batch = self.put_seat(&row, run, &body, &binding);
        done(&RunOutcome { run, state }, batch)
    }
}
