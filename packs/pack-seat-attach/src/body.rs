//! Harness calls read dispatch.inbox as the caller. A dispatch fill can report
//! a child's state but cannot write the attachment.

use crate::forms::{
    AckArgs, AgentArgs, Alive, AliveArgs, AttachArgs, Attached, AttachmentRow, CancelArgs,
    CarriedTry, Detached, ForkSpec, InboxPlace, LaneKey, REASON_MAX_BYTES, ResultArgs, ResultTaken, SeatDescribed, SeatEnd, SeatEnded, SeatNote, SeatNoted,
    SeatRun, StreamLeft, StreamMark, TakeArgs, WakesTaken,
};
use crate::{declaration, keys, kinds, lease, outside, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, ReadLogged, read_input,
};
use forms_dispatch::{ForksListArgs, ForksListed, InboxArgs, InboxShown, WakeShown};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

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

fn attachment(view: &dyn View, agent: &Id) -> Result<Option<(Row, AttachmentRow)>, Refusal> {
    let Some(row) = view.get(&attachment_key(agent)) else {
        return Ok(None);
    };
    let read = row.read_in_form().map_err(|e| {
        Refusal::new(
            words::UNREADABLE,
            format!("a stored attachment does not read: {e}"),
        )
    })?;
    Ok(Some((row, read)))
}

fn stream_blobs(row: &AttachmentRow) -> BTreeMap<BlobHash, u64> {
    row.carried
        .iter()
        .flat_map(|c| &c.streams)
        .chain(
            row.ended
                .iter()
                .chain(&row.unanswered)
                .flat_map(|e| &e.answer.streams),
        )
        .filter_map(|s| Some((s.blob?, s.byte_len)))
        .collect()
}

/// A put alone retains old uses. When an answer falls out of the replay window,
/// replace the row atomically to release just the blobs no longer referenced.
fn put(
    view: &dyn View,
    core: &dyn CoreCalls,
    read: Option<&Row>,
    row: &AttachmentRow,
    fresh: &[StreamMark],
) -> Result<Batch, Refusal> {
    let key = attachment_key(&row.agent);
    let draft = Draft::in_form(key.clone(), kinds::ATTACHMENT, row.place, row)
        .map_err(|e| Refusal::new(words::UNREADABLE, format!("{e}")))?;
    let mut batch = Batch::new().expect(
        key.clone(),
        read.map_or(Expected::Absent, |r| Expected::Version(r.version())),
    );
    let blobs = stream_blobs(row);
    if let Some(read) = read {
        let old = read
            .read_in_form::<AttachmentRow>()
            .map_err(|e| Refusal::new(words::UNREADABLE, format!("{e}")))?;
        if stream_blobs(&old).keys().any(|h| !blobs.contains_key(h)) {
            batch = batch.delete(key.clone());
        }
    }
    batch = batch.put(draft);
    // The Gate accepts a use only if this act staged the bytes itself.
    let staged: BTreeSet<_> = fresh.iter().filter_map(|s| s.blob).collect();
    for (hash, len) in blobs {
        if !staged.contains(&hash) {
            let bytes = core.read_blob(view, &key, &hash, ByteRange { from: 0, len })?;
            core.stage_blob(&bytes)?;
        }
        batch = batch.use_blob(key.clone(), hash);
    }
    Ok(batch)
}

fn stage(core: &dyn CoreCalls, stream: StreamLeft) -> Result<StreamMark, Refusal> {
    let blob = if stream.bytes.is_empty() {
        None
    } else {
        Some(core.stage_blob(&stream.bytes)?)
    };
    Ok(StreamMark {
        label: stream.label,
        blob,
        byte_len: stream.bytes.len() as u64,
        used_a_secret: stream.used_a_secret,
    })
}

fn hydrate(
    core: &dyn CoreCalls,
    view: &dyn View,
    key: &RowKey,
    mark: StreamMark,
) -> Result<StreamLeft, Refusal> {
    let bytes = match mark.blob {
        Some(hash) => core.read_blob(
            view,
            key,
            &hash,
            ByteRange {
                from: 0,
                len: mark.byte_len,
            },
        )?,
        None => Vec::new(),
    };
    Ok(StreamLeft {
        label: mark.label,
        bytes,
        used_a_secret: mark.used_a_secret,
    })
}

