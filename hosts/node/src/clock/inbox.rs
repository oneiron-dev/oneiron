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
use core_base::Id;
use core_memory::{RecordBody, record_id, record_key};
use core_people::words::BAD_PROOF;
use core_rows::conversation::{TABLE_TURN, Within, conversation_of, within_of};
use core_rows::memory::TABLE_RECORD;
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

/// Where the hook answers an inbox delivery. The task itself keeps *all* the causes.
#[derive(Deserialize)]
pub struct ReplyTarget {
    pub room: Id,
    pub place: Place,
    pub turn: Id,
    pub thread: Option<Id>,
    pub message: Option<Id>,
}

/// Answer the last room turn in delivery order, as for a room clock. An all-event
/// batch has no room turn: the harness uses its installed home.
pub fn reply_target(session: &str, task: &str) -> serde_json::Result<Option<ReplyTarget>> {
    if !session.starts_with(INBOX_SESSION) {
        return Ok(None);
    }
    let batch: Vec<Value> = serde_json::from_str(task)?;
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
        let (batch, cursor) = self.drain(cursor)?;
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
            epoch: 0,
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
            epoch: 0,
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
