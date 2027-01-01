//! One inbox, one execution lane, irrespective of where a wake came from.
//!
//! The sealed intent precedes *every* write. Its random session is the owner of the
//! vault records. A resident-wide turn number serializes clocks even when their
//! inbox pages differ. Only the owner can finish that number; a later clock cannot
//! claim wakes from the next batch until the previous start has an end. Per-wake
//! records survive changes of cursor, clock and machine. A lost write answer is
//! settled by reading the record, never by assuming the writer won.

use super::{
    Busy, ClockError, ClockResult, Control, Decision, IDLE, InvalidProfile, Profile, READ, Request,
    SECOND, Store, Unavailable, Wake, boxed_turn, check_refusal_actor, definition, id, lanes,
    native, read_profile, stopping, time, valid,
};
use core_base::{Id, Purpose};
use core_memory::{RecordBody, record_id, record_key};
use core_people::words::BAD_PROOF;
use core_rows::conversation::{TABLE_TURN, Within, conversation_of, within_of};
use core_rows::memory::{TABLE_ENTITY, TABLE_RECORD};
use core_rows::scope::Place;
use core_rows::store::{Row, RowKey};
use host_door_client::fresh_name;
use native::{NativeHost, Stage};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

// Only a carrierless clock mints these sessions. Company sessions are fresh_name()
// (hex), so neither a prompt nor a wake's words can switch a company to inbox mode.
const INBOX_SESSION: &str = "inbox-";

/// The notes pack's delivery of an edit request: under its recipient's id and then its own.
const NOTE_DELIVERY: &str = "notes.edit_delivery";
/// What the notes pack makes a delivery's id of a request for.
const NOTE_DELIVERY_ID: Purpose = Purpose::new("notes.edit_delivery");

/// What is read of a request in `notes.edit_request.list`, and none of its words.
#[derive(Deserialize)]
struct OpenRequest {
    request: Id,
    note: Id,
    addressed: Id,
}

/// Where the hook answers an inbox delivery. The task itself keeps *all* the causes.
#[derive(Deserialize)]
pub struct ReplyTarget {
    pub room: Id,
    pub place: Place,
    pub turn: Id,
    pub thread: Option<Id>,
    pub message: Option<Id>,
}

fn is_note_edit(wake: &Value) -> bool {
    !wake["note_edit"].is_null() || wake["cause"]["row"]["table"] == NOTE_DELIVERY
}

/// Whether the batch of an inbox session holds an edit request on a note. Such a request is settled in its note: no
/// harness that answers in a room, its home least of all, may be given it.
pub fn has_note_edit(session: &str, task: &str) -> serde_json::Result<bool> {
    if !session.starts_with(INBOX_SESSION) {
        return Ok(false);
    }
    let batch: Vec<Value> = serde_json::from_str(task)?;
    Ok(batch.iter().any(is_note_edit))
}

/// The wakes of the first one's kind, edit requests on notes or all others, and whether any was left for a later turn:
/// so a room's answer never carries a note's, and the room turn that came beside a request is still answered.
fn of_one_kind(mut batch: Vec<Value>) -> (Vec<Value>, bool) {
    let found = batch.len();
    if let Some(note) = batch.first().map(is_note_edit) {
        batch.retain(|wake| is_note_edit(wake) == note);
    }
    let left = batch.len() < found;
    (batch, left)
}

/// Answer the last room turn in delivery order, as for a room clock. An all-event
/// batch has no room turn: the harness uses its installed home. A batch with a note's
/// edit request answers in no room ([`has_note_edit`]).
pub fn reply_target(session: &str, task: &str) -> serde_json::Result<Option<ReplyTarget>> {
    if !session.starts_with(INBOX_SESSION) {
        return Ok(None);
    }
    let batch: Vec<Value> = serde_json::from_str(task)?;
    if batch.iter().any(is_note_edit) {
        return Ok(None);
    }
    batch
        .into_iter()
        .rev()
        .find(|wake| wake["room"].is_string())
        .map(serde_json::from_value)
        .transpose()
}

