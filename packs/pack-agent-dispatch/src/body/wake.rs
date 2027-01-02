//! `dispatch.wake`: records what is due once per `(agent, cause, facet)` in `dispatch.cursor` and starts
//! nothing. Also houses the shared `tasks.fact` wire projection and cursor key helpers.

use super::{decode_exact, encode};
use crate::forms::{
    AskNoticeRecord, Cause, CursorRow, MessageClass, WakeArgs, WakeCarried, WakeRecord, Woken,
};
use crate::{facet_wake_id, kinds, outside, wake_id, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::carry::facet_policy::is_facet_slug;
use core_pack_api::notifier::{ASK_KIND, Delivery, Notice};
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowIndex, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use forms_tasks::TryDisposition;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Exact canonical projection of `pack_tasks::facts::Fact` for `tasks.fact` decoding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TaskFact {
    Owner {
        owner: Id,
    },
    Assigned {
        to: Id,
        by: Id,
        replaces: Option<Id>,
        sets_aside: Option<Id>,
    },
    Accepted {
        by: Id,
        attempt: Id,
        number: u32,
        after: Option<Id>,
        machine: Option<Id>,
    },
    ConsultAssignee {
        asker: Id,
        assignee: Option<Id>,
    },
    Cancelled {
        by: Id,
    },
    Acked {
        by: Id,
    },
    CheckedIn {
        by: Id,
        checkin: Id,
    },
    Given {
        to: Id,
        by: Id,
    },
    Closed {
        by: Id,
        result: Id,
    },
    Reopened {
        by: Id,
        sets_aside: Id,
    },
    TryDisposed {
        by: Id,
        attempt: Id,
        kind: TryDisposition,
        reason: String,
    },
    Paused {
        by: Id,
        attempt: Id,
        reason: String,
        head: String,
        session: String,
        session_id: String,
        via: String,
    },
    Resumed {
        by: Id,
        pause: Id,
    },
}

/// Exact canonical projection of `pack_tasks::forms::FactRow`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TaskFactRow {
    pub task: Id,
    pub fact: TaskFact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ParsedTaskCause {
    pub task: Id,
}

/// Validated `tasks.fact` cause key (`<33-byte task Id>/<33-byte fact Id>`).
pub(crate) fn parse_task_fact_cause(cause: &Cause) -> Result<ParsedTaskCause, Refusal> {
    if cause.kind != outside::TASKS_FACT || cause.row.table != outside::TASKS_FACT {
        return Err(Refusal::new(
            words::UNREADABLE,
            "held-task cause must name table and kind tasks.fact",
        ));
    }
    let key = cause.row.key.as_slice();
    if key.len() != 67 || key[33] != b'/' {
        return Err(Refusal::new(
            words::UNREADABLE,
            "tasks.fact cause key must be <task-id>/<fact-id>",
        ));
    }
    let task = Id::from_stored(&key[..33]).ok_or_else(|| {
        Refusal::new(
            words::UNREADABLE,
            "tasks.fact cause key carries an invalid task id",
        )
    })?;
    Id::from_stored(&key[34..67]).ok_or_else(|| {
        Refusal::new(
            words::UNREADABLE,
            "tasks.fact cause key carries an invalid fact id",
        )
    })?;
    Ok(ParsedTaskCause { task })
}

/// The end of the key of each wake in `dispatch.cursor`: no run's cursor there has it.
pub(crate) const WAKE_ROW: &[u8] = b"/wake";

/// The wakes by the agent they wait for (row the-inbox-page-reads-one-agents-wakes-by-an-index): a wake's row of
/// `dispatch.cursor` is filed under the stored id of its agent, a run's cursor under none, and a row that reads as
/// neither under [`UNREADABLE_ROW`]. The Store keeps it in memory beside the rows (`CompiledBody::row_indexes`), made
/// from the rows it holds when the vault opens, so a wake kept before it is filed too. No row or stored form holds it.
pub(crate) const WAKES_BY_AGENT: RowIndex = RowIndex {
    name: Name::new("dispatch.wakes_by_agent"),
    table: kinds::CURSOR,
    keys: agent_of_wake,
};

/// The key [`WAKES_BY_AGENT`] files a row under whose agent cannot be read: every page reads it, so that a wake that
/// does not decode refuses the page as before and is never passed over. A stored id is longer.
pub(crate) const UNREADABLE_ROW: &[u8] = b"unreadable";

fn agent_of_wake(row: &Row) -> BTreeSet<Vec<u8>> {
    match row.read_in_form::<CursorRow>() {
        Ok(CursorRow::Wake(wake)) => BTreeSet::from([wake.agent.to_stored().to_vec()]),
        Ok(CursorRow::Run(_) | CursorRow::RoomRun(_) | CursorRow::NoteRun(_)) => BTreeSet::new(),
        Err(_) => BTreeSet::from([UNREADABLE_ROW.to_vec()]),
    }
}

pub(crate) fn wake_key(wake: Id) -> RowKey {
    RowKey::new(
        kinds::CURSOR,
        [wake.to_stored().as_slice(), WAKE_ROW].concat(),
    )
}

pub(crate) fn run_key(run: Id) -> RowKey {
    RowKey::new(
        kinds::CURSOR,
        [run.to_stored().as_slice(), b"/run"].concat(),
    )
}

pub(crate) fn read_wake(view: &dyn View, wake: Id) -> Result<Option<WakeRecord>, Refusal> {
    let row = view.get(&wake_key(wake));
    row.map(|row| wake_of(&row)).transpose()
}

/// A seat names unacknowledged wakes by id. Redeliver only wakes still shown for
/// this agent and place, and of the run's own facet: another facet has a run of its own.
/// The run's original wake is already in the request.
pub(super) fn redeliver(
    cx: &ActContext,
    view: &dyn View,
    agent: Id,
    facet_id: Option<&str>,
    undone: &[Id],
    wakes: &mut Vec<WakeCarried>,
) -> Result<(), Refusal> {
    if undone.is_empty() {
        return Ok(());
    }
    let mut seen: BTreeSet<_> = wakes.iter().map(|w| w.wake).collect();
    for &wake in undone {
        if seen.insert(wake)
            && let Some(w) = read_wake(view, wake)?
            && w.wake == wake
            && w.agent == agent
            && w.facet_id.as_deref() == facet_id
            && w.place == cx.place
        {
            wakes.push(WakeCarried {
                wake,
                cause: w.cause,
                class: message_class_from_u8(w.class)?,
                caused_by: w.woken_by,
            });
        }
    }
    Ok(())
}

/// The wake that a row of `dispatch.cursor` holds.
pub(crate) fn wake_of(row: &Row) -> Result<WakeRecord, Refusal> {
    match row.read_in_form::<CursorRow>() {
        Ok(CursorRow::Wake(record)) => Ok(record),
        _ => Err(Refusal::new(
            words::UNREADABLE,
            "stored wake record in dispatch.cursor does not decode",
        )),
    }
}

pub(crate) fn message_class_from_u8(raw: Option<u8>) -> Result<MessageClass, Refusal> {
    match raw {
        None => Ok(MessageClass::FollowUp),
        Some(0) => Ok(MessageClass::Interrupt),
        Some(1) => Ok(MessageClass::Steer),
        Some(2) => Ok(MessageClass::FollowUp),
        Some(3) => Ok(MessageClass::Digest),
        Some(_) => Err(Refusal::new(
            words::UNREADABLE,
            "wake class value is outside MessageClass",
        )),
    }
}

pub(crate) fn memory_writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    WriteContext {
        writer: core.memory().writer().unwrap_or(Writer {
            id: cx.actor.id,
            class: WriterClass::Outside,
        }),
        at: cx.at,
    }
}

