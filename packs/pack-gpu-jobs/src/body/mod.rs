//! The compiled body of the GPU jobs pack: the verbs and the two loops. A body does not write: it answers
//! output bytes and a batch, and the Gate applies the batch whole or refuses it. Every row is read cut to the
//! place of the call: a row out of reach answers as a row that is not there.

mod cards;
mod detached;
pub(crate) mod orders;
pub(crate) mod place_exit;
mod placing;
mod renting;
pub(crate) mod reports;
mod results;
mod serving;
mod steer;
#[cfg(test)]
mod tests;
mod waits;

pub(crate) use orders::{
    bound_ticket, can_access_bound, of_its_carrier, order_id_by_key_of, ticket_anywhere, unplaced,
    visible_state,
};
pub(crate) use place_exit::{blockers_at, rented_from};
pub(crate) use placing::attempt_key;
pub(crate) use renting::claim::is_paid_box;
pub(crate) use renting::{history as box_history, refusal_seen};
pub(crate) use results::{call_fact, home_identity};
pub(crate) use waits::{proved_starts, waits_of};

use crate::declaration::declaration;
use crate::forms::{AttemptRow, End, OpenRow, OrderRef, OrderState, OrderStateRow, PlacementRow};
use crate::{fleet, jobs, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::form;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View, Want};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, InnerCall, InputRead, Pin, PortAnswer, PortCall, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds its own declaration: the one source of its verbs.
#[derive(Clone, Debug)]
pub struct GpuBody {
    declaration: Declaration,
}

impl GpuBody {
    pub fn new() -> GpuBody {
        GpuBody { declaration: declaration() }
    }
}

impl Default for GpuBody {
    fn default() -> GpuBody {
        GpuBody::new()
    }
}

/// One call, as every entry reads it.
pub(crate) struct Call<'a> {
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
    pub input: InputRead,
    /// The act is the pack's own (a loop's firing, judged for the whole vault): its rows are not cut to a place.
    pub own: bool,
}

pub(crate) fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of the pack is plain data")
}

/// The answer of a verb that changes nothing.
pub(crate) fn answer<T: Serialize>(output: &T) -> Answer {
    Answer { output: encode(output), ..Answer::default() }
}

/// The key of a row that goes with an order: the order's stored id, `/`, then the rest.
pub(crate) fn part(kind: Name, order: Id, rest: &[u8]) -> RowKey {
    let mut key = order.to_stored().to_vec();
    key.push(b'/');
    key.extend_from_slice(rest);
    RowKey::new(kind, key)
}

/// The key of a placement or an attempt: the order, then the attempt's number.
pub(crate) fn numbered(kind: Name, order: Id, n: u16) -> RowKey {
    part(kind, order, &n.to_be_bytes())
}

/// The order's id and what follows the `/` in the key of a row that goes with an order.
pub(crate) fn parted(key: &[u8]) -> Option<(Id, &[u8])> {
    let (id, rest) = key.split_at_checked(33)?;
    Some((Id::from_stored(id)?, rest.strip_prefix(b"/")?))
}

fn ended_at_zero(cause: Name) -> End {
    End {
        cause,
        occupied_ms: 0,
        exit: None,
        checkpoint: None,
    }
}