/// Scan the log once. A heartbeat renews only its own run, even when several
/// children of this agent have outstanding tries. Keep old keys for cleanup.
fn recorded_alive(
    view: &dyn View,
    a: &AttachmentRow,
    run: Option<Id>,
) -> (Vec<RowKey>, BTreeMap<Id, Moment>) {
    let mut keys = Vec::new();
    let mut newest = BTreeMap::new();
    for (key, row) in view.scan(&kinds::ALIVE_LOG, &[]) {
        let Some(logged) = ReadLogged::read(&row).filter(|l| l.verb == verbs::ALIVE) else {
            continue;
        };
        let Ok(t) = postcard::from_bytes::<AliveArgs>(&logged.asked) else {
            continue;
        };
        if t.agent != a.agent || run.is_some_and(|id| id != t.run) {
            continue;
        }
        keys.push(RowKey::new(kinds::ALIVE_LOG, key));
        if logged.at >= a.at {
            let last = newest.entry(t.run).or_insert(logged.at);
            *last = (*last).max(logged.at);
        }
    }
    (keys, newest)
}

fn ended_kept(cx: &ActContext) -> usize {
    lease::kept_of(match cx.settings.get(&keys::ENDED_KEPT) {
        None | Some(Value::Absent) => None,
        Some(kept) => Some(kept.as_int().unwrap_or(1)),
    })
}

/// What the inbox holds that a harness carries without a hand-over of the dispatcher: a child somebody spawned, and a
/// scheduled occurrence (the wake of a job's firing, which stands on the firing's work).
enum Waiting {
    Child,
    Occurrence,
}

impl Waiting {
    fn of(wake: &WakeShown) -> Option<Self> {
        match (wake.cause.kind.as_str(), wake.cause.row.table.as_str()) {
            ("dispatch.spawn", "dispatch.child") => Some(Self::Child),
            ("run.work", "run.work") => Some(Self::Occurrence),
            _ => None,
        }
    }
}

/// A bound child fill cannot write rows. Dispatch retires its spawn wake in
/// the same commit that hears its end. Check every page before pruning, even
/// wakes too old to offer on this attachment. Only the harness reads the inbox.
///
/// A scheduled occurrence is offered with the children, the oldest of both first. Nobody retires its wake, so it is
/// offered from the attachment's own mark on (`occurrences_to`), and its try is closed by the seat (`lease`).
fn prune_and_find_child(
    core: &dyn CoreCalls,
    a: &mut AttachmentRow,
) -> Result<(Option<CarriedTry>, bool), Refusal> {
    let mut args = InboxArgs {
        agent: a.agent,
        cursor: Vec::new(),
        size: None,
    };
    let mut pending = BTreeSet::new();
    let mut first = None;
    loop {
        let frame = ActInput {
            args: encode(&args),
            ..ActInput::default()
        };
        let read = match core.read_as_viewer(&Name::new("dispatch.inbox"), &frame.encode()) {
            Ok(read) => read,
            // A dispatcher offering only the port gives no evidence of retirement.
            Err(r) if r.word.as_str() == "gate.no_such_verb" => return Ok((None, false)),
            Err(r) => return Err(r),
        };
        let page: InboxShown = decode(&read.output)?;
        if page.wakes.is_empty() {
            break;
        }
        for w in page.wakes {
            let offered = w.place.is_inside(&a.place) && w.at >= a.at;
            match Waiting::of(&w) {
                None => {}
                Some(Waiting::Child) => {
                    let id = Id::from_stored(&w.cause.row.key).ok_or_else(lease::not_this_try)?;
                    pending.insert(id);
                    if first.is_none() && offered && !lease::has_ended(a, id) {
                        first = Some((id, w.wake, w.at, Waiting::Child));
                    }
                }
                Some(Waiting::Occurrence) => {
                    // Whoever may wake the agent wrote this cause: one that names no work is no occurrence, and
                    // never a reason to refuse the harness.
                    let Some(id) = Id::from_stored(&w.cause.row.key) else {
                        continue;
                    };
                    let place = InboxPlace { at: w.at, wake: w.wake };
                    if first.is_none() && offered && !lease::occurrence_is_behind(a, place) {
                        first = Some((id, w.wake, w.at, Waiting::Occurrence));
                    }
                }
            }
        }
        args.cursor = page.cursor;
    }
    let before = a.unanswered.len();
    a.unanswered.retain(|e| !e.child || pending.contains(&e.id));
    let mut pruned = a.unanswered.len() != before;
    if let Some(c) = &a.carried {
        if c.run.is_some() || c.occurrence.is_some() || pending.contains(&c.id) {
            return Ok((None, pruned));
        }
        // Dispatch heard the child's result (or its lease expired at the port).
        a.handed += c.wakes.len() as u64;
        a.carried = None;
        pruned = true;
    }
    let next = first.map(|(id, wake, at, waiting)| match waiting {
        Waiting::Occurrence => lease::occurrence(a.agent, id, wake, at),
        Waiting::Child => {
            let (fork_spec, lane_key) = own_fork(core, a.agent, id).unzip();
            CarriedTry {
                run: None,
                id,
                wakes: vec![wake],
                taken: Default::default(),
                last_call: at,
                end: None,
                streams: Vec::new(),
                wrap_at: None,
                fork_spec,
                lane_key,
                stop_rev: 0,
                stop_reason: None,
                occurrence: None,
            }
        }
    });
    Ok((next, pruned))
}