/// The facet a caller names is a slug, as a mention of it is read; its text is a part of the ids made from it.
pub(super) fn facet_named(facet_id: Option<&str>) -> Result<(), Refusal> {
    if facet_id.is_none_or(is_facet_slug) {
        return Ok(());
    }
    Err(Refusal::new(
        words::UNREADABLE,
        "facet_id is not the id of a facet: 1 to 32 of a-z, 0-9, _ and -, the first a letter or a digit",
    ))
}

pub(crate) fn run_wake(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    args_bytes: &[u8],
) -> Result<Answer, Refusal> {
    let args: WakeArgs = decode_exact(args_bytes, "the arguments of dispatch.wake")?;
    let _ = message_class_from_u8(args.class)?;
    facet_named(args.facet_id.as_deref())?;

    if args.cause.kind == kinds::CHILD || args.cause.row.table == kinds::CHILD {
        return Err(Refusal::new(
            words::CUT_RUN_REFUSED,
            "a cut run under dispatch.child cannot be woken through dispatch.wake",
        ));
    }

    // A task is held, and a review or a note's edit is asked, of the person and of no facet of it: no run of a facet
    // takes any of them up.
    let of_the_person = args.cause.kind == outside::TASKS_FACT || delivery_name(&args.cause.kind);
    if args.facet_id.is_some() && of_the_person {
        return Err(Refusal::new(
            words::UNREADABLE,
            "a task, a review or a note's edit wakes the agent itself, with no facet_id",
        ));
    }

    // Only the producer can originate a review's or a note's wake. A replay through
    // dispatch.wake may acknowledge one, never substitute a line or a source.
    if delivery_name(&args.cause.kind)
        || delivery_name(&args.cause.row.table)
        || args
            .from
            .as_ref()
            .is_some_and(|key| delivery_name(&key.table))
    {
        let key = &args.cause.row.key;
        let admitted = view.get(&args.cause.row).and_then(|row| {
            review_wake(cx, core, key, &row, args.agent)
                .or_else(|| note_edit_wake(cx, core, key, &row, args.agent))
        });
        let wake = admitted
            .filter(|w| {
                w.cause == args.cause && args.from.as_ref().is_none_or(|_| args.from == w.from)
            })
            .ok_or_else(|| Refusal::new(words::NOT_ALLOWED, "no such admitted delivery"))?;
        return Ok(Answer {
            output: encode(&Woken { wake: wake.wake }),
            ..Answer::default()
        });
    }

    let source = if args.cause.kind == outside::TASKS_FACT {
        let parsed = parse_task_fact_cause(&args.cause)?;
        let row = view.get(&args.cause.row).ok_or_else(|| {
            Refusal::new(
                words::NOT_HOLDER,
                "the named tasks.fact row is not shown at this place",
            )
        })?;
        if row.kind != outside::TASKS_FACT || row.place != cx.place {
            return Err(Refusal::new(
                words::NOT_HOLDER,
                "the named tasks.fact row does not stand at this call place",
            ));
        }
        let fact_row: TaskFactRow = row.read_in_form().map_err(|_| {
            Refusal::new(
                words::UNREADABLE,
                "the named tasks.fact row does not decode as a task fact",
            )
        })?;
        if fact_row.task != parsed.task {
            return Err(Refusal::new(
                words::AMBIGUOUS_FACT,
                "the named tasks.fact row does not match its key task id",
            ));
        }
        match fact_row.fact {
            TaskFact::Accepted { by, .. } if by == args.agent && by == row.stamp.who => {}
            _ => {
                return Err(Refusal::new(
                    words::NOT_HOLDER,
                    "the named tasks.fact row is not an authentic Accepted fact for this agent",
                ));
            }
        }
        let task_entity = RowKey::by_id(TABLE_ENTITY, parsed.task);
        if let Some(from) = &args.from
            && from != &task_entity
        {
            return Err(Refusal::new(
                words::UNREADABLE,
                "for a tasks.fact wake, from must name the task entity or be omitted",
            ));
        }
        task_entity
    } else {
        args.from.clone().unwrap_or_else(|| args.cause.row.clone())
    };

    let (wake, batch) = record(cx, view, core, cursor_kind, args, &source)?;
    Ok(Answer {
        output: encode(&Woken { wake }),
        batch,
        ..Answer::default()
    })
}