impl Call<'_> {
    /// The arguments of the call, as the verb's form.
    pub fn args<T: DeserializeOwned>(&self) -> Result<T, Refusal> {
        postcard::from_bytes(&self.input.args).map_err(|_| refuse(words::INPUT_UNREADABLE, "the arguments do not read as the verb's form"))
    }

    /// The row at `key`, when it lies inside the place of the call and reads as its form.
    pub fn row<T: Serialize + DeserializeOwned>(&self, key: &RowKey) -> Option<T> {
        self.view.get(key).filter(|row| self.own || row.place.is_inside(&self.cx.place)).and_then(|row| row.read_in_form().ok())
    }

    /// The rows of a table inside the place of the call whose key starts with `prefix`, in key order.
    pub fn rows<T: Serialize + DeserializeOwned>(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, T)> {
        let inside = self.view.scan(table, prefix).into_iter().filter(|(_, row)| self.own || row.place.is_inside(&self.cx.place));
        inside.filter_map(|(key, row)| Some((key, row.read_in_form().ok()?))).collect()
    }

    pub fn offer(&self, machine: Id) -> Option<crate::forms::OfferRow> {
        self.view.get(&RowKey::by_id(kinds::OFFER, machine))?.read_in_form().ok()
    }

    /// Every machine's offer. An offer holds no content and lies at the vault's level: it is read wherever the
    /// call is made.
    pub fn offers(&self) -> Vec<(Id, crate::forms::OfferRow)> {
        self.view.scan(&kinds::OFFER, &[]).into_iter().filter_map(|(key, row)| Some((Id::from_stored(&key)?, row.read_in_form().ok()?))).collect()
    }

    /// A row of this pack at the place of the call.
    pub fn draft<T: Serialize>(&self, key: RowKey, value: &T) -> Result<Draft, Refusal> {
        let kind = key.table.clone();
        Draft::in_form(key, kind, self.cx.place, value).map_err(|_| refuse(words::INPUT_UNREADABLE, "the row has no stored form"))
    }

    /// The same row again, at the place it already lies at (a loop writes an order's rows where the order is).
    pub fn draft_beside<T: Serialize>(&self, beside: &RowKey, key: RowKey, value: &T) -> Result<Draft, Refusal> {
        let place = self.view.get(beside).map(|row| row.place).unwrap_or(self.cx.place);
        let kind = key.table.clone();
        Draft::in_form(key, kind, place, value).map_err(|_| refuse(words::INPUT_UNREADABLE, "the row has no stored form"))
    }

    /// `batch` with `draft` put and its row expected exactly as this act read it (its version, or no row). A row
    /// that two acts write (the two loops; a loop and a person's cancel, write-off or let-go) is written only so:
    /// a batch built from a row another act changed meanwhile is refused whole as stale, and nothing of it lands.
    pub fn put_as_read(&self, batch: Batch, draft: Draft) -> Batch {
        self.expect_as_read(batch, draft.key.clone()).put(draft)
    }

    /// Bind a decision to a row even when the other writer alone changes that row.
    pub(crate) fn expect_as_read(&self, batch: Batch, key: RowKey) -> Batch {
        let is = self.view.get(&key).map_or(Expected::Absent, |row| {
            Expected::Version(row.version())
        });
        batch.expect(key, is)
    }

    pub(crate) fn expect_all(&self, batch: Batch, keys: impl IntoIterator<Item = RowKey>) -> Batch {
        keys.into_iter()
            .fold(batch, |batch, key| self.expect_as_read(batch, key))
    }

    /// A nested read under the caller and this pack's Grant at the current place.
    fn read_verb(&self, verb: &Name, args: Vec<u8>) -> InnerCall {
        let frame = ActInput {
            args,
            ..Default::default()
        }
        .encode();
        self.core.call_verb(verb, &frame)
    }

    pub fn setting(&self, key: &Name) -> Option<&Value> {
        self.cx.settings.get(key)
    }

    pub fn setting_int(&self, key: &Name, default: i64) -> u64 {
        self.setting(key).and_then(Value::as_int).unwrap_or(default).max(0) as u64
    }

    /// The Setting `gpu.write_off.wait_ms`: how long an attempt stays unconfirmed, or owes its output, before the
    /// Owner may write it off.
    pub fn write_off_wait_ms(&self) -> u64 {
        self.setting_int(&keys::WRITE_OFF_WAIT_MS, crate::declaration::defaults::WRITE_OFF_WAIT_MS)
    }

    /// The Setting `gpu.offer.stale_after_ms` as both loops read it: the age past which an offer is a gone
    /// machine's, and the start window of a placement. Never under two cadences of the serving loop.
    pub fn window_ms(&self) -> u64 {
        use crate::declaration::defaults::{LOOP_EVERY_MS, OFFER_STALE_AFTER_MS};
        let cadence = self.setting(&keys::LOOP_SERVE_EVERY).and_then(Value::as_map).and_then(|map| map.get("every_ms")).and_then(Value::as_int).map_or(LOOP_EVERY_MS, |ms| ms.max(0) as u64);
        crate::fit::window_of(self.setting_int(&keys::OFFER_STALE_AFTER_MS, OFFER_STALE_AFTER_MS), cadence)
    }

    /// The pack a Setting names as the filler of a port; `None` while the Setting is empty.
    pub fn filler(&self, key: &Name) -> Option<Name> {
        self.setting(key).and_then(Value::as_text).filter(|text| !text.is_empty()).and_then(|text| Name::parse(text).ok())
    }

    /// One call of a port's operation that a pack fills, read as the operation's answer form. `from`: the row whose
    /// content goes into `request`, when one does (`Call::call_of`).
    pub fn ask_port<Q: Serialize, A: DeserializeOwned>(&self, port: Name, operation: Name, filler: &Name, request: &Q, from: Option<&RowKey>) -> Result<A, PortAnswer> {
        self.ask(&PortCall::new(port, operation).filled_by(filler.clone()), request, from)
    }

    /// The same for a call already built (one that names a place).
    pub fn ask<Q: Serialize, A: DeserializeOwned>(&self, port: &PortCall, request: &Q, from: Option<&RowKey>) -> Result<A, PortAnswer> {
        match self.call_of(port, &encode(request), from) {
            PortAnswer::Answered(bytes) => postcard::from_bytes(&bytes).map_err(|_| PortAnswer::Refused(refuse(words::PORT_ANSWER_UNREADABLE, "the filler's answer does not read as the port's form"))),
            other => Err(other),
        }
    }

    /// One call of a port's operation whose request is made from the row at `from`: the call is BOUND to that row
    /// at the version this act read. A fill that is held for an ask leaves on the Owner's yes only while the row
    /// still stands so; changed or gone, the held fill ends `gate.envelope_changed` and nothing is sent; the row's
    /// erase takes what was kept of the fill. The contract's envelope names ONE row: a request made from several
    /// names the row that names the others. `None`: no row's content goes into the request (the facts a
    /// decider is told are the one exception, `placing::decide`). A row that is named and that this act's view does
    /// not show is refused here and NOTHING is sent: a call is never sent unbound for a row it names.
    pub fn call_of(&self, port: &PortCall, request: &[u8], from: Option<&RowKey>) -> PortAnswer {
        let bound = match from.map(|key| (key, self.view.get(key))) {
            Some((key, Some(row))) => Some(BoundEnvelope::of_row(key.clone(), row.version(), self.cx.actor.id)),
            Some((_, None)) => return PortAnswer::Refused(refuse(words::PORT_ROW_NOT_SHOWN, "the row this call's request is made from is not shown to this act: nothing is sent")),
            None => None,
        };
        self.core.call_port(port, request, bound.as_ref())
    }

    /// A call of a port's operation about the thing whose row stands at `beside`. Only the pack's own act names a
    /// place for the fill: a loop is judged at the vault's level, which contains no place of the world, and a filler
    /// keeps its account and its own row of the thing at such a place, so a fill judged at the vault's level finds
    /// neither. The loop names the place where the row stands, read through its view in this act. A person's call is
    /// judged where it was made.
    pub fn port_beside(&self, port: Name, operation: Name, filler: &Name, beside: &RowKey) -> PortCall {
        let call = PortCall::new(port, operation).filled_by(filler.clone());
        match self.view.get(beside) {
            Some(stands) if self.own => call.at(stands.place),
            _ => call,
        }
    }

    pub(crate) fn open_order_ids(&self) -> impl Iterator<Item = Id> {
        self.rows::<OpenRow>(&kinds::OPEN, &[])
            .into_iter()
            .filter_map(|(key, _)| Some(parted(&key)?.0))
    }

    // A retry elsewhere supersedes this machine's earlier placement, so
    // select the latest placement before filtering by machine.
    fn latest_placements_on(&self, machine: Id) -> impl Iterator<Item = (Id, u16, PlacementRow)> {
        self.open_order_ids().filter_map(move |id| {
            let (n, placement) = self.placements(id).pop()?;
            (placement.machine == machine).then_some((id, n, placement))
        })
    }

    /// The placements and the attempts of an order, by their number.
    pub fn placements(&self, order: Id) -> Vec<(u16, PlacementRow)> {
        self.numbered_rows(&kinds::PLACEMENT, order)
    }

    pub fn attempts(&self, order: Id) -> Vec<(u16, AttemptRow)> {
        self.numbered_rows(&kinds::ATTEMPT, order)
    }

    pub fn numbered_rows<T: Serialize + DeserializeOwned>(&self, table: &Name, order: Id) -> Vec<(u16, T)> {
        let prefix = part(table.clone(), order, &[]).key;
        let numbered = self.rows::<T>(table, &prefix).into_iter();
        numbered.filter_map(|(key, row)| Some((u16::from_be_bytes(parted(&key)?.1.try_into().ok()?), row))).collect()
    }

    pub fn state(&self, order: Id) -> Option<OrderStateRow> {
        self.row(&part(kinds::ORDER_STATE, order, &[]))
    }
}