/// Run one tick under a native host. The foreground loop holds the same lane
/// across ticks; an embedding host can instead reopen it in its own private home.
pub fn tick_native(path: &Path, home: &Path, host: &mut NativeHost<'_>) -> Result<(), ClockError> {
    let p = read_profile(path)?;
    valid(p.inbox && p.native.is_some())?;
    let _stop = native::HostStopGuard::push(host.stop.clone());
    let mut store = p.store_in(home)?;
    valid(host.proves(Stage::Arming, &p, None)?)?;
    let mut arming = true;
    p.inbox_tick(path, &mut store, Some(host), &mut arming)
}

pub(super) fn serve(
    p: &Profile,
    path: &Path,
    store: &mut Store,
    mut host: Option<&mut NativeHost<'_>>,
) -> ClockResult<()> {
    p.installed()?;
    if let Some(host) = host.as_deref_mut() {
        valid(host.proves(Stage::Arming, p, None)?)?;
    }
    boxed_turn::tidy_last(p, store);
    let mut arming = true;
    while !stopping() {
        let began = Instant::now();
        if arming {
            p.installed()?;
        }
        match p.inbox_tick(path, store, host.as_deref_mut(), &mut arming) {
            Ok(()) => {}
            Err(Unavailable) => {
                if store.failed() {
                    return Err(Unavailable);
                }
            }
            Err(InvalidProfile) => {
                if arming {
                    return Err(InvalidProfile);
                }
            }
            Err(Busy) => return Err(Busy),
        }
        while !stopping() && began.elapsed() < IDLE {
            std::thread::sleep(
                IDLE.saturating_sub(began.elapsed())
                    .min(Duration::from_millis(50)),
            );
        }
    }
    Ok(())
}

fn decode<T: DeserializeOwned>(value: Value) -> ClockResult<T> {
    serde_json::from_value(value).map_err(|_| Unavailable)
}

fn wake_id(wake: &Value) -> ClockResult<&str> {
    wake["wake"].as_str().filter(|s| id(s)).ok_or(Unavailable)
}

impl Profile {
    // Only the Owner's control comes from talk. A room's own due line, cursor,
    // entry or stop-turn cannot manufacture or take an inbox wake.
    pub(super) fn inbox_policy(&self, name: &str, reply: &Value) -> ClockResult<Option<Wake>> {
        if reply.get("error").is_some() && reply.get("result").is_some() {
            return Ok(None);
        }
        if let Some(word) = reply["error"]["data"]["word"].as_str() {
            check_refusal_actor(reply, &self.lead)?;
            if word == BAD_PROOF.as_str() {
                return Ok(None);
            }
            return Err(InvalidProfile);
        }
        if reply["result"]["answer"] != "done" {
            return Ok(None);
        }
        valid(self.reads_as_lead(READ, name, reply)?)?;
        let mut w: Wake = decode(reply["result"]["output"].clone())?;
        if w.live().is_some() && !w.taken {
            w.line = "nothing due".into();
            w.stop_turn = None;
            if let Some(clock) = &mut w.clock {
                clock.due_token = None;
            }
        } else {
            w.clock = None;
        }
        Ok(Some(w))
    }

    fn policy(&self) -> ClockResult<Option<(Box<Control>, u64)>> {
        if stopping() {
            return Ok(None);
        }
        self.installed()?;
        self.check_door()?;
        let name = fresh_name();
        let reply = self.call(&self.lead_key, READ, self.wake_args(None), &name)?;
        let Some(w) = self.inbox_policy(&name, &reply)? else {
            return Err(Unavailable);
        };
        let at = reply["result"]["receipt"]["at"]
            .as_u64()
            .ok_or(Unavailable)?;
        Ok(w.clock.map(|c| (c, at)))
    }

    fn as_resident(&self, verb: &str, args: Value) -> ClockResult<Value> {
        let name = fresh_name();
        let mut reply = self.call(&self.lead_key, verb, args, &name)?;
        if !self.reads_as_lead(verb, &name, &reply)? {
            return Err(Unavailable);
        }
        Ok(reply["result"]["output"].take())
    }

