//! The compiled body. It writes only its own attachment rows, calls no verb of another pack, and judges no power:
//! it binds take, ack and result to the attachment (the agent itself, or its attacher while an Owner, as detach
//! checks) and the port's entries to the attachment of the try's agent on this machine.

use crate::forms::{
    AckArgs, Acked, AgentArgs, AttachArgs, Attached, AttachmentRow, CarriedTry, Detached, HarnessEnd, ResultArgs, ResultTaken, SeatDescribed, SeatNote,
    SeatNoted, SeatRun, StreamMark, TakeArgs, WakesTaken,
};
use crate::{declaration, keys, kinds, lease, verbs, words};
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

    /// The attachment a call of take, ack or result names: inside the call's place, attached, and the caller is the
    /// agent itself, or its attacher while that person still holds what attach asked (an Owner: the one holder of
    /// attach a body can tell, SEATATTACH-N1). Anything else reads as no attachment.
    fn bound(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, agent: &Id) -> Result<(Row, AttachmentRow), Refusal> {
        let caller = cx.actor.person_id();
        match attachment(view, agent)? {
            Some((row, a)) if a.attached && row.place.is_inside(&cx.place) && caller.is_some() => {
                if caller == Some(a.agent) || (caller == Some(a.by) && cx.actor_is_owner(&core.owners()?)) { Ok((row, a)) } else { Err(not_attached()) }
            }
            _ => Err(not_attached()),
        }
    }

    /// The agent must be a person the act's view gives at its place (whether that person is an agent and not a human
    /// is People's form, which no pack reads: SEATATTACH-N2). A carried try stays with its attachment until the
    /// dispatcher's next try takes its end: a re-attach waits for it.
    fn attach(&self, cx: &ActContext, view: &dyn View, args: AttachArgs) -> Result<Answer, Refusal> {
        let by = cx.actor.person_id().ok_or_else(not_attached)?;
        // NEED[SEATATTACH-N2]: "an agent, not a human" waits for a read of People's person kind.
        if !view.get(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, args.agent)).is_some_and(|r| r.kind == kinds::PERSON) {
            return Err(Refusal::new(words::NO_SUCH_AGENT, "no person of that id is shown at this place"));
        }
        let read = attachment(view, &args.agent)?;
        let row = match &read {
            Some((_, a)) if a.attached && a.by != by => {
                return Err(Refusal::new(words::ATTACHED_BY_ANOTHER, "another person's attachment of that agent stands here: it detaches first"));
            }
            Some((_, a)) if a.carried.is_some() => {
                return Err(Refusal::new(words::TRY_CARRIED, "the attachment still carries a try: the dispatcher's next try takes its end first"));
            }
            Some((_, a)) => AttachmentRow { by, harness: args.harness, place: cx.place.clone(), attached: true, at: cx.at, ..a.clone() },
            None => AttachmentRow { agent: args.agent, by, harness: args.harness, place: cx.place.clone(), attached: true, at: cx.at, handed: 0, carried: None, ended: None },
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

    /// A read: it renews no lease.
    fn take(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: TakeArgs) -> Result<Answer, Refusal> {
        let (_, a) = self.bound(cx, view, core, &args.agent)?;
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

    /// Every ack renews the lease in a write, a repeat and an ack with no ids (the keep-alive) included; the marks
    /// change only for wakes of the try not marked before.
    fn ack(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: AckArgs) -> Result<Answer, Refusal> {
        let (read, mut a) = self.bound(cx, view, core, &args.agent)?;
        let c = Self::carried_try(&mut a, &args.run)?;
        let marked = lease::mark(&mut c.taken, &c.wakes, &args.wakes);
        let out = Acked { run: args.run, marked, taken: c.taken.len() as u32 };
        c.last_call = cx.at;
        let batch = put(Some(&read), &a)?;
        Ok(Answer { output: encode(&out), batch, ..Answer::default() }.ending_in(words::TAKEN))
    }

    /// The first result ends the try in a write (the lease runs no more); a repeat changes nothing.
    fn result(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ResultArgs) -> Result<Answer, Refusal> {
        let (read, mut a) = self.bound(cx, view, core, &args.agent)?;
        let c = Self::carried_try(&mut a, &args.run)?;
        if c.end.is_some() {
            return Ok(Answer { output: encode(&ResultTaken { run: args.run, first: false }), ..Answer::default() }.ending_in(words::ENDED));
        }
        c.end = Some(args.end);
        // A stream keeps its mark and no byte: the dispatcher keeps none until `dispatch.exhaust`, and a row of the
        // pack's own table holds no word of content (DISP-N2 for one that used a secret).
        c.streams = args.streams.iter().map(|s| StreamMark { used_a_secret: s.used_a_secret }).collect();
        c.last_call = cx.at;
        let batch = put(Some(&read), &a)?;
        Ok(Answer { output: encode(&ResultTaken { run: args.run, first: true }), batch, ..Answer::default() }.ending_in(words::ENDED))
    }

    /// The entry of `dispatch.seat.run` (`lease::hand_over`); the try's place must lie inside the attachment's.
    fn seat_run(&self, cx: &ActContext, view: &dyn View, request: SeatRun) -> Result<Answer, Refusal> {
        let Some((read, mut a)) = attachment(view, &request.agent)?.filter(|(row, _)| cx.place.is_inside(&row.place)) else {
            return Err(Refusal::new(words::AGENT_NOT_NAMED_HERE, "no harness is attached for that agent on this machine"));
        };
        let (answer, changed) = lease::hand_over(&mut a, request, cx.at, self.int(cx, &keys::LEASE_MS))?;
        let batch = if changed { put(Some(&read), &a)? } else { Batch::new() };
        let ended = !matches!(answer.end, crate::forms::SeatEnd::Parked { .. });
        let answer = Answer { output: encode(&answer), batch, ..Answer::default() };
        Ok(if ended { answer.ending_in(words::ENDED) } else { answer })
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
            n if n == &verbs::TAKE => self.take(cx, view, core, decode(&args)?),
            n if n == &verbs::ACK => self.ack(cx, view, core, decode(&args)?),
            n if n == &verbs::RESULT => self.result(cx, view, core, decode(&args)?),
            n if n == &verbs::SEAT_DESCRIBE => Ok(Answer { output: encode(&SeatDescribed { outside: true }), ..Answer::default() }),
            n if n == &verbs::SEAT_NOTE => {
                let _: SeatNote = decode(&args)?;
                // The harness takes wakes, not notes: the wake waits for the agent's next run. Nothing is written.
                Ok(Answer { output: encode(&SeatNoted { taken: false }), ..Answer::default() })
            }
            _ => self.seat_run(cx, view, decode(&args)?),
        }
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}
