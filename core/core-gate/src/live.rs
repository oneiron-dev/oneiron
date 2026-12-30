//! One observed wait, one live reply. Only the normal dispatch can create a receiver;
//! starting a job takes its destination, not a subscription. Progress has no write handle.

use crate::effect::{IntentKey, rows, words};
use crate::host::named::{End, Event, Job};
use crate::{
    CallAnswer, CallId, CallReq, Gate, Times, call, commit, judge, kinds, verbs::VerbBody,
};
use core_base::Id;
use core_base::register::Refusal;
use core_pack_api::outside::named::{Frame, Outcome, Piece, Reader};
use core_pack_api::{FarAnswer, VerbMark};
use core_rows::store::{RowKey, View};
use core_secret::broker::{PlacedRequest, ReleasePrefix};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError, Weak};

#[cfg(test)]
mod tests;

type Inbox = Mutex<Vec<Vec<u8>>>;
pub(crate) type Observers = Mutex<BTreeMap<IntentKey, Weak<Inbox>>>;

/// The only strong reference to a call's unread events. Dropping it detaches.
pub struct Receiver(Arc<Inbox>);

impl Receiver {
    pub fn drain(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Dispatch with exactly the challenge and clock of `Gate::call_asked_at`. A repeat can
/// also answer Held, so freshness is read *before* dispatch, on the same Gate thread.
pub fn call_observing(
    gate: &mut Gate,
    req: CallReq,
    asked: Times,
    times: Times,
) -> (CallAnswer, Option<Receiver>) {
    let call = req.call;
    let row = gate.verbs.get(&req.verb);
    let watched = row.is_some_and(|row| row.entry.marks.contains(&VerbMark::WatchedLive));
    let fresh = commit::find_call(&gate.store.snapshot(), &call).is_none();
    let answer = gate.call_asked_at(req, asked, times);
    let duplex_wait = |gate: &Gate, call: CallId| {
        let view = gate.store.snapshot();
        awaited(&view, call)
            .and_then(|key| rows::read_intent(&view, &key).ok().flatten())
            .is_some_and(|row| core_pack_api::outside::duplex::Frame::read(&row.request).is_ok())
    };
    let receiver = match &answer {
        CallAnswer::Held { receipt, .. }
            if fresh && receipt.call == call && (watched || duplex_wait(gate, call)) =>
        {
            bind(gate, call)
        }
        _ => None,
    };
    (answer, receiver)
}

pub(crate) fn awaited_key(view: &dyn View, call: CallId) -> Option<IntentKey> {
    awaited(view, call)
}

fn bind(gate: &mut Gate, call: CallId) -> Option<Receiver> {
    let key = awaited(&gate.store.snapshot(), call)?;
    let inbox = Arc::new(Inbox::default());
    let destinations = gate.live.get_mut().unwrap_or_else(PoisonError::into_inner);
    destinations.retain(|_, queue| queue.strong_count() != 0);
    destinations.insert(key, Arc::downgrade(&inbox));
    Some(Receiver(inbox))
}

/// Follow only the chain committed by this call. Each child must name the parent
/// and be the very act that parent waits on. No check-in hold alone is a send.
fn awaited(view: &dyn View, mut call: CallId) -> Option<IntentKey> {
    let mut waits: BTreeMap<_, _> = view
        .scan(&kinds::TABLE_WAITING, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<call::WaitingAct>())
        .map(|wait| (judge::held_of(wait.call), wait))
        .collect();
    while let Some(wait) = waits.remove(&judge::held_of(call)) {
        if let Some(child) = waits.get(&wait.inner) {
            (child.origin.outer() == Some(call)).then_some(())?;
            call = child.call;
        } else {
            return rows::intents_of_act(view, &call)
                .ok()?
                .into_iter()
                .map(|i| i.key)
                .find(|key| key.awaited() == wait.inner);
        }
    }
    None
}

/// Once a terminal is returned there is no job or reader left to drain again.
pub struct Stream(Option<Active>);

struct Active {
    boot: Id,
    sources: Vec<(RowKey, Id)>,
    job: Box<dyn Job>,
    placed: Option<PlacedRequest>,
    reply: Reply,
}

/// Take one already started job. Only the installed body of the sending verb
/// reads its reply. An unobserved send still gives its ordinary outcome.
pub fn start(
    gate: &Gate,
    key: IntentKey,
    frame: &Frame,
    job: Box<dyn Job>,
    placed: Option<PlacedRequest>,
) -> Result<Stream, Refusal> {
    let intent = rows::read_intent(&gate.store.snapshot(), &key)?;
    let reader = installed_reader(gate, intent.as_ref(), frame).ok_or_else(|| {
        Refusal::new(
            words::REQUEST_NOT_DECLARED,
            "no installed reader for this named reply",
        )
    })?;
    let inbox = gate
        .live
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&key)
        .unwrap_or_default();
    let sources = intent
        .map(|mut i| {
            if let Some(bound) = i.bound {
                i.read.push((bound.row, bound.revision));
            }
            i.read
        })
        .unwrap_or_default();
    let reply = Reply {
        reader: Some(reader),
        headed: false,
        wire: Wire::default(),
        preview: Preview::new(inbox),
    };
    Ok(Stream(Some(Active {
        boot: gate.boot,
        sources,
        job,
        placed,
        reply,
    })))
}

fn installed_reader(
    gate: &Gate,
    intent: Option<&rows::IntentRow>,
    frame: &Frame,
) -> Option<Box<dyn Reader>> {
    if let Some(intent) = intent {
        let VerbBody::Pack(body) = &gate.verbs.get(&intent.verb)?.body else {
            return None;
        };
        if intent.sent_by.as_ref() != Some(&body.pin()) {
            return None;
        }
        return body.named_reader(frame);
    }
    // A standalone job has no wait to observe. Only active bodies can read it.
    gate.bodies
        .iter()
        .filter(|body| gate.verbs.runs_here(&body.pin().name))
        .find_map(|body| body.named_reader(frame))
}

/// Check the same source marks as an awaited send, even if the caller still has
/// its grant. Access is sampled again after callbacks, not just before the drain.
pub fn pump(gate: &Gate, stream: &mut Stream, access: &dyn Fn() -> bool) -> Option<Outcome> {
    pump_with_placed(gate, stream, None, access)
}

/// [`pump`] carrying the active send's [`PlacedRequest`] so streamed SSE deltas, previews, and
/// reconstructed answers are stripped and checked against the placed login without cloning it.
pub fn pump_with_placed(
    gate: &Gate,
    stream: &mut Stream,
    placed: Option<&PlacedRequest>,
    access: &dyn Fn() -> bool,
) -> Option<Outcome> {
    let active = stream.0.as_mut()?;
    let outcome = match active.advance(gate, placed, access) {
        Ok(done) => done?,
        Err(()) => {
            active.reply.preview.discard();
            Outcome::Unknown
        }
    };
    stream.0 = None;
    Some(outcome)
}

impl Active {
    fn advance(
        &mut self,
        gate: &Gate,
        placed: Option<&PlacedRequest>,
        access: &dyn Fn() -> bool,
    ) -> Result<Option<Outcome>, ()> {
        let checks = Checks {
            gate,
            placed: placed.or(self.placed.as_ref()),
            access,
        };
        checks.allowed()?;
        let view = gate.store.snapshot();
        if gate.boot != self.boot
            || self
                .sources
                .iter()
                .any(|(key, rev)| !call::read_stands(&view, key, rev))
        {
            return Err(());
        }
        for event in self.job.drain() {
            if let Some(outcome) = self.reply.accept(&checks, event)? {
                return Ok(Some(outcome));
            }
        }
        checks.allowed()?;
        Ok(None)
    }
}

struct Checks<'a> {
    gate: &'a Gate,
    placed: Option<&'a PlacedRequest>,
    access: &'a dyn Fn() -> bool,
}