/// Record an authenticated cause once, whether admitted by `dispatch.wake` or produced by
/// `dispatch.step` itself. In both cases the inbox is restricted to readers of the source.
pub(super) fn record(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    args: WakeArgs,
    source: &RowKey,
) -> Result<(Id, Batch), Refusal> {
    let wake = facet_wake_id(&args.agent, &args.cause, args.facet_id.as_deref());
    if let Some(existing) = read_wake(view, wake)? {
        if existing.wake == wake
            && existing.agent == args.agent
            && existing.cause == args.cause
            && existing.facet_id == args.facet_id
        {
            return Ok((wake, Batch::new()));
        }
        return Err(Refusal::new(
            words::UNREADABLE,
            "stored wake record disagrees with its deterministic wake id",
        ));
    }

    let record = CursorRow::Wake(WakeRecord {
        wake,
        agent: args.agent,
        cause: args.cause,
        line: args.line,
        class: args.class,
        job: args.job,
        from: args.from,
        woken_by: cx.actor.id,
        woken_at: cx.at,
        place: cx.place,
        facet_id: args.facet_id,
    });
    let key = wake_key(wake);
    let draft = Draft::in_form(key, kinds::CURSOR, cx.place, &record).map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            "wake record does not encode in its stored form",
        )
    })?;
    let batch = core.memory().put_table_row(
        view,
        cursor_kind,
        &memory_writer(cx, core),
        draft,
        std::slice::from_ref(source),
    )?;
    Ok((wake, batch))
}

