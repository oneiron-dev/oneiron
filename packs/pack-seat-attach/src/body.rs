//! The compiled body writes only its own attachment rows. It reads dispatch.inbox as the harness caller:
//! it binds take, alive, ack and result to the attachment (the agent itself, or its attacher with Owner access, as detach
//! checks for third parties) and the port's entries to the attachment of the try's agent on this machine.

use crate::forms::{
    AckArgs, AgentArgs, Alive, AliveArgs, AttachArgs, Attached, AttachmentRow, CarriedTry,
    Detached, ResultArgs, ResultTaken, SeatDescribed, SeatEnd, SeatNote, SeatNoted, SeatRun,
    TakeArgs, WakesTaken,
};
use crate::{declaration, keys, kinds, lease, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, ReadLogged, read_input,
};
use forms_dispatch::{InboxArgs, InboxShown};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct SeatAttach {
    declaration: Declaration,
}

pub fn body() -> SeatAttach {
    SeatAttach {
        declaration: declaration::declaration(),
    }
}

/// The key of an agent's attachment: the agent's stored id, then `/attachment`; it hangs on the agent's person row,
/// so the agent's erase takes it.
pub fn attachment_key(agent: &Id) -> RowKey {
    RowKey::new(
        kinds::ATTACHMENT,
        [agent.to_stored().as_slice(), b"/attachment"].concat(),
    )
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|e| {
        Refusal::new(
            words::UNREADABLE,
            format!("the arguments do not decode: {e}"),
        )
    })
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of this pack encodes")
}

fn not_attached() -> Refusal {
    Refusal::new(
        words::NOT_ATTACHED,
        "no attachment of that agent stands here for this caller",
    )
}

/// The agent's attachment as the act's view gives it; `None` when there is none.
fn attachment(view: &dyn View, agent: &Id) -> Result<Option<(Row, AttachmentRow)>, Refusal> {
    match view.get(&attachment_key(agent)) {
        Some(row) => {
            let read = row.read_in_form::<AttachmentRow>().map_err(|e| {
                Refusal::new(
                    words::UNREADABLE,
                    format!("a stored attachment does not read: {e}"),
                )
            })?;
            Ok(Some((row, read)))
        }
        None => Ok(None),
    }
}

/// A put of the attachment that expects it as it was read (absent when none was).
fn put(read: Option<&Row>, row: &AttachmentRow) -> Result<Batch, Refusal> {
    let key = attachment_key(&row.agent);
    let draft = Draft::in_form(key.clone(), kinds::ATTACHMENT, row.place.clone(), row)
        .map_err(|e| Refusal::new(words::UNREADABLE, format!("{e}")))?;
    Ok(Batch::new()
        .expect(
            key,
            read.map_or(Expected::Absent, |r| Expected::Version(r.version())),
        )
        .put(draft))
}

/// The recorded `alive` calls of `a`'s agent (rows the Gate left in `seatattach.alive_log`, keyed by the act): ALL
/// their keys, to delete in the attachment's write, and the newest moment. An `alive` is recorded only when answered,
/// so only while a try of the agent is carried here; and every hand-over and detach deletes them, so the table holds
/// the calls of one hand-over interval for each carried try. One before this attachment's own `at` belongs to an earlier one.
fn recorded_alive(
    view: &dyn View,
    a: &AttachmentRow,
    run: Option<Id>,
) -> (Vec<RowKey>, Option<Moment>) {
    let mut keys = Vec::new();
    let mut newest: Option<Moment> = None;
    for (key, row) in view.scan(&kinds::ALIVE_LOG, &[]) {
        let Some(logged) = ReadLogged::read(&row).filter(|l| l.verb == verbs::ALIVE) else {
            continue;
        };
        if postcard::from_bytes::<AliveArgs>(&logged.asked)
            .is_ok_and(|t| t.agent == a.agent && run.is_none_or(|id| id == t.run))
        {
            keys.push(RowKey::new(kinds::ALIVE_LOG, key));
            newest = newest.max(Some(logged.at).filter(|at| *at >= a.at));
        }
    }
    (keys, newest)
}

