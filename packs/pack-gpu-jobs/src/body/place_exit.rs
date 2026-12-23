//! The issuer's read, and the same lane boundary on both sides of a placement.

use super::orders::workload_id_at;
use super::{Call, answer, encode, numbered, part, refuse};
use crate::fleet::boxes::{Evidence, Said, looked_up};
use crate::fleet::disk::{Asker, Book};
use crate::fleet::window::Terms;
use crate::forms::{
    AdmissionArgs, AttemptPhase, AttemptRow, Blocker, BoxRow, BoxState, LaneAdmission, LaneExpiry,
    OfferRow, OrderClass, OrderRow, PlacementRow, RentLookUp, RentState, UnknownBoxRow,
    UnknownBoxState, Wait, Wishes, WorkloadRow,
};
use crate::pin::{PinBounds, check_pin_shape};
use crate::{blocker, fit, keys, kinds, ports, scope_bounds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SetBy, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Answer, PortAnswer};
use std::collections::BTreeSet;

fn execution_origin(call: &Call, machine: Id) -> Option<core_pack_api::SettingOrigin> {
    call.core
        .setting_origin_for_machine(&keys::MACHINE_EXECUTION, machine)
        .ok()
        .or_else(|| call.core.setting_origin(&keys::MACHINE_EXECUTION).ok())
}

// An advert's timestamp or the text "draining" would survive a drain -> on -> drain
// between serving passes. Only a settled signed revision identifies this particular drain.
// Under Rule A, a machine's own `setting.set` at its slot counts ONLY when paired with a
// matching person-signed `gpu.machine.switch` request AND `gpu.machine.switch_ack` for that act.
// Where nobody set the key the default stands: it runs work, no drain is there, and the machine's
// own id is the epoch.
fn epoch_for(call: &Call, machine: Id, serving: bool) -> Option<Id> {
    let origin = execution_origin(call, machine)?;
    if origin.mark != SetBy::Risky {
        return None;
    }
    if serving && call.setting(&keys::MACHINE_EXECUTION) != Some(&origin.value) {
        return None;
    }
    let on = Value::Name(Name::new(fit::EXECUTION_ON));
    let head = match origin.acts.as_slice() {
        [head] => head,
        [] if origin.value == on => return Some(machine),
        _ => return None,
    };
    if head.who.person_id().is_some() {
        return Some(head.act);
    }
    if head.who == Holder::machine(machine)
        && crate::fleet::switch::paired_execution_proof(call, machine, head.act, &origin.value)
    {
        return Some(head.act);
    }
    None
}

fn execution_for(call: &Call, machine: Id, serving: bool) -> Name {
    if !serving
        && let Ok(origin) = call
            .core
            .setting_origin_for_machine(&keys::MACHINE_EXECUTION, machine)
        && let Some(name) = origin.value.as_name()
    {
        return name.clone();
    }
    call.setting(&keys::MACHINE_EXECUTION)
        .and_then(Value::as_name)
        .cloned()
        .unwrap_or_else(|| Name::new("off"))
}

// An offer and the execution revision its pass ran under come from one particular
// scope. A newly configured filler has not measured this machine or seen any revision.
#[derive(serde::Serialize, serde::Deserialize)]
struct Observation {
    scope: Name,
    ack: Option<Id>,
}

/// Written with the offer and the results of this pass, never by the issuing read.
pub(super) fn acknowledge(
    call: &Call,
    machine: Id,
    filler: &Name,
    batch: Batch,
) -> Result<Batch, Refusal> {
    let observed = Observation {
        scope: filler.clone(),
        ack: epoch_for(call, machine, true),
    };
    let key = RowKey::by_id(kinds::DRAIN_ACK, machine);
    let offer = RowKey::by_id(kinds::OFFER, machine);
    Ok(call.put_as_read(batch, call.draft_beside(&offer, key, &observed)?))
}