    /// Call `verb` as the resident, distinguishing transient transport/`bad_proof` errors (`Err`)
    /// from verified vault refusals (`Ok(None)`).
    fn as_resident_or_refused(&self, verb: &str, args: Value) -> ClockResult<Option<Value>> {
        let name = fresh_name();
        let mut reply = self.call(&self.lead_key, verb, args, &name)?;
        if reply.get("error").is_some() && reply.get("result").is_some() {
            return Err(Unavailable);
        }
        if let Some(word) = reply["error"]["data"]["word"].as_str() {
            check_refusal_actor(&reply, &self.lead)?;
            if word == BAD_PROOF.as_str() {
                return Err(Unavailable);
            }
            return Ok(None);
        }
        if reply["result"]["answer"] != "done" {
            return Err(Unavailable);
        }
        valid(self.reads_as_lead(verb, &name, &reply)?)?;
        Ok(Some(reply["result"]["output"].take()))
    }

    fn row(&self, key: &RowKey) -> ClockResult<Option<Value>> {
        let mut seen = self.as_resident("memory.read_row", json!(key))?;
        if seen.is_null() {
            return Ok(None);
        }
        valid(seen["key"] == json!(key))?;
        Ok(Some(seen["row"].take()))
    }

    fn origin(&self, kind: &str, key: impl std::fmt::Display) -> String {
        format!("clock.inbox.{kind}:{}:{key}", self.lead)
    }

    fn mark(&self, origin: &str) -> ClockResult<Option<(String, String)>> {
        let key = record_key(record_id(&TABLE_RECORD, origin.as_bytes()));
        let Some(mut row) = self.row(&key)? else {
            return Ok(None);
        };
        // The door opens Memory's record bodies as JSON. Plain table bodies
        // (including a conversation below) are still their stored bytes.
        let body: RecordBody = decode(row["body"].take())?;
        valid(
            row["place"] == json!(self.place)
                && row["kind"] == TABLE_RECORD.as_str()
                && body.writer.id.to_hex() == self.lead,
        )?;
        let basis: Id = decode(row["stamp"]["basis"].take())?;
        Ok(Some((body.text, basis.to_hex())))
    }

    /// The receipt of this session's write, including one made before a stop.
    fn claim(&self, origin: &str, session: &str) -> ClockResult<Option<String>> {
        let owned = |(by, receipt): (String, String)| (by == session).then_some(receipt);
        if let Some(found) = self.mark(origin)? {
            return Ok(owned(found));
        }
        let name = fresh_name();
        let args = json!({
            "kind": TABLE_RECORD, "origin": origin.as_bytes(), "text": session,
            "fields": {}, "source": "Observed", "level": 0, "written_from": [],
        });
        let put = "memory.put_record";
        let reply = self.call(&self.lead_key, put, args, &name)?;
        if self.reads_as_lead(put, &name, &reply)? {
            let r = &reply["result"];
            valid(r["output"] == json!(record_key(record_id(&TABLE_RECORD, origin.as_bytes()))))?;
            let receipt = r["receipt"]["id"]
                .as_str()
                .filter(|s| id(s))
                .ok_or(Unavailable)?;
            return Ok(Some(receipt.to_owned()));
        }
        // A refusal alone is not proof that somebody else won.
        self.mark(origin)?.map(owned).ok_or(Unavailable)
    }

    /// Release only after the local end is durable. Repeating this after a crash is harmless.
    fn completed(&self, store: &Store) -> ClockResult<(u64, Value)> {
        valid(store.held_inbox(&self.lead)?.is_none())?;
        let mut events = store.events().iter().rev();
        let Some(start) = events.find(|e| e["kind"] == "start") else {
            return Ok((0, json!([])));
        };
        let session = start["session"].as_str().ok_or(Unavailable)?;
        let n = start["takes"].as_u64().ok_or(Unavailable)?;
        let end = store
            .events()
            .iter()
            .rev()
            .find(|e| e["kind"] == "end" && e["session"] == session)
            .ok_or(InvalidProfile)?;
        valid(!matches!(
            end["outcome"].as_str(),
            Some("refused" | "stopped-before-run")
        ))?;
        let owner = store.inbox_turn_owner(session)?;
        valid(self.claim(&self.origin("end", n), &owner)?.is_some())?;
        Ok((n, start["cursor"].clone()))
    }

    fn finish_completed(&self, store: &Store) -> ClockResult<()> {
        if store.events().last().is_some_and(|e| {
            e["kind"] == "end"
                && !matches!(
                    e["outcome"].as_str(),
                    Some("refused" | "stopped-before-run")
                )
        }) {
            self.completed(store)?;
        }
        Ok(())
    }

