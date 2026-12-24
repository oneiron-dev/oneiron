//! `dispatch.wake`: records what is due once per `(agent, cause)` in `dispatch.cursor` and starts
//! nothing. Also houses the shared `tasks.fact` wire projection and cursor key helpers.

use super::{decode_exact, encode};
use crate::forms::{Cause, CursorRow, MessageClass, WakeArgs, WakeRecord, Woken};
use crate::{kinds, outside, wake_id, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Draft, KindDecl, Row, RowIndex, RowKey, View};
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

/// Validated `tasks.fact` cause key (`<33-byte task Id>/<33-byte fact Id>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ParsedTaskCause {
    pub task: Id,
    pub fact: Id,
}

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
    let fact = Id::from_stored(&key[34..67]).ok_or_else(|| {
        Refusal::new(
            words::UNREADABLE,
            "tasks.fact cause key carries an invalid fact id",
        )
    })?;
    Ok(ParsedTaskCause { task, fact })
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
        Ok(CursorRow::Run(_) | CursorRow::RoomRun(_)) => BTreeSet::new(),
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

pub(crate) fn run_wake(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    args_bytes: &[u8],
) -> Result<Answer, Refusal> {
    let args: WakeArgs = decode_exact(args_bytes, "the arguments of dispatch.wake")?;
    let _ = message_class_from_u8(args.class)?;

    if args.cause.kind == kinds::CHILD || args.cause.row.table == kinds::CHILD {
        return Err(Refusal::new(
            words::CUT_RUN_REFUSED,
            "a cut run under dispatch.child cannot be woken through dispatch.wake",
        ));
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

    let wake = wake_id(&args.agent, &args.cause);
    if let Some(existing) = read_wake(view, wake)? {
        if existing.wake == wake && existing.agent == args.agent && existing.cause == args.cause {
            return Ok(Answer {
                output: encode(&Woken { wake }),
                ..Answer::default()
            });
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
        std::slice::from_ref(&source),
    )?;
    Ok(Answer {
        output: encode(&Woken { wake }),
        batch,
        ..Answer::default()
    })
}
