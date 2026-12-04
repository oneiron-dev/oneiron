//! The compiled body. It writes only its own attachment rows, calls no verb of another pack, and judges no power:
//! it binds take, ack and result to the attachment (its attacher or the agent itself) and the port's entries to the
//! attachment of the try's agent on this machine.

use crate::forms::{
    AckArgs, Acked, AgentArgs, AttachArgs, Attached, AttachmentRow, CarriedTry, Detached, HarnessEnd, ResultArgs, ResultTaken, SeatDescribed, SeatEnd,
    SeatEnded, SeatNote, SeatNoted, SeatRun, StreamLeft, TakeArgs, WakesTaken,
};
use crate::{STREAM_OUTSIDE_TOOL, declaration, keys, kinds, lease, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct SeatAttach {
    declaration: Declaration,
}

pub fn body() -> SeatAttach {
    SeatAttach { declaration: declaration::declaration() }
}

/// The key of an agent's attachment: the agent's stored id, then `/attachment`; it hangs on the agent's person row,
/// so the agent's erase takes it.
pub fn attachment_key(agent: &Id) -> RowKey {
    RowKey::new(kinds::ATTACHMENT, [agent.to_stored().as_slice(), b"/attachment"].concat())
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|e| Refusal::new(words::UNREADABLE, format!("the arguments do not decode: {e}")))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of this pack encodes")
}

fn not_attached() -> Refusal {
    Refusal::new(words::NOT_ATTACHED, "no attachment of that agent stands here for this caller")
}

/// The agent's attachment as the act's view gives it; `None` when there is none.
fn attachment(view: &dyn View, agent: &Id) -> Result<Option<(Row, AttachmentRow)>, Refusal> {
    match view.get(&attachment_key(agent)) {
        Some(row) => {
            let read = row.read_in_form::<AttachmentRow>().map_err(|e| Refusal::new(words::UNREADABLE, format!("a stored attachment does not read: {e}")))?;
            Ok(Some((row, read)))
        }
        None => Ok(None),
    }
}

/// A put of the attachment that expects it as it was read (absent when none was).
fn put(read: Option<&Row>, row: &AttachmentRow) -> Result<Batch, Refusal> {
    let key = attachment_key(&row.agent);
    let draft = Draft::in_form(key.clone(), kinds::ATTACHMENT, row.place.clone(), row).map_err(|e| Refusal::new(words::UNREADABLE, format!("{e}")))?;
    Ok(Batch::new().expect(key, read.map_or(Expected::Absent, |r| Expected::Version(r.version()))).put(draft))
}