fn recorded(call: &Call, machine: Id) -> Option<Observation> {
    let key = RowKey::by_id(kinds::DRAIN_ACK, machine);
    call.view.get(&key)?.read_in_form::<Observation>().ok()
}

/// The signed act the machine last served under; `None` where nobody had set its execution.
pub(crate) fn recorded_ack(call: &Call, machine: Id) -> Option<Id> {
    let ack = recorded(call, machine)?.ack;
    ack.filter(|act| *act != machine)
}

fn scope_matches(call: &Call, machine: Id, serving: bool) -> bool {
    if serving {
        return true;
    }
    let Some(observed) = recorded(call, machine) else {
        return false;
    };
    call.filler(&keys::SCOPE_FILLED_BY)
        .is_none_or(|filler| observed.scope == filler)
}

fn usable(call: &Call, machine: Id, offer: &OfferRow) -> bool {
    let facts = &offer.facts;
    facts.machine == machine
        && facts.ready
        && !facts.scopes.is_empty()
        && scope_bounds::meets_minimum_contract(&facts.bounds)
        && offer.seen_at <= call.cx.at
        && !fit::window_passed(offer.seen_at, call.cx.at, call.window_ms())
}

// The workloads the lane of a role admits; `None`, every one. Where the Owner set
// `gpu.machine.work_roles` it must authorise the role, and where he set
// `gpu.machine.lane_entries` it must name the digest: those keep his order, each once.
pub(super) fn entries(call: &Call, machine: Id, role: &str) -> Option<Vec<Id>> {
    let roles = call.setting(&keys::MACHINE_WORK_ROLES);
    let listed_role = |value: &Value| {
        let roles = value.as_list().unwrap_or_default();
        roles.iter().any(|v| v.as_text() == Some(role))
    };
    let in_force = roles.is_some_and(|value| *value == Value::Absent || listed_role(value));
    let mut listed = Vec::new();
    if role.is_empty() || !in_force {
        return Some(listed);
    }
    let entries = call.setting(&keys::LANE_ENTRIES);
    if entries == Some(&Value::Absent) {
        return None;
    }
    let key = format!("{}/{role}", machine.to_hex());
    let texts = entries
        .and_then(Value::as_map)
        .and_then(|m| m.get(&key))
        .and_then(Value::as_list)
        .unwrap_or_default();
    for id in texts
        .iter()
        .filter_map(Value::as_text)
        .filter_map(core_pack_api::base::hex::decode::<33>)
        .filter_map(|bytes| Id::from_stored(&bytes))
    {
        if !listed.contains(&id) {
            listed.push(id);
        }
    }
    Some(listed)
}

// A replicated pin is data, not proof. Validate its shape and its place-bound digest.
pub(super) fn pin_place(call: &Call, id: Id, pinned: &WorkloadRow) -> Option<Place> {
    let place = call.view.get(&RowKey::by_id(kinds::WORKLOAD, id))?.place;
    check_pin_shape(&pinned.pin, &PinBounds::of_settings(&call.cx.settings)).ok()?;
    (workload_id_at(&place, &pinned.pin) == id).then_some(place)
}

fn exact_pin(call: &Call, id: Id, pinned: &WorkloadRow, place: Place) -> bool {
    !pinned.withdrawn && pin_place(call, id, pinned) == Some(place)
}

// The offer can still be fresh after an Owner tightens a ceiling. Fit both
// the advertised limits and the settings in force; never refresh seen_at here.
fn fits_now(
    call: &Call,
    order: &OrderRow,
    pinned: &WorkloadRow,
    offer: &OfferRow,
    serving: bool,
) -> bool {
    let machine = offer.facts.machine;
    let mut current = super::serving::offer_now(call, offer.facts.clone());
    if !serving {
        current.execution = execution_for(call, machine, false);
    }
    fit::fit(order, &pinned.pin, machine, &current, call.cx.at).is_empty()
}