/// The Gate forbids a bound child seat fill from writing rows. Its dispatch.step
/// therefore owns the pending wake. Project the oldest such wake into the carry
/// at the harness door; only an actual write (ack, result, detach) persists it.
/// The attachment check *precedes* this read under the caller's own powers.
fn pull_child(core: &dyn CoreCalls, a: &mut AttachmentRow) -> Result<(), Refusal> {
    if a.carried.as_ref().is_some_and(|c| c.run.is_some()) {
        return Ok(());
    }
    let mut args = InboxArgs {
        agent: a.agent,
        cursor: Vec::new(),
        size: None,
    };
    let mut pending = None;
    loop {
        let frame = ActInput {
            args: encode(&args),
            ..ActInput::default()
        };
        let read = match core.read_as_viewer(&Name::new("dispatch.inbox"), &frame.encode()) {
            Ok(read) => read,
            // A seat can also be installed beside a dispatcher offering only the port.
            Err(r) if r.word.as_str() == "gate.no_such_verb" => return Ok(()),
            Err(r) => return Err(r),
        };
        let page: InboxShown = decode(&read.output)?;
        if page.wakes.is_empty() {
            break;
        }
        for w in page.wakes {
            if w.cause.kind.as_str() != "dispatch.spawn"
                || w.cause.row.table.as_str() != "dispatch.child"
                || !w.place.is_inside(&a.place)
                || w.at < a.at
            {
                continue;
            }
            let id = Id::from_stored(&w.cause.row.key).ok_or_else(lease::not_this_try)?;
            if a.carried.as_ref().is_some_and(|c| c.id == id) {
                return Ok(());
            }
            pending.get_or_insert((id, w.wake, w.at));
        }
        if pending.is_some() && a.carried.is_none() {
            break;
        }
        args.cursor = page.cursor;
    }
    if let Some(previous) = a.carried.take() {
        a.handed += previous.wakes.len() as u64;
    }
    a.carried = pending.map(|(id, wake, at)| CarriedTry {
        run: None,
        id,
        wakes: vec![wake],
        taken: Default::default(),
        last_call: at,
        end: None,
        streams: Vec::new(),
        wrap_at: None,
    });
    Ok(())
}