/// `gpu.order.read`: the order's reference alone reads the order as before. Followed by exactly the four bytes
/// `wait`, it reads the order's wait history, after the same read of the order let the caller see it. Any other
/// tail is refused before anything is read.
fn order_verb(call: &Call, name: &Name) -> Result<Answer, Refusal> {
    if name != &verbs::ORDER_READ {
        return waits::order_answer(call, name);
    }
    let why = "the arguments do not read as the verb's form";
    let unreadable = || refuse(words::INPUT_UNREADABLE, why);
    let read = postcard::take_from_bytes::<OrderRef>(&call.input.args);
    let (OrderRef { order }, tail) = read.map_err(|_| unreadable())?;
    match tail {
        [] => orders::order_verb(call, name),
        tail if tail == crate::forms::waits::TAG => {
            orders::order_verb(call, name)?;
            waits::history(call, order)
        }
        _ => Err(unreadable()),
    }
}

/// What a port call that did not answer becomes for the caller: a wait on the held act, or the refusal.
pub(crate) fn not_answered(answer: PortAnswer) -> Result<Answer, Refusal> {
    match answer {
        PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
        other => Err(other.answered().err().unwrap_or_else(|| refuse(words::PORT_ANSWER_UNREADABLE, "the port answered in a way this entry does not read"))),
    }
}