/// What the dispatcher says of `child` as a fork of `agent` itself. An inbox wake names no asker, so the child of
/// another being, and one whose start said no spec, has none; neither does a caller who may not list the forks. The
/// try is carried all the same.
fn own_fork(core: &dyn CoreCalls, agent: Id, child: Id) -> Option<(ForkSpec, LaneKey)> {
    let args = ForksListArgs {
        principal: agent,
        include_ended: false,
        archetype: None,
        anchor: None,
        size: None,
        brief: false,
        driven_by: None,
    };
    let frame = ActInput {
        args: encode(&args),
        ..ActInput::default()
    };
    let read = core.read_as_viewer(&outside::DISPATCH_FORKS_LIST, &frame.encode());
    let listed: ForksListed = decode(&read.ok()?.output).ok()?;
    let fork = listed.forks.into_iter().find(|f| f.child == Some(child))?;
    Some((fork.spec, fork.lane))
}

enum Access {
    Harness,
    Detach,
}

struct Standing {
    row: Row,
    attachment: AttachmentRow,
    needs_grant: bool,
}

impl Access {
    /// Gate binds power selection to the same row and caller rules checked at execution.
    /// The attacher may detach directly, but needs a grant to use another agent's harness.
    fn standing(self, cx: &ActContext, view: &dyn View, agent: &Id) -> Result<Standing, Refusal> {
        let (row, attachment) = attachment(view, agent)?
            .filter(|(row, a)| a.attached && row.place.is_inside(&cx.place))
            .ok_or_else(not_attached)?;
        let caller = cx.actor.person_id();
        let agent = caller == Some(attachment.agent);
        let attacher = caller == Some(attachment.by);
        let needs_grant = match self {
            Self::Detach => !agent && !attacher,
            Self::Harness if agent || attacher => !agent,
            Self::Harness => return Err(not_attached()),
        };
        Ok(Standing {
            row,
            attachment,
            needs_grant,
        })
    }

    fn bound(
        self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        agent: &Id,
    ) -> Result<(Row, AttachmentRow, bool), Refusal> {
        let Standing {
            row,
            mut attachment,
            needs_grant,
        } = self.standing(cx, view, agent)?;
        if needs_grant && !core.grant_basis().is_granted() {
            return Err(not_attached());
        }
        let (next, pruned) = prune_and_find_child(core, &mut attachment)?;
        if attachment.carried.is_none() && attachment.unanswered.len() < ended_kept(cx) {
            attachment.carried = next;
        }
        Ok((row, attachment, pruned))
    }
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