    fn sampled_lead(&self) -> ClockResult<Option<Option<definition::Sampled>>> {
        match self.lead_within(2 * SECOND, Profile::lead_ready) {
            Ok(Some(sampled)) => Ok(Some(sampled)),
            Ok(None) | Err(InvalidProfile) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The first turn not yet ended, only if nobody else is taking or running it.
    fn free_after(&self, mut n: u64) -> ClockResult<Option<u64>> {
        loop {
            let next = n.checked_add(1).ok_or(Unavailable)?;
            let Some((by, _)) = self.mark(&self.origin("turn", next))? else {
                return Ok(Some(n));
            };
            if !self
                .mark(&self.origin("end", next))?
                .is_some_and(|(owner, _)| owner == by)
            {
                return Ok(None);
            }
            n = next;
        }
    }

    /// Keep the whole cause, including optional fields such as job. Turn keys
    /// begin with a conversation id, *not* a room id: ask Memory for its roster.
    /// Definite unreadable or out-of-scope wakes return `Ok(None)` so `drain` skips
    /// only them; transient door/proof errors return `Err(Unavailable)`.
    fn cause(&self, mut wake: Value) -> ClockResult<Option<Value>> {
        let key: RowKey = decode(wake["cause"]["row"].clone())?;
        let first = key.key.get(..33).and_then(Id::from_stored);
        if key.table == TABLE_TURN {
            let Some(conversation) = conversation_of(&key) else {
                return Ok(None);
            };
            let Some(raw) = self.row(&conversation)? else {
                return Ok(None);
            };
            let row: Row = decode(raw)?;
            let Some(Some(Within::Room(room))) = within_of(&row.body) else {
                return Ok(None);
            };
            let Some(turn) = key.key.get(33..).and_then(Id::from_stored) else {
                return Ok(None);
            };
            if !row.place.is_inside(&self.place) {
                return Ok(None);
            }
            let mut at = self.clone();
            at.place = row.place;
            let Some(shown) =
                at.as_resident_or_refused("talk.read.turn", json!({"room":room, "turn":turn}))?
            else {
                return Ok(None);
            };
            let seen = &shown["turn"];
            if seen["turn"] != json!(turn) || seen["row"]["room"] != json!(room) {
                return Ok(None);
            }
            wake["room"] = json!(room);
            wake["place"] = json!(row.place);
            wake["turn"] = json!(turn);
            wake["thread"] = seen["row"]["thread"].clone();
            if self.reply_in_thread && wake["thread"].is_null() {
                wake["thread"] = json!(turn);
            }
            wake["message"] = seen["messages"][0]["message"].clone();
        } else if key.table.as_str() == NOTE_DELIVERY {
            let Some(told) = self.note_edit(&key, &wake)? else {
                return Ok(None);
            };
            wake["note_edit"] = told;
        } else if key.table.as_str() == "timers.occurrence" {
            let Some(timer) = first else {
                return Ok(None);
            };
            wake["timer"] = json!(timer);
        } else if let Some(subject) = first {
            wake["subject"] = json!(subject);
            let last = key.key.len() - 33;
            if let Some(event) = Id::from_stored(&key.key[last..]) {
                wake["event"] = json!(event);
            }
        }
        Ok(Some(wake))
    }

    /// The ids of the edit request that a delivery brings: its words are for the seat to read, under its own key.
    /// `dispatch.inbox` gave the wake only once the delivery's contract, its two people and its key agreed, and named
    /// the note and the place. `memory.read_row` opens no pack's own table, so the request comes from the note's open
    /// ones: the notes pack makes the delivery's id from it. `None`: it waits no more, or is not shown.
    fn note_edit(&self, key: &RowKey, wake: &Value) -> ClockResult<Option<Value>> {
        let delivery: Id = decode(wake["wake"].clone())?;
        let lead: Id = decode(json!(self.lead))?;
        let place: Place = decode(wake["place"].clone())?;
        let from: Option<RowKey> = decode(wake["from"].clone())?;
        let Some(note) = from
            .filter(|from| from.table == TABLE_ENTITY)
            .and_then(|from| Id::from_stored(&from.key))
        else {
            return Ok(None);
        };
        if key.key != [lead.to_stored(), delivery.to_stored()].concat()
            || !place.is_inside(&self.place)
        {
            return Ok(None);
        }
        let mut at = self.clone();
        at.place = place;
        let asked = json!({"note": note, "state": "Open", "count": 512});
        let Some(open) = at.as_resident_or_refused("notes.edit_request.list", asked)? else {
            return Ok(None);
        };
        let open: Vec<OpenRequest> = decode(open)?;
        let found = open.into_iter().find(|open| {
            open.note == note
                && open.addressed == lead
                && Id::of(NOTE_DELIVERY_ID, &[&open.request.to_stored()]) == delivery
        });
        Ok(found.map(|open| {
            json!({
                "delivery_id": delivery,
                "request": open.request,
                "note": note,
                "place": place,
            })
        }))
    }

    fn drain(&self, mut cursor: Value) -> ClockResult<(Vec<Value>, Value)> {
        const PAGE: usize = 100;
        let mut batch = Vec::new();
        loop {
            let args = json!({"agent":self.lead,"cursor":cursor,"size":PAGE});
            let mut page = self.as_resident("dispatch.inbox", args)?;
            let wakes: Vec<Value> = decode(page["wakes"].take())?;
            let next = page["cursor"].take();
            valid(next.is_array() && (wakes.is_empty() || next != cursor))?;
            cursor = next;
            let more = wakes.len() == PAGE;
            for wake in wakes {
                // A harness of the command line answers in a room. A request on a note stays open for a native host.
                if self.native.is_none() && is_note_edit(&wake) {
                    continue;
                }
                if self.mark(&self.origin("take", wake_id(&wake)?))?.is_none()
                    && let Some(cause) = self.cause(wake)?
                {
                    batch.push(cause);
                }
            }
            if !more {
                return Ok((batch, cursor));
            }
        }
    }

    fn prepare(
        &self,
        store: &mut Store,
        c: &Control,
        at: u64,
        host: Option<&mut NativeHost<'_>>,
    ) -> ClockResult<Option<(Request, Option<definition::Sampled>)>> {
        let (n, cursor) = self.completed(store)?;
        let Some(prior_takes) = self.free_after(n)? else {
            return Ok(None);
        };
        let (batch, drained) = self.drain(cursor.clone())?;
        let (batch, left) = of_one_kind(batch);
        // What is left is found again from the old cursor; what this turn takes is marked and passed over.
        let cursor = if left { cursor } else { drained };
        let Some(first) = batch.first() else {
            return Ok(None);
        };
        if let Some(host) = host
            && !host.proves(
                Stage::BeforeTake,
                self,
                native::Due::of(self, None, c.deadline_s),
            )?
        {
            return Ok(None);
        }
        let Some(sampled) = self.sampled_lead()? else {
            return Ok(None);
        };
        if stopping() || self.installed().is_err() {
            return Ok(None);
        }
        let session = format!("{INBOX_SESSION}{}", fresh_name());
        let req = Request {
            call: format!("clock-inbox/{session}"),
            session,
            lead: self.lead.clone(),
            carrier: String::new(),
            due_token: wake_id(first)?.to_owned(),
            reason: Value::Array(batch).to_string(),
            prior_takes,
            gap_s: c.gap_s,
            per_hour: c.per_hour,
            busy: false,
        };
        let control = (c.stop_revision.as_str(), c.deadline_s);
        let decision = store.admit_inbox(&req, time()?, control, cursor, at)?;
        Ok((decision == Decision::Admit).then_some((req, sampled)))
    }

    fn retry_held(
        &self,
        path: &Path,
        store: &mut Store,
        c: &Control,
        held: super::record::InboxHeld,
        host: Option<&mut NativeHost<'_>>,
    ) -> ClockResult<()> {
        let now = time()?;
        if held.reset_ms.is_some_and(|reset_ms| now.wall_ms < reset_ms) {
            return Ok(());
        }
        let Some(sampled) = self.sampled_lead()? else {
            return Ok(());
        };
        if stopping() || self.installed().is_err() {
            return Ok(());
        }
        let Some((live, at)) = self.policy()? else {
            return Ok(());
        };
        if live.stop_revision != c.stop_revision {
            return Ok(());
        }
        let retry_now = time()?;
        if held
            .reset_ms
            .is_some_and(|reset_ms| retry_now.wall_ms < reset_ms)
        {
            return Ok(());
        }
        let req = Request {
            session: format!("{INBOX_SESSION}{}", fresh_name()),
            call: held.held.call.clone(),
            lead: self.lead.clone(),
            carrier: String::new(),
            due_token: held.held.due_token.clone(),
            reason: held.held.reason.clone(),
            prior_takes: held.held.takes.saturating_sub(1),
            gap_s: live.gap_s,
            per_hour: live.per_hour,
            busy: false,
        };
        let control = (live.stop_revision.as_str(), live.deadline_s);
        if store.retry_inbox(&held, &req, retry_now, control, at)? != Decision::Admit {
            return Ok(());
        }
        let resolved =
            definition::resolve_again(sampled.as_ref(), self.entries.as_deref(), &held.held.choice);
        if let Some(host) = host {
            native::run(
                self,
                store,
                &req,
                &live,
                &held.held.receipt,
                held.held.takes,
                &req.reason,
                &resolved,
                Vec::new(),
                host,
            )?;
        } else {
            valid(self.native.is_none())?;
            self.run(path, store, &req, &live, &req.reason, &resolved)?;
        }
        self.finish_completed(store)
    }

    fn take_batch(
        &self,
        store: &mut Store,
        req: &Request,
        won: bool,
        c: &Control,
        batch: &[Value],
    ) -> ClockResult<Option<String>> {
        let stands = || {
            self.policy()
                .map(|live| live.is_some_and(|(now, _)| now.stop_revision == c.stop_revision))
        };
        if !stands()? {
            return Ok(None);
        }
        let n = req.prior_takes + 1;
        let Some(_) = self.claim(&self.origin("turn", n), &req.session)? else {
            valid(!won)?;
            store.close(&req.session, "no-take", None, None, None)?;
            return Ok(None);
        };
        let mut receipt = None;
        for wake in batch {
            if !stands()? {
                return Ok(None);
            }
            let origin = self.origin("take", wake_id(wake)?);
            let proof = self.claim(&origin, &req.session)?.ok_or(Unavailable)?;
            receipt.get_or_insert(proof);
        }
        let receipt = receipt.ok_or(Unavailable)?;
        if !won {
            store.won(&req.session, n, &receipt, &req.reason)?;
        }
        Ok(Some(receipt))
    }

    fn inbox_tick(
        &self,
        path: &Path,
        store: &mut Store,
        mut host: Option<&mut NativeHost<'_>>,
        arming: &mut bool,
    ) -> ClockResult<()> {
        if stopping() {
            return Ok(());
        }
        let Some((c, at)) = self.policy()? else {
            if !stopping() {
                *arming = false;
            }
            return Ok(());
        };
        *arming = false;
        let (req, won, sampled) = match store.pending_inbox()? {
            Some((req, won)) => {
                if let Some(host) = host.as_deref_mut()
                    && !host.proves(
                        Stage::BeforeTake,
                        self,
                        native::Due::of(self, None, c.deadline_s),
                    )?
                {
                    return Ok(());
                }
                let Some(sampled) = self.sampled_lead()? else {
                    return Ok(());
                };
                (req, won, sampled)
            }
            None => {
                if let Some(held) = store.held_inbox(&self.lead)? {
                    self.retry_held(path, store, &c, held, host)?;
                    return Ok(());
                }
                let Some((req, sampled)) = self.prepare(store, &c, at, host.as_deref_mut())? else {
                    return Ok(());
                };
                (req, false, sampled)
            }
        };
        let batch: Vec<Value> = serde_json::from_str(&req.reason).map_err(|_| Unavailable)?;
        let Some(receipt) = self.take_batch(store, &req, won, &c, &batch)? else {
            return Ok(());
        };
        if stopping() {
            return Ok(());
        }
        let resolved = definition::resolve(sampled.as_ref(), self.entries.as_deref(), None);
        if let Some(host) = host {
            native::run(
                self,
                store,
                &req,
                &c,
                &receipt,
                req.prior_takes + 1,
                &req.reason,
                &resolved,
                Vec::new(),
                host,
            )?;
        } else {
            valid(self.native.is_none())?;
            self.run(path, store, &req, &c, &req.reason, &resolved)?;
        }
        self.finish_completed(store)
    }

    /// Route the hook, not the lease. Claude's MCP configuration follows the
    /// room, but its fixed harness session stays put. A box uses its own relay.
    pub(super) fn route(&self, t: &mut super::turn::Turn) -> ClockResult<()> {
        if !self.inbox {
            return Ok(());
        }
        valid(!has_note_edit(&t.session, &t.task).map_err(|_| Unavailable)?)?;
        let Some(target) = reply_target(&t.session, &t.task).map_err(|_| Unavailable)? else {
            return Ok(());
        };
        t.thread = target.thread.map(|id| id.to_hex());
        t.answers = target.thread.and(target.message).map(|id| id.to_hex());
        t.room = target.room.to_hex();
        t.place = json!(target.place).to_string();
        if !self.uses_box() && (t.room != self.room || target.place != self.place) {
            // The lane kit is written beside the home workspace. Neither its
            // parent nor the room directory may alias the resident's key.
            let root = self.new.with_added_extension("lanes");
            valid(self.new.to_str().is_some() && self.new == self.new.canonicalize()?)?;
            valid(super::disjoint(&root, &self.lead_key.canonicalize()?))?;
            super::record::create_dir(&root)?;
            super::record::create_dir(&root.join(&t.room))?;
            t.new = lanes::lane_workspace(self, &t.room, target.place)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod note_edits {
    use super::*;
    use crate::clock::hold_defect_tests::{Seat, answered, native_profile, seat_probe, test_id};
    use crate::test_door::TestDoor;

    const INBOX: &str = "inbox-one";

    /// The wake of the one request of these tests, as `dispatch.inbox` gives it to `lead`.
    fn note_wake(lead: &str, place: Place) -> Value {
        let lead: Id = decode(json!(lead)).unwrap();
        let delivery = Id::of(NOTE_DELIVERY_ID, &[&test_id(0x52).to_stored()]);
        let key = [lead.to_stored(), delivery.to_stored()].concat();
        let key = RowKey::new(core_base::register::Name::new(NOTE_DELIVERY), key);
        json!({"wake": delivery, "cause": {"kind": NOTE_DELIVERY, "row": key}, "at": 7, "place": place,
            "from": RowKey::by_id(TABLE_ENTITY, test_id(0x53))})
    }

    fn open_request(lead: &str) -> Value {
        json!({"request": test_id(0x52), "note": test_id(0x53), "addressed": lead,
            "instruction": "ZEPHYRINE", "before": "ZEPHYRINE"})
    }

    fn room_wake() -> Value {
        json!({"wake": test_id(0x42), "room": test_id(2), "place": Place::whole_world(test_id(0x11)),
            "turn": test_id(0x43), "thread": null, "message": test_id(0x44)})
    }

    /// A profile of a door that gives these open requests (`null`: it refuses the read) and, in the inbox, these wakes.
    fn door(seat: &Seat, open: Value, wakes: Vec<Value>) -> (Profile, TestDoor) {
        let path = seat.profile_path.with_file_name("notes-door");
        let p = Profile {
            seats: path.clone(),
            ..seat.profile.clone()
        };
        let (vault, lead, place) = (p.vault.clone(), p.lead.clone(), p.place);
        let door = TestDoor::with_rpc(
            &path,
            move |method, params| seat_probe(method, params, &vault),
            move |verb, call| {
                let output = match verb {
                    "notes.edit_request.list" if open.is_null() => {
                        let receipt = json!({"actor": {"kind": "Person", "id": lead}});
                        let data = json!({"word": "notes.no_such_note", "receipt": receipt});
                        return Some(json!({"error": {"data": data}}));
                    }
                    "notes.edit_request.list" => {
                        let asked = json!({"note": test_id(0x53), "state": "Open", "count": 512});
                        assert_eq!(call["args"], asked);
                        open.clone()
                    }
                    "dispatch.inbox" => json!({"wakes": wakes, "cursor": [{"at": 7}]}),
                    // No row is marked as taken; the client also asks whether the door is there.
                    _ => Value::Null,
                };
                Some(answered(verb, call, &lead, place, output))
            },
        );
        (p, door)
    }

    #[test]
    fn a_notes_wake_is_told_in_the_ids_of_its_open_request_alone() {
        let seat = Seat::open("", true, None);
        let (lead, place) = (seat.profile.lead.clone(), seat.profile.place);
        let good = note_wake(&lead, place);
        let told = |wake: &Value, open: Value| {
            let (p, _door) = door(&seat, open, vec![]);
            p.cause(wake.clone()).unwrap()
        };
        let asked = open_request(&lead);
        let other = json!({"request": test_id(0x54), "note": test_id(0x53), "addressed": lead});
        let mut want = good.clone();
        want["note_edit"] = json!({"delivery_id": good["wake"], "request": test_id(0x52),
            "note": test_id(0x53), "place": place});
        assert_eq!(told(&good, json!([other, asked])), Some(want));

        let edited = |at: &str, to: Value| {
            let mut edited = json!({"wake": good, "open": asked});
            *edited.pointer_mut(at).unwrap() = to;
            told(&edited["wake"], json!([edited["open"]]))
        };
        let elsewhere = Place::whole_world(test_id(0x67));
        let record = RowKey::by_id(TABLE_RECORD, test_id(0x53));
        for (at, to) in [
            ("/wake/wake", json!(test_id(0x66))),
            ("/wake/place", json!(elsewhere)),
            ("/wake/from", json!(record)),
            ("/wake/from", Value::Null),
            ("/wake/cause/row/key", json!([1, 2, 3])),
            (
                "/wake/cause/row",
                note_wake(&test_id(0x66).to_hex(), place)["cause"]["row"].clone(),
            ),
            ("/open/request", json!(test_id(0x54))),
            ("/open/note", json!(test_id(0x54))),
            ("/open/addressed", json!(test_id(0x66))),
        ] {
            assert_eq!(edited(at, to), None, "{at}");
        }
        // Settled since, and not shown to the resident.
        assert_eq!(told(&good, json!([])), None);
        assert_eq!(told(&good, Value::Null), None);
    }

    #[test]
    fn a_batch_with_a_notes_wake_is_answered_in_no_room() {
        let seat = Seat::open("", true, None);
        let mut note = note_wake(&seat.profile.lead, seat.profile.place);
        let room = room_wake();
        for told in [false, true] {
            if told {
                note["note_edit"] = json!({"note": test_id(0x53)});
            }
            for batch in [json!([note]), json!([note, room]), json!([room, note])] {
                let task = batch.to_string();
                assert!(reply_target(INBOX, &task).unwrap().is_none());
                assert!(has_note_edit(INBOX, &task).unwrap());
                // A house session's words are no batch, whatever stands in them.
                assert!(!has_note_edit("abcdef", &task).unwrap());
                let mut turn = seat.profile.turn(INBOX, &task, None);
                assert!(seat.profile.route(&mut turn).is_err());
            }
        }
        let task = json!([room]).to_string();
        let target = reply_target(INBOX, &task).unwrap().unwrap();
        assert_eq!(target.room, test_id(2));
        assert!(!has_note_edit(INBOX, &task).unwrap());

        // Each turn takes one kind, the first one's, and knows that it left the other.
        let taken = |batch: &[&Value]| of_one_kind(batch.iter().copied().cloned().collect());
        assert_eq!(
            taken(&[&note, &room, &note]),
            (vec![note.clone(), note.clone()], true)
        );
        assert_eq!(taken(&[&room, &note]), (vec![room.clone()], true));
        assert_eq!(taken(&[&room]), (vec![room.clone()], false));
        assert_eq!(taken(&[]), (vec![], false));
    }

    #[test]
    fn only_a_native_clock_takes_a_notes_wake_from_the_inbox() {
        let seat = Seat::open("", false, None);
        let lead = &seat.profile.lead;
        let wakes = vec![note_wake(lead, seat.profile.place)];
        let (mut p, _door) = door(&seat, json!([open_request(lead)]), wakes);
        let (batch, cursor) = p.drain(json!([])).unwrap();
        assert!(batch.is_empty());
        assert_eq!(cursor, json!([{"at": 7}]));
        p.native = native_profile(&seat, &seat.profile.seats).native;
        let (batch, _) = p.drain(json!([])).unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0]["note_edit"]["request"], json!(test_id(0x52)));
    }
}