impl Checks<'_> {
    fn allowed(&self) -> Result<(), ()> {
        (self.access)().then_some(()).ok_or(())
    }

    fn prefix(&self) -> ReleasePrefix<'_> {
        self.gate.renewed.prefix(&self.gate.keystore, self.placed)
    }

    fn clean(&self, bytes: &[u8]) -> bool {
        self.gate
            .renewed
            .released(&self.gate.keystore, self.placed, bytes)
            .is_ok_and(|out| out == bytes)
    }

    fn headers(&self, raw: &[(String, String)]) -> Vec<(String, String)> {
        let mut handed = FarAnswer::handed(raw.iter().map(|(n, v)| (n.as_str(), v.as_str())));
        handed.retain(|(n, v)| self.clean(n.as_bytes()) && self.clean(v.as_bytes()));
        handed
    }
}

struct Reply {
    reader: Option<Box<dyn Reader>>,
    headed: bool,
    wire: Wire,
    preview: Preview,
}

impl Reply {
    fn accept(&mut self, checks: &Checks, event: Event) -> Result<Option<Outcome>, ()> {
        checks.allowed()?;
        match event {
            Event::Head { status, headers } if !self.headed => {
                self.headed = true;
                let pieces = self
                    .reader
                    .as_mut()
                    .ok_or(())?
                    .head(status, &checks.headers(&headers))
                    .map_err(|_| ())?;
                self.preview.publish(checks, pieces, false)?;
            }
            Event::Chunk(chunk) if self.headed => self.body(checks, &chunk, false)?,
            Event::End(End::Answered) if self.headed => return self.finish(checks).map(Some),
            Event::End(End::BeforeBytes { .. }) if !self.headed => {
                return Ok(Some(Outcome::Failed {
                    word: words::SEND_FAILED,
                }));
            }
            _ => return Err(()),
        }
        Ok(None)
    }