/// Who asks for room for the order `id`: a new claim on a disk its pin names, or, for the machine that serves it,
/// the lease that stands under the key of its placement.
pub(super) fn asker<'a>(call: &Call, book: &'a Book, id: Id, placed: Option<Id>) -> Asker<'a> {
    let row = call.view.get(&RowKey::by_id(kinds::ORDER, id));
    Asker {
        book,
        place: row.map_or(call.cx.place, |row| row.place),
        placed,
    }
}

/// A fresh advert is necessary, not sufficient. In particular the Owner can close
/// a lane between placement and serving. A running key never passes through here.
/// `terms` is what its lead bound beside the order, as the caller read it for this act.
/// `placed` is the key of the placement the machine is about to serve; `None` while a place is looked for.
#[allow(clippy::too_many_arguments)]
pub(super) fn blockers(
    call: &Call,
    book: &Book,
    id: Id,
    order: &OrderRow,
    terms: Option<&Terms>,
    pinned: &WorkloadRow,
    machine: Id,
    offer: &OfferRow,
    placed: Option<Id>,
) -> Result<Vec<Blocker>, Refusal> {
    let asker = asker(call, book, id, placed);
    let lies = || Some(call.view.get(&RowKey::by_id(kinds::ORDER, id))?.place);
    blockers_at(call, &asker, lies, order, terms, pinned, machine, offer)
}

/// The same check for an order that lies at `lies`: a placed one where its row stands, one that is only asked about
/// where the call that would place it is made.
#[allow(clippy::too_many_arguments)]
pub(crate) fn blockers_at(
    call: &Call,
    asker: &Asker,
    lies: impl FnOnce() -> Option<Place>,
    order: &OrderRow,
    terms: Option<&Terms>,
    pinned: &WorkloadRow,
    machine: Id,
    offer: &OfferRow,
) -> Result<Vec<Blocker>, Refusal> {
    let mut blocked =
        crate::fleet::at_offer(call, asker, terms, &pinned.pin, order, machine, offer)?;
    if !blocked.is_empty() {
        return Ok(blocked);
    }
    let reason = |word| blocker::because(word, Some(machine));
    if crate::fleet::retire::leaves(call, machine, &asker.place) {
        return Ok(vec![reason(words::LANE_CLOSED)]);
    }
    let role = &order.wishes.role;
    let serving = asker.placed.is_some();
    let exec = execution_for(call, machine, serving);
    if exec.as_str() == fit::EXECUTION_DRAINING
        || offer.execution.as_str() == fit::EXECUTION_DRAINING
    {
        blocked.push(reason(words::MACHINE_DRAINING));
    } else if !role.is_empty() {
        let has_scope = scope_matches(call, machine, asker.placed.is_some());
        let allowed = exec.as_str() == fit::EXECUTION_ON
            && epoch_for(call, machine, serving).is_some()
            && has_scope
            && usable(call, machine, offer)
            && entries(call, machine, role).is_none_or(|listed| listed.contains(&order.workload))
            && fits_now(call, order, pinned, offer, serving)
            && match lies() {
                Some(place) => {
                    let args = AdmissionArgs {
                        machine,
                        role: role.clone(),
                        place,
                    };
                    fits(call, asker, &args, offer, order.workload, pinned, serving)?
                }
                None => false,
            };
        if !allowed {
            blocked.push(Blocker {
                key: Some(keys::LANE_ENTRIES),
                ..reason(words::LANE_CLOSED)
            });
        }
    }
    Ok(blocked)
}

// A smaller order request must not bypass the issuer's list of eligible digests.
// Test the pin's own request in all three paths, in addition to order-specific limits.
fn fits(
    call: &Call,
    asker: &Asker,
    args: &AdmissionArgs,
    offer: &OfferRow,
    id: Id,
    row: &WorkloadRow,
    serving: bool,
) -> Result<bool, Refusal> {
    if !exact_pin(call, id, row, args.place) {
        return Ok(false);
    }
    let order = OrderRow {
        workload: id,
        request: row.pin.request.clone(),
        cutoff_ms: None,
        limits: Default::default(),
        wishes: Wishes {
            role: args.role.clone(),
            ..Default::default()
        },
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: None,
        network: row.pin.network.clone(),
        placed_at: call.cx.at,
    };
    let live = crate::fleet::at_offer(call, asker, None, &row.pin, &order, args.machine, offer)?;
    Ok(live.is_empty() && fits_now(call, &order, row, offer, serving))
}