/// `dispatch.notify`: core-only filler of `checkin.notifier checkin.notifier.send`.
/// Records at most one durable `dispatch.cursor` wake per `(agent, ask)` via `wake_id` at the
/// ask's place (`cx.place`), backed by a content-free `dispatch.notice` source row at that place.
pub(crate) fn run_notify(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    args_bytes: &[u8],
) -> Result<Answer, Refusal> {
    let notice: Notice = decode_exact(args_bytes, "the notice of checkin.notifier")?;
    let cause = Cause {
        kind: ASK_KIND,
        row: RowKey::by_id(ASK_KIND, notice.ask),
    };
    let mut seen = BTreeSet::new();
    let mut to_write = Vec::new();
    for agent in notice.to {
        if !seen.insert(agent) {
            continue;
        }
        let wake = wake_id(&agent, &cause);
        if let Some(existing) = read_wake(view, wake)? {
            if existing.wake == wake && existing.agent == agent && existing.cause == cause {
                continue;
            }
            return Err(Refusal::new(
                words::UNREADABLE,
                "stored wake record disagrees with its deterministic wake id",
            ));
        }
        to_write.push((agent, wake));
    }
    if to_write.is_empty() {
        return Ok(Answer {
            output: encode(&Delivery::Sent),
            ..Answer::default()
        });
    }
    let notice_key = RowKey::by_id(kinds::NOTICE, notice.ask);
    let notice_batch = if view.get(&notice_key).is_none() {
        let record = AskNoticeRecord {
            ask: notice.ask,
            rung: notice.rung,
            class: notice.class,
            effect: notice.effect,
            held: notice.held,
            place: cx.place,
        };
        let draft =
            Draft::in_form(notice_key.clone(), kinds::NOTICE, cx.place, &record).map_err(|_| {
                Refusal::new(
                    words::UNREADABLE,
                    "ask notice record does not encode in its stored form",
                )
            })?;
        Batch::new()
            .expect(notice_key.clone(), Expected::Absent)
            .put(draft)
    } else {
        Batch::new()
    };
    let writer = memory_writer(cx, core);
    let mut batch = notice_batch.clone();
    for (agent, wake) in to_write {
        let record = CursorRow::Wake(WakeRecord {
            wake,
            agent,
            cause: cause.clone(),
            line: None,
            class: None,
            job: None,
            from: None,
            woken_by: cx.actor.id,
            woken_at: cx.at,
            place: cx.place,
            facet_id: None,
        });
        let draft =
            Draft::in_form(wake_key(wake), kinds::CURSOR, cx.place, &record).map_err(|_| {
                Refusal::new(
                    words::UNREADABLE,
                    "wake record does not encode in its stored form",
                )
            })?;
        let wake_batch = core.memory().put_table_row_in_batch(
            view,
            cursor_kind,
            &writer,
            draft,
            std::slice::from_ref(&notice_key),
            &notice_batch,
        )?;
        batch = batch.and(wake_batch);
    }
    Ok(Answer {
        output: encode(&Delivery::Sent),
        batch,
        ..Answer::default()
    })
}