    fn body(&mut self, checks: &Checks, bytes: &[u8], end: bool) -> Result<(), ()> {
        let safe = self.wire.feed(checks.prefix(), bytes, end)?;
        if !safe.is_empty() {
            let pieces = self.reader.as_mut().ok_or(())?.body(safe).map_err(|_| ())?;
            self.preview.publish(checks, pieces, false)?;
        }
        Ok(())
    }

    fn finish(&mut self, checks: &Checks) -> Result<Outcome, ()> {
        self.body(checks, &[], true)?;
        checks.allowed()?;
        let (pieces, finished) = self.reader.take().ok_or(())?.end().map_err(|_| ())?;
        if !checks.clean(&finished.answer) {
            return Err(());
        }
        self.preview.publish(checks, pieces, true)?;
        checks.allowed()?;
        // The ordinary answer must be safe on its own and after the last delta.
        for prior in [&self.preview.content, &self.preview.events] {
            if !checks.clean(&[prior.as_slice(), &finished.answer].concat()) {
                return Err(());
            }
        }
        Ok(Outcome::Finished(finished))
    }
}

/// ReleasePrefix borrows the keystore, but the Gate must be free to change between
/// pumps. Keep the raw incoming wire intact and track already-emitted bytes apart:
/// never finish before `end`, and flush before checking when `end` is true.
/// A change of masks that would rewrite bytes already handed over cuts the stream.
#[derive(Default)]
struct Wire {
    raw: Vec<u8>,
    sent: Vec<u8>,
}

impl Wire {
    fn feed(&mut self, mut prefix: ReleasePrefix, chunk: &[u8], end: bool) -> Result<&[u8], ()> {
        extend_wiping(&mut self.raw, chunk);
        let mut safe = prefix.feed(&self.raw).map_err(|_| ())?;
        if end {
            safe.extend(prefix.finish().map_err(|_| ())?);
        }
        if safe.starts_with(&self.sent) {
            let from = self.sent.len();
            self.sent = safe;
            return Ok(&self.sent[from..]);
        }
        if !end && self.sent.starts_with(&safe) {
            return Ok(&[]);
        }
        Err(())
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        wipe(&mut self.raw);
        wipe(&mut self.sent);
    }
}

/// The encoded and decoded joins are different streams. A mark in either would
/// change a typed piece: withhold rather than editing the pack's encoding. Only
/// whole events within BOTH safe prefixes leave, including the reader's last ones.
#[derive(Default)]
struct Preview {
    inbox: Weak<Inbox>,
    content: Vec<u8>,
    events: Vec<u8>,
    pending: VecDeque<(usize, usize, Vec<u8>)>,
}

impl Preview {
    fn new(inbox: Weak<Inbox>) -> Self {
        Self {
            inbox,
            content: Vec::new(),
            events: Vec::new(),
            pending: VecDeque::new(),
        }
    }

    fn discard(&self) {
        if let Some(inbox) = self.inbox.upgrade() {
            inbox.lock().unwrap_or_else(PoisonError::into_inner).clear();
        }
    }