pub(super) fn admission(call: &Call) -> Result<Answer, Refusal> {
    if call.core.called_by_a_body() || !call.cx.actor_is_owner(&call.core.owners()?) {
        return Err(refuse(
            words::NOT_ISSUER,
            "only a direct Owner call reads admission",
        ));
    }
    let Ok((args, [])) = postcard::take_from_bytes::<AdmissionArgs>(&call.input.args) else {
        return Err(refuse(
            words::INPUT_UNREADABLE,
            "expected machine, role and place",
        ));
    };
    if args.place != call.cx.place {
        return Err(refuse(
            words::INPUT_UNREADABLE,
            "admission requires the exact call place",
        ));
    }
    let mut lane = LaneAdmission::default();
    let scope = &call.cx.scope;
    if !scope
        .sights
        .iter()
        .any(|s| args.place.is_inside(&s.place) && s.window.contains(scope.at))
    {
        lane.blockers.push(words::NO_SCOPE);
        return Ok(answer(&lane));
    }
    let machine = args.machine;
    let offer = call.offer(machine);
    lane.epoch = epoch_for(call, machine, false);
    let exec = execution_for(call, machine, false);
    lane.draining = exec.as_str() == fit::EXECUTION_DRAINING
        || offer
            .as_ref()
            .is_some_and(|o| o.execution.as_str() == fit::EXECUTION_DRAINING);
    obligations(call, machine, offer.as_ref(), &mut lane)?;
    lane.accounting_pending = unassigned_boxes(call, args.place)?;
    boxes(call, &args, &mut lane)?;
    project(call, &args, offer.as_ref(), &mut lane)?;
    Ok(answer(&lane))
}

/// The issuer's projection of one lane, for a check inside another act. It counts no obligations.
pub(super) fn lane(call: &Call, args: &AdmissionArgs) -> Result<LaneAdmission, Refusal> {
    let offer = call.offer(args.machine);
    let exec = execution_for(call, args.machine, false);
    let mut lane = LaneAdmission {
        epoch: epoch_for(call, args.machine, false),
        draining: exec.as_str() == fit::EXECUTION_DRAINING
            || offer
                .as_ref()
                .is_some_and(|o| o.execution.as_str() == fit::EXECUTION_DRAINING),
        ..Default::default()
    };
    project(call, args, offer.as_ref(), &mut lane)?;
    Ok(lane)
}

fn project(
    call: &Call,
    args: &AdmissionArgs,
    offer: Option<&OfferRow>,
    lane: &mut LaneAdmission,
) -> Result<(), Refusal> {
    let machine = args.machine;
    let exec = execution_for(call, machine, false);
    if lane.draining {
        lane.blockers.push(words::MACHINE_DRAINING);
    } else if exec.as_str() != fit::EXECUTION_ON || lane.epoch.is_none() {
        lane.blockers.push(words::EXECUTION_OFF);
    }
    let Some(observed) = recorded(call, machine) else {
        lane.blockers.push(words::NO_SCOPE);
        return Ok(());
    };
    let filler = call.filler(&keys::SCOPE_FILLED_BY);
    if filler.as_ref().is_some_and(|name| *name != observed.scope) {
        lane.blockers.push(words::NO_SCOPE);
        return Ok(());
    }
    // Only a pass under the revision in force observed it. A pass under any earlier
    // revision, a drain before an unseen `on` included, does not. What it observed
    // stands even if the machine later stops serving or becomes unready.
    lane.ack = lane.epoch.filter(|id| Some(*id) == observed.ack);
    if filler.is_none() {
        lane.blockers.push(words::NO_SCOPE);
        return Ok(());
    }
    let Some(offer) = offer.filter(|row| usable(call, machine, row)) else {
        lane.blockers.push(words::MACHINE_NOT_READY);
        return Ok(());
    };
    if !lane.blockers.is_empty() {
        return Ok(());
    }
    let book = Book::read(call);
    let asker = Asker {
        book: &book,
        place: args.place,
        placed: None,
    };
    let every = || {
        let pins = call.rows::<WorkloadRow>(&kinds::WORKLOAD, &[]).into_iter();
        pins.filter_map(|(key, _)| Id::from_stored(&key)).collect()
    };
    for id in entries(call, machine, &args.role).unwrap_or_else(every) {
        if let Some(pin) = call.row(&RowKey::by_id(kinds::WORKLOAD, id))
            && fits(call, &asker, args, offer, id, &pin, false)?
        {
            lane.allowed.push(id);
        }
    }
    if lane.allowed.is_empty() {
        lane.blockers.push(words::LANE_CLOSED);
    }
    Ok(())
}