impl SeatAttach {
    fn int(&self, cx: &ActContext, key: &Name) -> i64 {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key);
        cx.settings
            .get(key)
            .and_then(|v| v.as_int())
            .or_else(|| decl.and_then(|k| k.default.as_int()))
            .unwrap_or(0)
    }

    /// The attachment a call of take, alive, ack or result names: inside the call's place, attached, and the caller is the
    /// agent itself, or its attacher with Owner access (SEATATTACH-N1). Anything else reads as no attachment.
    fn bound(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        agent: &Id,
    ) -> Result<(Row, AttachmentRow), Refusal> {
        let caller = cx.actor.person_id();
        match attachment(view, agent)? {
            Some((row, mut a))
                if a.attached && row.place.is_inside(&cx.place) && caller.is_some() =>
            {
                if caller == Some(a.agent)
                    || (caller == Some(a.by) && core.grant_basis().is_granted())
                {
                    pull_child(core, &mut a)?;
                    Ok((row, a))
                } else {
                    Err(not_attached())
                }
            }
            _ => Err(not_attached()),
        }
    }

    /// The agent must be a person the act's view gives at its place (whether that person is an agent and not a human
    /// is People's form, which no pack reads: SEATATTACH-N2). The rest is `lease::attach`.
    fn attach(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: AttachArgs,
    ) -> Result<Answer, Refusal> {
        let by = cx.actor.person_id().ok_or_else(not_attached)?;
        // NEED[SEATATTACH-N2]: "an agent, not a human" waits for a read of People's person kind.
        if !view
            .get(&RowKey::by_id(
                core_pack_api::rows::memory::TABLE_ENTITY,
                args.agent,
            ))
            .is_some_and(|r| r.kind == kinds::PERSON)
        {
            return Err(Refusal::new(
                words::NO_SUCH_AGENT,
                "no person of that id is shown at this place",
            ));
        }
        let read = attachment(view, &args.agent)?;
        let row = lease::attach(
            read.as_ref().map(|(_, a)| a),
            args.agent,
            by,
            args.harness,
            cx.place.clone(),
            cx.at,
        )?;
        let batch = put(read.as_ref().map(|(r, _)| r), &row)?;
        Ok(Answer {
            output: encode(&Attached {
                agent: args.agent,
                at: cx.at,
            }),
            batch,
            ..Answer::default()
        }
        .ending_in(words::ATTACHED))
    }

    /// The attacher, the agent, or a third party with Owner access detaches. The newest recorded `alive` is copied into the carried try, which
    /// then ends in this write (`lease::detach`), and every recorded `alive` of the agent is deleted with it.
    fn detach(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: AgentArgs,
    ) -> Result<Answer, Refusal> {
        let caller = cx.actor.person_id();
        let Some((read, mut a)) = attachment(view, &args.agent)?
            .filter(|(row, a)| a.attached && row.place.is_inside(&cx.place))
        else {
            return Err(not_attached());
        };
        if caller != Some(a.by) && caller != Some(a.agent) && !core.grant_basis().is_granted() {
            return Err(not_attached());
        }
        pull_child(core, &mut a)?;
        let (calls, newest) = recorded_alive(view, &a, None);
        lease::renew(&mut a, newest);
        let ended = lease::detach(&mut a);
        let batch = calls.into_iter().fold(put(Some(&read), &a)?, Batch::delete);
        Ok(Answer {
            output: encode(&Detached {
                agent: args.agent,
                ended,
            }),
            batch,
            ..Answer::default()
        }
        .ending_in(words::DETACHED))
    }

    /// A plain read: it refuses nothing of an idle seat and leaves no row (the lease is `alive`'s). A try with a result,
    /// or whose run passed its `wrap_at`, hands no wake.
    fn take(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: TakeArgs,
    ) -> Result<Answer, Refusal> {
        let (_, a) = self.bound(cx, view, core, &args.agent)?;
        let taken = match a
            .carried
            .as_ref()
            .filter(|c| c.end.is_none() && !lease::past_wrap(c, cx.at))
        {
            Some(c) => {
                let (wakes, cursor) = lease::page_from(
                    a.handed,
                    &c.wakes,
                    args.cursor,
                    self.int(cx, &keys::WAKES_PAGE),
                );
                WakesTaken {
                    run: Some(c.id),
                    wakes,
                    cursor,
                }
            }
            None => WakesTaken {
                run: None,
                wakes: Vec::new(),
                cursor: args.cursor,
            },
        };
        Ok(Answer {
            output: encode(&taken),
            ..Answer::default()
        })
    }

    /// A read that is RECORDED (`seatattach.alive_log`), answered while the try it names is carried here: its row
    /// renews the lease at the next hand-over, until the run's `wrap_at` (shown in the answer) passes; past it an
    /// `alive` renews nothing and that hand-over ends a try with no result as "seat gone". Refused otherwise
    /// (`not_attached`, `not_this_try`): no row is left.
    fn alive(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: AliveArgs,
    ) -> Result<Answer, Refusal> {
        let (_, a) = self.bound(cx, view, core, &args.agent)?;
        let c = a
            .carried
            .as_ref()
            .filter(|c| c.id == args.run)
            .ok_or_else(lease::not_this_try)?;
        Ok(Answer {
            output: encode(&Alive {
                run: c.id,
                result: c.end.is_some(),
                wrap_at: c.wrap_at,
            }),
            ..Answer::default()
        })
    }

    /// `lease::ack`: before the result every ack renews the lease (no ids: a keep-alive); after it, nothing changes.
    fn ack(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: AckArgs,
    ) -> Result<Answer, Refusal> {
        let (read, mut a) = self.bound(cx, view, core, &args.agent)?;
        let (out, changed) = lease::ack(&mut a, &args.run, &args.wakes, cx.at)?;
        let batch = if changed {
            put(Some(&read), &a)?
        } else {
            Batch::new()
        };
        Ok(Answer {
            output: encode(&out),
            batch,
            ..Answer::default()
        }
        .ending_in(words::TAKEN))
    }

    /// `lease::result`: the first result ends the try in a write; a repeat changes nothing.
    fn result(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: ResultArgs,
    ) -> Result<Answer, Refusal> {
        let (read, mut a) = self.bound(cx, view, core, &args.agent)?;
        let first = lease::result(&mut a, &args.run, args.end, &args.streams, cx.at)?;
        let batch = if first {
            let (calls, _) = recorded_alive(view, &a, Some(args.run));
            calls.into_iter().fold(put(Some(&read), &a)?, Batch::delete)
        } else {
            Batch::new()
        };
        Ok(Answer {
            output: encode(&ResultTaken {
                run: args.run,
                first,
            }),
            batch,
            ..Answer::default()
        }
        .ending_in(words::ENDED))
    }

    /// The entry of `dispatch.seat.run` (`lease::hand_over`); the try's place must lie inside the attachment's.
    fn seat_run(
        &self,
        cx: &ActContext,
        view: &dyn View,
        request: SeatRun,
    ) -> Result<Answer, Refusal> {
        let Some((read, mut a)) =
            attachment(view, &request.agent)?.filter(|(row, _)| cx.place.is_inside(&row.place))
        else {
            return Err(Refusal::new(
                words::AGENT_NOT_NAMED_HERE,
                "no harness is attached for that agent on this machine",
            ));
        };
        let child = request.child.is_some();
        let run = request.id;
        let (calls, newest) = recorded_alive(view, &a, child.then_some(run));
        let ended_kept = match cx.settings.get(&keys::ENDED_KEPT) {
            None | Some(Value::Absent) => None,
            Some(kept) => Some(kept.as_int().unwrap_or(1)),
        };
        let (lease, kept) = (
            lease::lease_of(self.int(cx, &keys::LEASE_MS)),
            lease::kept_of(ended_kept),
        );
        let waiting_since = if child {
            request
                .left
                .as_deref()
                .filter(|l| !l.is_empty())
                .map(decode::<Moment>)
                .transpose()?
        } else {
            None
        };
        let (mut answer, changed) = lease::hand_over(&mut a, request, cx.at, lease, kept, newest)?;
        if child {
            // This fill may report state but cannot commit a batch. Before the first ack,
            // the parked work and the harness's recorded heartbeats carry the lease.
            if let SeatEnd::Parked { left, .. } = &mut answer.end {
                let since = waiting_since.unwrap_or(cx.at);
                let last = a
                    .carried
                    .as_ref()
                    .filter(|c| c.id == run && c.run.is_none())
                    .map_or(since, |c| c.last_call);
                if lease::gone(newest.unwrap_or(last).max(last), cx.at, lease) {
                    answer.end = SeatEnd::Failed {
                        word: words::SEAT_GONE,
                    };
                } else {
                    *left = encode(&since);
                }
            }
            return Ok(Answer {
                output: encode(&answer),
                ..Answer::default()
            });
        }
        // Every hand-over that answers, a parked one and the two early answers included, has copied the newest `alive`
        // into the row (`last_call`) and deletes all of the agent's recorded calls in its write: the log holds one
        // hand-over interval of calls per carried try. A give-back changes nothing (the port's names), so writes nothing.
        let gave_back = answer.end == crate::forms::SeatEnd::GaveBack;
        let batch = if !gave_back && (changed || !calls.is_empty()) {
            calls.into_iter().fold(put(Some(&read), &a)?, Batch::delete)
        } else {
            Batch::new()
        };
        // A park and a give-back end nothing: no receipt of an end.
        let ended = !(gave_back || matches!(answer.end, crate::forms::SeatEnd::Parked { .. }));
        let answer = Answer {
            output: encode(&answer),
            batch,
            ..Answer::default()
        };
        Ok(if ended {
            answer.ending_in(words::ENDED)
        } else {
            answer
        })
    }
}