    fn publish(&mut self, checks: &Checks, pieces: Vec<Piece>, end: bool) -> Result<(), ()> {
        if pieces.is_empty() && !end {
            return Ok(());
        }
        for piece in pieces {
            if !checks.clean(piece.content.as_bytes()) || !checks.clean(&piece.event) {
                return Err(());
            }
            self.content.extend_from_slice(piece.content.as_bytes());
            self.events.extend_from_slice(&piece.event);
            self.pending
                .push_back((self.content.len(), self.events.len(), piece.event));
        }
        let content = safe_len(checks.prefix(), &self.content, end)?;
        let events = safe_len(checks.prefix(), &self.events, end)?;
        while self
            .pending
            .front()
            .is_some_and(|(c, e, _)| *c <= content && *e <= events)
        {
            checks.allowed()?;
            let (_, _, event) = self.pending.pop_front().ok_or(())?;
            if let Some(inbox) = self.inbox.upgrade() {
                inbox
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(event);
            }
        }
        Ok(())
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        wipe(&mut self.content);
        wipe(&mut self.events);
        for (_, _, mut event) in self.pending.drain(..) {
            wipe(&mut event);
        }
    }
}

fn safe_len(mut prefix: ReleasePrefix, bytes: &[u8], end: bool) -> Result<usize, ()> {
    let mut safe = prefix.feed(bytes).map_err(|_| ())?;
    if end {
        safe.extend(prefix.finish().map_err(|_| ())?);
    }
    if !bytes.starts_with(&safe) || (end && bytes.len() != safe.len()) {
        return Err(());
    }
    Ok(safe.len())
}

fn extend_wiping(buf: &mut Vec<u8>, chunk: &[u8]) {
    if buf.len() + chunk.len() > buf.capacity() {
        let mut next = Vec::with_capacity((buf.len() + chunk.len()).max(buf.capacity() * 2));
        next.extend_from_slice(buf);
        wipe(buf);
        *buf = next;
    }
    buf.extend_from_slice(chunk);
}

fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

/// Reuses part 1's release-checked [`Preview`] stream for broker-held duplex progress events.
pub(crate) struct DuplexPreview(Preview);

impl DuplexPreview {
    pub(crate) fn take(gate: &Gate, key: IntentKey) -> Self {
        let inbox = gate
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&key)
            .unwrap_or_default();
        Self(Preview::new(inbox))
    }

    /// Restores the observer inbox back into `gate.live` when duplex falls back to HTTP before
    /// create.
    pub(crate) fn restore(mut self, gate: &Gate, key: IntentKey) {
        let inbox = std::mem::take(&mut self.0.inbox);
        if inbox.strong_count() != 0 {
            gate.live
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key, inbox);
        }
    }

    pub(crate) fn publish(
        &mut self,
        gate: &Gate,
        placed: Option<&PlacedRequest>,
        allowed: &dyn Fn() -> bool,
        pieces: Vec<Piece>,
        end: bool,
    ) -> Result<(), ()> {
        let checks = Checks {
            gate,
            placed,
            access: allowed,
        };
        self.0.publish(&checks, pieces, end)
    }

    pub(crate) fn check_final_with_pieces(
        &self,
        gate: &Gate,
        placed: Option<&PlacedRequest>,
        pieces: &[Piece],
        answer: &[u8],
    ) -> Result<(), ()> {
        let checks = Checks {
            gate,
            placed,
            access: &|| true,
        };
        if !checks.clean(answer) {
            return Err(());
        }
        let mut content = self.0.content.clone();
        let mut events = self.0.events.clone();
        for piece in pieces {
            if !checks.clean(piece.content.as_bytes()) || !checks.clean(&piece.event) {
                wipe(&mut content);
                wipe(&mut events);
                return Err(());
            }
            content.extend_from_slice(piece.content.as_bytes());
            events.extend_from_slice(&piece.event);
        }
        let mut joined_content = [content.as_slice(), answer].concat();
        let mut joined_events = [events.as_slice(), answer].concat();
        let ok = checks.clean(&content)
            && checks.clean(&events)
            && checks.clean(&joined_content)
            && checks.clean(&joined_events);
        wipe(&mut joined_content);
        wipe(&mut joined_events);
        wipe(&mut content);
        wipe(&mut events);
        if ok { Ok(()) } else { Err(()) }
    }

    pub(crate) fn discard(&self) {
        self.0.discard();
    }
}

pub(crate) fn drop_live_inbox(gate: &Gate, key: IntentKey) {
    gate.live
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&key);
}