/// The names under which only their producer records a wake.
fn delivery_name(name: &Name) -> bool {
    name.as_str().starts_with("artifacts.review.")
        || name.as_str() == "review.batch.deliver"
        || *name == outside::NOTES_EDIT_DELIVERY
}

/// The delivery itself is the durable wake, committed by the sender with
/// the immutable batch. Read only its named fields, never feedback text.
/// The Gate has narrowed the row by its sources (including the batch).
pub(super) fn review_wake(
    cx: &ActContext,
    core: &dyn CoreCalls,
    key: &[u8],
    row: &Row,
    agent: Id,
) -> Option<crate::forms::WakeShown> {
    if row.kind != outside::REVIEW_DELIVERY
        || !row.place.is_inside(&cx.place)
        || row.field_in_form::<String>("contract").ok()? != "review.batch.deliver"
        || row.field_in_form::<Id>("recipient").ok()? != agent
        || row.field_in_form::<Id>("sender").ok()? != row.stamp.who
    {
        return None;
    }
    let batch: RowKey = row.field_in_form("batch").ok()?;
    let delivery_id: Id = row.field_in_form("delivery_id").ok()?;
    if batch.table.as_str() != "artifacts.review.batch"
        || key != [agent.to_stored().as_slice(), &delivery_id.to_stored()].concat()
        || (cx.actor.person_id() != Some(agent)
            && !core.person_has_own_power(agent, &crate::verbs::INBOX))
    {
        return None;
    }
    Some(crate::forms::WakeShown {
        wake: delivery_id,
        cause: Cause {
            kind: outside::REVIEW_DELIVERY,
            row: RowKey::new(outside::REVIEW_DELIVERY, key.to_vec()),
        },
        class: MessageClass::FollowUp,
        from: Some(batch),
        at: row.stamp.when,
        place: row.place,
        job: None,
        facet_id: None,
    })
}

/// What one `notes.edit_delivery` row names: ids only, never the instruction nor a word of the note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NoteDelivery {
    pub delivery_id: Id,
    pub request: Id,
    pub note: Id,
    pub sender: Id,
}

/// The delivery that `row` under `key` holds for `agent`: none when the row, its key or its stamp
/// disagree, or when it is somebody else's. The caller checks the place.
pub(super) fn note_delivery(key: &[u8], row: &Row, agent: Id) -> Option<NoteDelivery> {
    let id = |name| row.field_in_form::<Id>(name).ok();
    let found = NoteDelivery {
        delivery_id: id("delivery_id")?,
        request: id("request")?,
        note: id("note")?,
        sender: id("sender")?,
    };
    let named = [agent.to_stored(), found.delivery_id.to_stored()].concat();
    (row.kind == outside::NOTES_EDIT_DELIVERY
        && row.field_in_form::<String>("contract").ok()? == "notes.edit_request.deliver"
        && id("recipient")? == agent
        && found.sender == row.stamp.who
        && key == named)
        .then_some(found)
}

/// The delivery of an edit request is its durable wake, committed by the notes pack with the request.
/// The Gate has narrowed the row by its sources (the note among them).
pub(super) fn note_edit_wake(
    cx: &ActContext,
    core: &dyn CoreCalls,
    key: &[u8],
    row: &Row,
    agent: Id,
) -> Option<crate::forms::WakeShown> {
    if !row.place.is_inside(&cx.place) {
        return None;
    }
    let found = note_delivery(key, row, agent)?;
    if cx.actor.person_id() != Some(agent)
        && !core.person_has_own_power(agent, &crate::verbs::INBOX)
    {
        return None;
    }
    Some(crate::forms::WakeShown {
        wake: found.delivery_id,
        cause: Cause {
            kind: outside::NOTES_EDIT_DELIVERY,
            row: RowKey::new(outside::NOTES_EDIT_DELIVERY, key.to_vec()),
        },
        class: MessageClass::FollowUp,
        from: Some(RowKey::by_id(TABLE_ENTITY, found.note)),
        at: row.stamp.when,
        place: row.place,
        job: None,
        facet_id: None,
    })
}