impl SeatAttach {
    fn int(&self, cx: &ActContext, key: &Name) -> i64 {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key);
        cx.settings.get(key).and_then(|v| v.as_int()).or_else(|| decl.and_then(|k| k.default.as_int())).unwrap_or(0)
    }

    /// The attachment a call of take, ack or result names: inside the call's place, attached, and the caller is its
    /// attacher or the agent itself. Anything else reads as no attachment.
    fn bound(&self, cx: &ActContext, view: &dyn View, agent: &Id) -> Result<(Row, AttachmentRow), Refusal> {
        let caller = cx.actor.person_id();
        match attachment(view, agent)? {
            Some((row, a)) if a.attached && row.place.is_inside(&cx.place) && (caller == Some(a.by) || caller == Some(a.agent)) => Ok((row, a)),
            _ => Err(not_attached()),
        }
    }

    fn attach(&self, cx: &ActContext, view: &dyn View, args: AttachArgs) -> Result<Answer, Refusal> {
        let by = cx.actor.person_id().ok_or_else(not_attached)?;
        let read = attachment(view, &args.agent)?;
        let row = match &read {
            Some((_, a)) if a.attached && a.by != by => {
                return Err(Refusal::new(words::ATTACHED_BY_ANOTHER, "another person's attachment of that agent stands here: it detaches first"));
            }
            Some((_, a)) => AttachmentRow { by, harness: args.harness, place: cx.place.clone(), attached: true, at: cx.at, ..a.clone() },
            None => AttachmentRow { agent: args.agent, by, harness: args.harness, place: cx.place.clone(), attached: true, at: cx.at, handed: 0, carried: None },
        };
        let batch = put(read.as_ref().map(|(r, _)| r), &row)?;
        Ok(Answer { output: encode(&Attached { agent: args.agent, at: cx.at }), batch, ..Answer::default() }.ending_in(words::ATTACHED))
    }

    /// The attacher, the agent, or an Owner detaches. A carried try with no end yet ends as "seat gone": the
    /// dispatcher's next try is answered so.
    fn detach(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: AgentArgs) -> Result<Answer, Refusal> {
        let caller = cx.actor.person_id();
        let Some((read, mut a)) = attachment(view, &args.agent)?.filter(|(row, a)| a.attached && row.place.is_inside(&cx.place)) else {
            return Err(not_attached());
        };
        if caller != Some(a.by) && caller != Some(a.agent) && !cx.actor_is_owner(&core.owners()?) {
            return Err(not_attached());
        }
        a.attached = false;
        let mut ended = None;
        if let Some(c) = a.carried.as_mut().filter(|c| c.end.is_none()) {
            c.end = Some(HarnessEnd::Failed { word: words::SEAT_GONE });
            ended = Some(c.id);
        }
        let batch = put(Some(&read), &a)?;
        Ok(Answer { output: encode(&Detached { agent: args.agent, ended }), batch, ..Answer::default() }.ending_in(words::DETACHED))
    }

    fn take(&self, cx: &ActContext, view: &dyn View, args: TakeArgs) -> Result<Answer, Refusal> {
        let (_, a) = self.bound(cx, view, &args.agent)?;
        let taken = match a.carried.as_ref().filter(|c| c.end.is_none()) {
            Some(c) => {
                let (wakes, cursor) = lease::page_from(a.handed, &c.wakes, args.cursor, self.int(cx, &keys::WAKES_PAGE));
                WakesTaken { run: Some(c.id), wakes, cursor }
            }
            None => WakesTaken { run: None, wakes: Vec::new(), cursor: args.cursor },
        };
        Ok(Answer { output: encode(&taken), ..Answer::default() })
    }

    fn carried_try<'a>(a: &'a mut AttachmentRow, run: &Id) -> Result<&'a mut CarriedTry, Refusal> {
        a.carried.as_mut().filter(|c| &c.id == run).ok_or_else(|| Refusal::new(words::NOT_THIS_TRY, "the attachment carries no such try"))
    }

    fn ack(&self, cx: &ActContext, view: &dyn View, args: AckArgs) -> Result<Answer, Refusal> {
        let (read, mut a) = self.bound(cx, view, &args.agent)?;
        let c = Self::carried_try(&mut a, &args.run)?;
        let marked = lease::mark(&mut c.taken, &c.wakes, &args.wakes);
        let out = Acked { run: args.run, marked, taken: c.taken.len() as u32 };
        if marked == 0 {
            return Ok(Answer { output: encode(&out), ..Answer::default() }.ending_in(words::TAKEN));
        }
        c.last_call = cx.at;
        let batch = put(Some(&read), &a)?;
        Ok(Answer { output: encode(&out), batch, ..Answer::default() }.ending_in(words::TAKEN))
    }

    fn result(&self, cx: &ActContext, view: &dyn View, args: ResultArgs) -> Result<Answer, Refusal> {
        let (read, mut a) = self.bound(cx, view, &args.agent)?;
        let c = Self::carried_try(&mut a, &args.run)?;
        if c.end.is_some() {
            return Ok(Answer { output: encode(&ResultTaken { run: args.run, first: false }), ..Answer::default() }.ending_in(words::ENDED));
        }
        c.end = Some(args.end);
        // A stream that used a secret keeps no byte (the dispatcher keeps none of it either, DISP-N2): its mark stays.
        c.streams = args.streams.into_iter().map(|s| StreamLeft { label: STREAM_OUTSIDE_TOOL, bytes: if s.used_a_secret { Vec::new() } else { s.bytes }, used_a_secret: s.used_a_secret }).collect();
        c.last_call = cx.at;
        let batch = put(Some(&read), &a)?;
        Ok(Answer { output: encode(&ResultTaken { run: args.run, first: true }), batch, ..Answer::default() }.ending_in(words::ENDED))
    }

    /// The entry of `dispatch.seat.run`. A new try is handed to the attachment and parked for the lease; a later try
    /// of the same run answers the harness's end, "seat gone" once the lease lapsed or the seat detached, or parks
    /// again. The try's place must lie inside the attachment's.
    fn seat_run(&self, cx: &ActContext, view: &dyn View, request: SeatRun) -> Result<Answer, Refusal> {
        let lease_ms = self.int(cx, &keys::LEASE_MS);
        let parked = || encode(&SeatEnded { end: SeatEnd::Parked { after_ms: lease_ms.max(1) as u64, left: Vec::new() }, undone: Vec::new(), streams: Vec::new() });
        let Some((read, mut a)) = attachment(view, &request.agent)?.filter(|(row, _)| cx.place.is_inside(&row.place)) else {
            return Err(Refusal::new(words::AGENT_NOT_NAMED_HERE, "no harness is attached for that agent on this machine"));
        };
        match a.carried.clone() {
            Some(c) if c.id == request.id => {
                let end = match c.end.clone() {
                    Some(HarnessEnd::Ended) => SeatEnd::Ended,
                    Some(HarnessEnd::Failed { word }) => SeatEnd::Failed { word },
                    None if !a.attached || lease::gone(c.last_call, cx.at, lease_ms) => SeatEnd::Failed { word: words::SEAT_GONE },
                    None => return Ok(Answer { output: parked(), ..Answer::default() }),
                };
                let ended = SeatEnded { end, undone: lease::undone(&c.wakes, &c.taken), streams: c.streams.clone() };
                a.handed += c.wakes.len() as u64;
                a.carried = None;
                let batch = put(Some(&read), &a)?;
                Ok(Answer { output: encode(&ended), batch, ..Answer::default() }.ending_in(words::ENDED))
            }
            _ if !a.attached => Err(Refusal::new(words::AGENT_NOT_NAMED_HERE, "the harness of that agent was detached on this machine")),
            Some(c) if c.end.is_none() && !lease::gone(c.last_call, cx.at, lease_ms) => {
                Err(Refusal::new(words::NOT_THIS_TRY, "the attachment carries another live try of that agent"))
            }
            old => {
                if let Some(c) = old {
                    a.handed += c.wakes.len() as u64;
                }
                a.carried = Some(CarriedTry { run: request.run, id: request.id, wakes: request.wakes, taken: Vec::new(), last_call: cx.at, end: None, streams: Vec::new() });
                let batch = put(Some(&read), &a)?;
                Ok(Answer { output: parked(), batch, ..Answer::default() })
            }
        }
    }
}

impl CompiledBody for SeatAttach {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name).ok_or_else(|| Refusal::new(words::UNREADABLE, format!("{name} is no verb of this pack")))?;
        let args = read_input(verb, &cx.place, input)?.args;
        match name {
            n if n == &verbs::ATTACH => self.attach(cx, view, decode(&args)?),
            n if n == &verbs::DETACH => self.detach(cx, view, core, decode(&args)?),
            n if n == &verbs::TAKE => self.take(cx, view, decode(&args)?),
            n if n == &verbs::ACK => self.ack(cx, view, decode(&args)?),
            n if n == &verbs::RESULT => self.result(cx, view, decode(&args)?),
            n if n == &verbs::SEAT_DESCRIBE => Ok(Answer { output: encode(&SeatDescribed { outside: true }), ..Answer::default() }),
            n if n == &verbs::SEAT_NOTE => {
                let _: SeatNote = decode(&args)?;
                // The harness takes wakes, not notes: the wake waits for the agent's next run.
                Ok(Answer { output: encode(&SeatNoted { taken: false }), ..Answer::default() })
            }
            _ => self.seat_run(cx, view, decode(&args)?),
        }
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}