fn read(name: &Name, call: &Call) -> Result<Answer, Refusal> {
    match name {
        n if n == &verbs::WORKLOAD_READ => orders::workload_read(call),
        n if n == &verbs::MACHINE_ADMISSION => place_exit::admission(call),
        n if n == &verbs::MACHINE_LIST => orders::machine_list(call),
        n if n == &verbs::OUTPUT_READ => orders::output_read(call),
        n if n == &verbs::BOX_QUOTE => renting::quote_read(call),
        n if n == &verbs::UNKNOWN_BOX_LIST => renting::unknown_list(call),
        _ => Err(refuse(words::NO_SUCH_ENTRY, "no such GPU read")),
    }
}

/// Only the first terminal state is shared. Look back at the private state, not
/// the notice: the loops need no power to read another pack's hearing input.
fn mirror_order_terminal(view: &dyn View, answer: &mut Answer) {
    let terminal = |row: OrderStateRow| {
        matches!(
            row.state,
            OrderState::Done | OrderState::GivenUp { .. } | OrderState::Cancelled
        )
    };
    let mut notices = std::collections::BTreeMap::new();
    for want in &answer.batch.wants {
        let Want::Put(d) = want else { continue };
        if d.key.table != kinds::ORDER_STATE {
            continue;
        }
        // A bare order key ends at the slash. Serving also uses numbered subkeys.
        let Some((order, [])) = parted(&d.key.key) else {
            continue;
        };
        if notices.contains_key(&order) || !form::decode(&d.body).is_ok_and(terminal) {
            continue;
        }
        let was_terminal = view
            .get(&d.key)
            .and_then(|row| row.read_in_form().ok())
            .is_some_and(terminal);
        if !was_terminal {
            let key = RowKey::new(kinds::ORDER_TERMINAL, d.key.key.clone());
            let notice = Draft::new(key, kinds::ORDER_TERMINAL, d.place, d.body.clone());
            notices.insert(order, Want::Put(notice));
        }
    }
    answer.batch.wants.extend(notices.into_values());
}

impl CompiledBody for GpuBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| refuse(words::NO_SUCH_ENTRY, format!("the GPU jobs pack has no entry {name}")))?;
        let call = Call { cx, view, core, input: read_input(verb, &cx.place, input)?, own: cx.is_own_act_of(&crate::PACK) };
        // First: some of the fleet's verbs are named under the order's.
        let mut answer = fleet::call(name, &call).unwrap_or_else(|| match name {
            n if n == &verbs::WORKLOAD_PIN => orders::pin(&call),
            n if n == &verbs::WORKLOAD_WITHDRAW => orders::withdraw(&call),
            n if n.is_under(&kinds::ORDER) => order_verb(&call, name),
            n if n.is_under(&kinds::RESULT) => results::verb(&call, name),
            n if n.is_under(&kinds::REPORT) => reports::verb(&call, name),
            n if n == &verbs::MACHINE_CLEAR_DRAIN => orders::clear_drain(&call),
            n if n == &jobs::LOOP_PLACE => waits::placed(&call, placing::pass(&call)?),
            n if n == &jobs::LOOP_SERVE => waits::served(&call, serving::pass(&call)?),
            n if n == &verbs::ATTEMPT_WRITE_OFF => serving::write_off(&call),
            n if n == &verbs::BOX_RENT => renting::rent(&call),
            n if n == &verbs::BOX_UP_TOLD => renting::up_told(&call),
            n if n == &verbs::BOX_WRITE_OFF => renting::write_off(&call),
            n if n == &verbs::BOX_REPORT => renting::report(&call),
            n if n == &verbs::UNKNOWN_BOX_LET_GO => renting::let_go_unknown(&call),
            n if n == &verbs::BOX_LET_GO => renting::let_go(&call),
            _ => read(name, &call),
        })?;
        mirror_order_terminal(view, &mut answer);
        Ok(answer)
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