    /// The Gate proves the caller's own identity. Only a caller naming somebody else
    /// must also see that person's row, so attach cannot reveal an unseen agent.
    fn attach(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: AttachArgs,
    ) -> Result<Answer, Refusal> {
        let by = cx.actor.person_id().ok_or_else(not_attached)?;
        let shown = by == args.agent
            || view
                .get(&RowKey::by_id(
                    core_pack_api::rows::memory::TABLE_ENTITY,
                    args.agent,
                ))
                .is_some_and(|r| r.kind == kinds::PERSON);
        if !shown || !core.person_is_live_agent(args.agent) {
            return Err(Refusal::new(
                words::NO_SUCH_AGENT,
                "no live agent of that id is shown at this place",
            ));
        }
        let read = attachment(view, &args.agent)?;
        let mut row = lease::attach(
            read.as_ref().map(|(_, a)| a),
            args.agent,
            by,
            args.harness,
            cx.place,
            cx.at,
        )?;
        prune_and_find_child(core, &mut row)?;
        let batch = put(view, core, read.as_ref().map(|(r, _)| r), &row, &[])?;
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

    fn detach(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: AgentArgs,
    ) -> Result<Answer, Refusal> {
        let (read, mut a, _) = Access::Detach.bound(cx, view, core, &args.agent)?;
        let (calls, alive) = recorded_alive(view, &a, None);
        let newest = a.carried.as_ref().and_then(|c| alive.get(&c.id).copied());
        lease::renew(&mut a, newest);
        let ended = lease::detach(&mut a);
        let written = put(view, core, Some(&read), &a, &[])?;
        let batch = calls.into_iter().fold(written, Batch::delete);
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

    fn take(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: TakeArgs,
    ) -> Result<Answer, Refusal> {
        let (_, a, _) = Access::Harness.bound(cx, view, core, &args.agent)?;
        let taken = match a
            .carried
            .as_ref()
            .filter(|c| c.end.is_none() && !lease::past_wrap(c, cx.at))
        {
            Some(c) => {
                let fork_spec = c.fork_spec.clone();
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
                    fork_spec,
                }
            }
            None => WakesTaken {
                run: None,
                wakes: Vec::new(),
                cursor: args.cursor,
                fork_spec: None,
            },
        };
        Ok(Answer {
            output: encode(&taken),
            ..Answer::default()
        })
    }

    /// Gate records a successful read. The next hand-over renews the lease up to wrap_at.
    fn alive(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: AliveArgs,
    ) -> Result<Answer, Refusal> {
        let (_, a, _) = Access::Harness.bound(cx, view, core, &args.agent)?;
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
                stop_rev: c.stop_rev,
            }),
            ..Answer::default()
        })
    }

    fn ack(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: AckArgs,
    ) -> Result<Answer, Refusal> {
        let (read, mut a, pruned) = Access::Harness.bound(cx, view, core, &args.agent)?;
        let (out, changed) = lease::ack(&mut a, &args.run, &args.wakes, cx.at)?;
        let batch = if changed || pruned {
            put(view, core, Some(&read), &a, &[])?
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

    fn result(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: ResultArgs,
    ) -> Result<Answer, Refusal> {
        let (read, mut a, pruned) = Access::Harness.bound(cx, view, core, &args.agent)?;
        let carried = a
            .carried
            .as_ref()
            .filter(|c| c.id == args.run)
            .ok_or_else(lease::not_this_try)?;
        // A scheduled occurrence keeps no end, so nothing of what it left is staged.
        let marks = if carried.end.is_none() && carried.occurrence.is_none() {
            args.streams
                .into_iter()
                .map(|s| stage(core, s))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };
        let first = lease::result(&mut a, &args.run, args.end, &marks, cx.at)?;
        let batch = if first {
            let (calls, _) = recorded_alive(view, &a, Some(args.run));
            let written = put(view, core, Some(&read), &a, &marks)?;
            calls.into_iter().fold(written, Batch::delete)
        } else if pruned {
            put(view, core, Some(&read), &a, &[])?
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

    /// The try ends here at once, as a result would end it, and the dispatcher hears the end at its next try. The
    /// calls of its harness are refused nothing: an `alive` says that it was stopped.
    fn cancel(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: CancelArgs,
    ) -> Result<Answer, Refusal> {
        if args.reason.len() > REASON_MAX_BYTES {
            return Err(Refusal::new(
                words::REASON_TOO_LONG,
                "a cancel's reason holds at most 200 bytes",
            ));
        }
        let (read, mut a, pruned) = Access::Detach.bound(cx, view, core, &args.agent)?;
        // Every member's role has the power of the verb, and another agent is no more than a member here.
        let own = [a.agent, a.by].map(Some).contains(&cx.actor.person_id());
        if !own && !core.owners().is_ok_and(|owners| cx.actor_is_owner(&owners)) {
            return Err(not_attached());
        }
        let (out, changed) = lease::cancel(&mut a, &args.run, args.reason, cx.at)?;
        let batch = if changed {
            let (calls, _) = recorded_alive(view, &a, Some(args.run));
            let written = put(view, core, Some(&read), &a, &[])?;
            calls.into_iter().fold(written, Batch::delete)
        } else if pruned {
            put(view, core, Some(&read), &a, &[])?
        } else {
            Batch::new()
        };
        Ok(Answer {
            output: encode(&out),
            batch,
            ..Answer::default()
        }
        .ending_in(words::ENDED))
    }

    fn seat_run(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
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
        let (calls, alive) = recorded_alive(view, &a, None);
        let carried_newest = a.carried.as_ref().and_then(|c| alive.get(&c.id).copied());
        let run_newest = alive.get(&run).copied();
        let lease = lease::lease_of(self.int(cx, &keys::LEASE_MS));
        let kept = ended_kept(cx);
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
        // Before ack the first child exists only in the inbox and the alive log.
        // Give back a queued child without running its waiting clock, but never
        // let a heartbeat delay the delivery of an already recorded end.
        let (marked, changed) = if child
            && !lease::has_ended(&a, run)
            && alive.iter().any(|(&id, &at)| {
                id != run && !lease::gone(at, cx.at, lease) && !lease::has_ended(&a, id)
            }) {
            (lease::gave_back(), false)
        } else {
            lease::hand_over(&mut a, request, cx.at, lease, kept, carried_newest)?
        };
        let key = attachment_key(&a.agent);
        let mut answer = SeatEnded {
            end: marked.end,
            undone: marked.undone,
            streams: marked
                .streams
                .into_iter()
                .map(|s| hydrate(core, view, &key, s))
                .collect::<Result<_, _>>()?,
        };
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
                if lease::gone(run_newest.unwrap_or(last).max(last), cx.at, lease) {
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
        // A give-back leaves heartbeats for the next hand-over.
        let gave_back = answer.end == SeatEnd::GaveBack;
        let batch = if !gave_back && (changed || !calls.is_empty()) {
            let written = put(view, core, Some(&read), &a, &[])?;
            calls.into_iter().fold(written, Batch::delete)
        } else {
            Batch::new()
        };
        let ended = !matches!(answer.end, SeatEnd::GaveBack | SeatEnd::Parked { .. });
        Ok(Answer {
            output: encode(&answer),
            batch,
            ends_in: ended.then_some(words::ENDED),
            ..Answer::default()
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
        } else if name == &verbs::CANCEL {
            decode::<CancelArgs>(&frame.args)?.agent
        } else {
            return Ok(PowerRequirement::ordinary());
        };
        let access = if [verbs::DETACH, verbs::CANCEL].contains(name) {
            Access::Detach
        } else {
            Access::Harness
        };
        let standing = access.standing(cx, view, &agent)?;
        let bound = vec![(attachment_key(&agent), standing.row.version())];
        Ok(if standing.needs_grant {
            PowerRequirement::act_power_bound(bound)
        } else {
            PowerRequirement::ordinary_bound(bound)
        })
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
            n if n == &verbs::ATTACH => self.attach(cx, view, core, decode(&args)?),
            n if n == &verbs::DETACH => self.detach(cx, view, core, decode(&args)?),
            n if n == &verbs::TAKE => self.take(cx, view, core, decode(&args)?),
            n if n == &verbs::ALIVE => self.alive(cx, view, core, decode(&args)?),
            n if n == &verbs::ACK => self.ack(cx, view, core, decode(&args)?),
            n if n == &verbs::RESULT => self.result(cx, view, core, decode(&args)?),
            n if n == &verbs::CANCEL => self.cancel(cx, view, core, decode(&args)?),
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
            _ => self.seat_run(cx, view, core, decode(&args)?),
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