fn unknown() -> Refusal {
    refuse(
        words::INPUT_UNREADABLE,
        "cannot establish the machine's obligations",
    )
}

// Counted from the attempts, whatever any role, place or scope report says now: an
// attempt with no end is active, or unconfirmed, until it has one. A key the scope
// reports with no attempt row at all is active too, and its retained payload owed.
fn obligations(
    call: &Call,
    machine: Id,
    offer: Option<&OfferRow>,
    lane: &mut LaneAdmission,
) -> Result<(), Refusal> {
    let mut active: BTreeSet<Id> = offer
        .into_iter()
        .flat_map(|row| row.facts.running.iter().map(|run| run.key))
        .collect();
    let mut owed: BTreeSet<Id> = offer
        .into_iter()
        .flat_map(|row| row.facts.ended.iter().copied())
        .collect();
    let mut unconfirmed = BTreeSet::new();
    for (_, row) in call.view.scan(&kinds::ATTEMPT, &[]) {
        let attempt = row.read_in_form::<AttemptRow>().map_err(|_| unknown())?;
        if attempt.machine != machine {
            continue;
        }
        // The attempt's own row decides for its key.
        active.remove(&attempt.key);
        owed.remove(&attempt.key);
        if attempt.end.is_some() {
            continue;
        }
        if attempt.output_owed_since.is_some() {
            owed.insert(attempt.key);
        }
        if attempt.phase == AttemptPhase::Unconfirmed {
            unconfirmed.insert(attempt.key);
        } else if attempt.output_owed_since.is_none() {
            active.insert(attempt.key);
        }
    }
    let count = |keys: BTreeSet<Id>| u32::try_from(keys.len()).map_err(|_| unknown());
    lane.outputs_pending = count(owed)?;
    lane.unconfirmed = count(unconfirmed)?;
    lane.active = count(active)?;
    Ok(())
}

// A sweep can reveal a resource still billed even after its local box row
// is gone. It names no observer, so it blocks at its place until resolved.
fn unassigned_boxes(call: &Call, place: Place) -> Result<u32, Refusal> {
    let mut pending = 0;
    for (_, stored) in call.view.scan(&kinds::UNKNOWN_BOX, &[]) {
        if stored.place.is_inside(&place) {
            let row = stored
                .read_in_form::<UnknownBoxRow>()
                .map_err(|_| unknown())?;
            if row.state != UnknownBoxState::Gone {
                pending += 1;
            }
        }
    }
    Ok(pending)
}