impl CompiledBody for SeatAttach {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        let Some(verb) = self.declaration.verbs.iter().find(|v| &v.name == name) else {
            return Ok(PowerRequirement::ordinary());
        };
        let frame = read_input(verb, &cx.place, input)?;
        let agent = if name == &verbs::TAKE {
            decode::<TakeArgs>(&frame.args)?.agent
        } else if name == &verbs::ALIVE {
            decode::<AliveArgs>(&frame.args)?.agent
        } else if name == &verbs::ACK {
            decode::<AckArgs>(&frame.args)?.agent
        } else if name == &verbs::RESULT {
            decode::<ResultArgs>(&frame.args)?.agent
        } else if name == &verbs::DETACH {
            decode::<AgentArgs>(&frame.args)?.agent
        } else {
            return Ok(PowerRequirement::ordinary());
        };
        let caller = cx.actor.person_id();
        let Some((row, a)) = attachment(view, &agent)?
            .filter(|(row, a)| a.attached && row.place.is_inside(&cx.place))
        else {
            return Err(not_attached());
        };
        let bound = vec![(attachment_key(&agent), row.version())];
        if name == &verbs::DETACH {
            if caller == Some(a.by) || caller == Some(a.agent) {
                return Ok(PowerRequirement::ordinary_bound(bound));
            }
            return Ok(PowerRequirement::act_power_bound(bound));
        }
        if caller == Some(a.agent) {
            return Ok(PowerRequirement::ordinary_bound(bound));
        }
        if caller == Some(a.by) {
            return Ok(PowerRequirement::act_power_bound(bound));
        }
        Err(not_attached())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(|| {
                Refusal::new(words::UNREADABLE, format!("{name} is no verb of this pack"))
            })?;
        let args = read_input(verb, &cx.place, input)?.args;
        match name {
            n if n == &verbs::ATTACH => self.attach(cx, view, decode(&args)?),
            n if n == &verbs::DETACH => self.detach(cx, view, core, decode(&args)?),
            n if n == &verbs::TAKE => self.take(cx, view, core, decode(&args)?),
            n if n == &verbs::ALIVE => self.alive(cx, view, core, decode(&args)?),
            n if n == &verbs::ACK => self.ack(cx, view, core, decode(&args)?),
            n if n == &verbs::RESULT => self.result(cx, view, core, decode(&args)?),
            n if n == &verbs::SEAT_DESCRIBE => Ok(Answer {
                output: encode(&SeatDescribed { outside: true }),
                ..Answer::default()
            }),
            n if n == &verbs::SEAT_NOTE => {
                let _: SeatNote = decode(&args)?;
                // The harness takes wakes, not notes: the wake waits for the agent's next run. Nothing is written.
                Ok(Answer {
                    output: encode(&SeatNoted { taken: false }),
                    ..Answer::default()
                })
            }
            _ => self.seat_run(cx, view, decode(&args)?),
        }
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}