// Until the provider or order identifies the machine, a create can
// block retirement at its place, but it proves no particular machine's expiry.
fn box_machine(call: &Call, row: &BoxRow) -> Result<Option<Id>, Refusal> {
    let key = numbered(kinds::PLACEMENT, row.order, row.n);
    if let Some(placement) = call.view.get(&key) {
        let placed = placement
            .read_in_form::<PlacementRow>()
            .map_err(|_| unknown())?;
        return Ok(Some(placed.machine));
    }
    // The rent can precede placement. A hard limit to one machine identifies
    // the observer; a wish (merely a preference) does not.
    let order = RowKey::by_id(kinds::ORDER, row.order);
    let Some(stored) = call.view.get(&order) else {
        return Ok(None);
    };
    let order = stored.read_in_form::<OrderRow>().map_err(|_| unknown())?;
    Ok(match order.limits.machines.as_slice() {
        [machine] => Some(*machine),
        _ => None,
    })
}

// Observer and expiry may arrive on different Up replies. Flatten the optional
// expiry so confirmed terms keep their stored revision and expires_at fields.
#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct RecordedTerm {
    #[serde(flatten)]
    expiry: Option<LaneExpiry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    machine: Option<Id>,
}

fn next_term(
    previous: Option<RecordedTerm>,
    confirmed: Option<LaneExpiry>,
    observer: Option<Id>,
) -> Option<RecordedTerm> {
    let old = previous.unwrap_or_default();
    let newer = confirmed.filter(|t| old.expiry.is_none_or(|prev| t.revision > prev.revision));
    let next = RecordedTerm {
        expiry: newer.or(old.expiry),
        machine: old.machine.or(observer),
    };
    (next != old).then_some(next)
}

fn recorded_term(call: &Call, id: Id) -> Result<Option<RecordedTerm>, Refusal> {
    let stored = call.view.get(&part(kinds::LANE_TERM, id, &[]));
    stored
        .map(|row| row.read_in_form::<RecordedTerm>().map_err(|_| unknown()))
        .transpose()
}

/// The provider and the account of the rented box that `machine` is, by the provider's own word for the box's
/// machine; of several, the box rented last. A placement on the machine proves no box.
pub(crate) fn rented_from(call: &Call, machine: Id) -> Result<Option<(Name, Id)>, Refusal> {
    let mut last: Option<BoxRow> = None;
    for (key, stored) in call.view.scan(&kinds::BOX, &[]) {
        let row = stored.read_in_form::<BoxRow>().map_err(|_| unknown())?;
        let id = Id::from_stored(&key).ok_or_else(unknown)?;
        let observed = recorded_term(call, id)?.and_then(|recorded| recorded.machine);
        let is_it = [row.machine, observed].contains(&Some(machine));
        if is_it
            && last
                .as_ref()
                .is_none_or(|other| other.rented_at <= row.rented_at)
        {
            last = Some(row);
        }
    }
    Ok(last.map(|row| (row.provider, row.account)))
}

fn boxes(call: &Call, args: &AdmissionArgs, lane: &mut LaneAdmission) -> Result<(), Refusal> {
    for (key, stored) in call.view.scan(&kinds::BOX, &[]) {
        let row = stored.read_in_form::<BoxRow>().map_err(|_| unknown())?;
        if row.state == BoxState::Gone || (row.state == BoxState::Lost && !row.let_go_owed) {
            continue;
        }
        let id = Id::from_stored(&key).ok_or_else(unknown)?;
        let term = recorded_term(call, id)?;
        let observed = term.and_then(|recorded| recorded.machine);
        let placed = box_machine(call, &row)?;
        let linked = [placed, row.machine, observed].contains(&Some(args.machine));
        let unknown_machine = placed.is_none() && row.machine.is_none() && observed.is_none();
        if linked || (unknown_machine && stored.place.is_inside(&args.place)) {
            lane.accounting_pending += 1;
        }
        if linked {
            lane.expiry = lane
                .expiry
                .into_iter()
                .chain(term.and_then(|recorded| recorded.expiry))
                .min_by_key(|t| t.expires_at);
        }
    }
    Ok(())
}

pub(super) enum DownStep {
    Sent(BoxRow),
    Held,
    Unavailable,
}

pub(super) fn try_down(
    call: &Call,
    batch: &mut Batch,
    box_id: Id,
    row: &BoxRow,
    now: Moment,
) -> Result<DownStep, Refusal> {
    match super::renting::taken_down(call, box_id, row) {
        Ok(state) => Ok(DownStep::Sent(super::renting::down_sent(row, state, now))),
        Err(PortAnswer::Held(_)) => {
            *batch = super::renting::down_held(call, std::mem::take(batch), box_id, now)?;
            Ok(DownStep::Held)
        }
        Err(_) => Ok(DownStep::Unavailable),
    }
}

/// Positive Up evidence from the provider proves a pending box exists and supplies
/// its observer and term. Silence or absence settles nothing and sends no take-down.
pub(super) fn pending_box(
    call: &Call,
    batch: &mut Batch,
    id: Id,
    row: &BoxRow,
    owed: bool,
    now: Moment,
) -> Result<BoxRow, Refusal> {
    if let Some(RentState::Up {
        resource, machine, ..
    }) = look_up(call, batch, id, row)?
    {
        return Ok(BoxRow {
            state: BoxState::Up,
            resource: row.resource.clone().or(Some(resource)),
            machine: row.machine.or(machine),
            up_told: Some(true),
            let_go_owed: owed,
            ..row.clone()
        });
    }
    let late = |at: Moment| now.0 >= at.0.saturating_add(call.window_ms());
    let state = if row.rented_at.is_some_and(late) {
        BoxState::UpNotTold
    } else {
        row.state
    };
    Ok(BoxRow {
        state,
        let_go_owed: owed,
        ..row.clone()
    })
}

/// Decode the original answer first. Only a complete, confirmed suffix to Up can
/// revise this box's term. It never changes the quote, the hold or machine authority.
/// What the provider said, or that it said nothing, is kept beside the box with its moment.
pub(super) fn look_up(
    call: &Call,
    batch: &mut Batch,
    id: Id,
    row: &BoxRow,
) -> Result<Option<RentState>, Refusal> {
    let key = RowKey::by_id(kinds::BOX, id);
    let port = call.port_beside(ports::RENT, ports::RENT_LOOK_UP, &row.provider, &key);
    let ask = RentLookUp {
        key: id,
        account: row.account,
        up_told: row.up_told,
    };
    let answered = call.call_of(&port, &encode(&ask), Some(&key)).answered();
    let bytes = match answered {
        Ok(bytes) => bytes,
        Err(refusal) => {
            let said = Said::unanswered(Some(refusal.word));
            *batch = looked_up(call, std::mem::take(batch), id, said)?;
            return Ok(None);
        }
    };
    let Ok((state, rest)) = postcard::take_from_bytes::<RentState>(&bytes) else {
        let said = Said::unanswered(Some(words::PORT_ANSWER_UNREADABLE));
        *batch = looked_up(call, std::mem::take(batch), id, said)?;
        return Ok(None);
    };
    // The provider's dated evidence may stand last. Anything else after the term makes neither of them whole.
    let term = match state {
        RentState::Up { .. } => postcard::take_from_bytes::<(bool, LaneExpiry)>(rest).ok(),
        _ => None,
    };
    let term = term.filter(|(_, last)| last.is_empty() || Evidence::read(last).is_some());
    let said = Said::of(&state, term.as_ref().map_or(rest, |(_, last)| last));
    *batch = looked_up(call, std::mem::take(batch), id, said)?;
    if let RentState::Up { machine, .. } = state {
        let confirmed = term.and_then(|((confirmed, term), _)| confirmed.then_some(term));
        let term_key = part(kinds::LANE_TERM, id, &[]);
        let previous = call.row::<RecordedTerm>(&term_key);
        if let Some(next) = next_term(previous, confirmed, row.machine.or(machine)) {
            let draft = call.draft_beside(&key, term_key, &next)?;
            *batch = call.put_as_read(std::mem::take(batch), draft);
        }
    }
    Ok(Some(state))
}
