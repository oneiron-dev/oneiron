//! `room.threads`: the threads of a room the caller may read, each as the one rule reads it now
//! ([`crate::thread_liveness`]). `talk` says which threads there are and when each was last written in, `tasks` which
//! tasks were made from them, both inside the caller's own act: a private thread its reader may not read is in neither
//! answer, so it is in no list and no count here. Links, moments and counts, no text of a turn (ROOM-I1); nothing is
//! stored.

use super::{RoomBody, encode, over_bound, unreadable};
use crate::forms::{THREADS_FIRST_PAGE, ThreadSeen, ThreadState, Threads, ThreadsArgs};
use crate::one_thread::{TaskNow, ThreadMoments, one_thread};
use crate::{keys, leans_on};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::{
    ActContext, ActInput, Answer, CoreCalls, InnerCall, READ_ROSTER, ScopeRoster, ScopeRosterQuery,
};
use forms_talk::{ReadThreadsArgs, ThreadName, ThreadsRead};
use forms_tasks::{ByOriginArgs, ByOriginSeen, OriginTask};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn threads(
    body: &RoomBody,
    cx: &ActContext,
    core: &dyn CoreCalls,
    args: ThreadsArgs,
) -> Result<Answer, Refusal> {
    let rows = page_rows(body, cx, args.rows)?;
    let of_talk = |of: Vec<Id>| -> Result<ThreadsRead, Refusal> {
        let args = ReadThreadsArgs {
            room: args.room,
            of,
            after: args.after,
            rows,
        };
        inner_read(core, &leans_on::TALK_READ_THREADS, &args)
    };
    let mut read = of_talk(Vec::new())?;
    // A private thread's tasks stand at its own place.
    let private: BTreeSet<Place> = read
        .threads
        .iter()
        .filter_map(|links| links.thread.place)
        .collect();
    let also = private.iter().copied().collect();
    let made: ByOriginSeen = inner_read(core, &leans_on::TASKS_BY_ORIGIN, &ByOriginArgs { also })?;
    let stands = |task: &OriginTask| ThreadName {
        root: task.origin,
        place: private
            .iter()
            .copied()
            .find(|place| task.place.is_inside(place)),
    };
    // A task made from a thread names its root. What any other names (a reply, a message, a trunk turn nobody replied
    // to) is asked of `talk`, whose list then holds those threads too.
    let known: BTreeSet<ThreadName> = read.threads.iter().map(|links| links.thread).collect();
    let others: BTreeSet<Id> = made
        .tasks
        .iter()
        .filter(|task| !known.contains(&stands(task)))
        .map(|task| task.origin)
        .collect();
    if !others.is_empty() {
        read = of_talk(others.into_iter().collect())?;
    }
    let named: BTreeMap<Id, ThreadName> = read.of.iter().copied().collect();
    let people = people(core, args.room, &made.tasks)?;
    let mut tasks: BTreeMap<ThreadName, Vec<TaskNow>> = BTreeMap::new();
    for task in &made.tasks {
        let thread = Some(stands(task)).filter(|thread| known.contains(thread));
        // The origin of a task no thread is shown for: the task is in no thread of this reader's.
        let Some(thread) = thread.or_else(|| named.get(&task.origin).copied()) else {
            continue;
        };
        tasks
            .entry(thread)
            .or_default()
            .push(as_it_stands(task, &people));
    }

    let mut answer = Threads {
        threads: Vec::new(),
        not_quiet: 0,
        next: None,
        tasks_unreadable: made.unreadable,
    };
    let mut last = None;
    for links in &read.threads {
        let moments = ThreadMoments {
            root_at: links.root_at.map(|at| at.0),
            last_reply_at: links.last_reply_at.map(|at| at.0),
            converted: links.project.is_some(),
        };
        let own = tasks.get(&links.thread).map_or(&[][..], Vec::as_slice);
        // The rule speaks of seconds and only compares and adds. It is given the vault's milliseconds throughout, so a
        // reply in the very second of its task's end still counts as the later one.
        let live = one_thread(moments, own, cx.at.0, read.fresh_for.saturating_mul(1_000));
        answer.not_quiet += u64::from(live.state != ThreadState::Quiet);
        match links.replies {
            // The page: the threads whose replies `talk` counted.
            Some(replies) => {
                last = Some(links.stands());
                answer.threads.push(ThreadSeen {
                    root: links.thread.root,
                    place: links.thread.place,
                    state: live.state,
                    last_message_at: Moment(live.last_message_at),
                    replies,
                    open_tasks: live.open_tasks as u64,
                    waits: live.waits as u64,
                    project: links.project,
                });
            }
            // The first thread after the page says that the page is not the last.
            None => answer.next = answer.next.or(last),
        }
    }
    Ok(Answer {
        output: encode(&answer),
        ..Answer::default()
    })
}

/// How many threads the page holds: what is asked for, cut to the Setting's value where one is set.
fn page_rows(body: &RoomBody, cx: &ActContext, asked: Option<u32>) -> Result<u32, Refusal> {
    if asked == Some(0) {
        return Err(over_bound(
            "a page of 0 threads: ask for 1 or more, or name no count",
        ));
    }
    // A value that reads as no count of 1 or more is the strictest, as the key declares it.
    let set = body.setting(cx, &keys::THREADS_PAGE_MAX);
    let most = set
        .as_int()
        .map(|most| u32::try_from(most.max(1)).unwrap_or(u32::MAX));
    let unasked = most.unwrap_or(THREADS_FIRST_PAGE);
    Ok(asked.unwrap_or(unasked).min(most.unwrap_or(u32::MAX)))
}

/// One task as the rule is told of it. An open task that a person has waits for that person since it was given.
fn as_it_stands(task: &OriginTask, people: &BTreeSet<Id>) -> TaskNow {
    if !task.open {
        return TaskNow::Ended {
            done_at: task.completed_at.map(|at| at.0),
        };
    }
    let with_a_person = task
        .with
        .filter(|(who, _)| people.contains(who))
        .map(|(_, since)| since);
    TaskNow::Open {
        wait_since: task.wait_since.or(with_a_person).map(|at| at.0),
    }
}

/// The people of the room, by the core's roster read, which says of each member whether it is an agent. It is asked only
/// where a task's reading hangs on it: an open one that somebody has and that waits for nothing else.
fn people(core: &dyn CoreCalls, room: Id, tasks: &[OriginTask]) -> Result<BTreeSet<Id>, Refusal> {
    if !tasks
        .iter()
        .any(|task| task.open && task.with.is_some() && task.wait_since.is_none())
    {
        return Ok(BTreeSet::new());
    }
    let query = ScopeRosterQuery {
        of: room,
        within: Window::ALWAYS,
        labels: false,
    };
    // `None`: no roster of that room is this reader's to read, and it learns of no person there.
    let roster: Option<ScopeRoster> = inner_read(core, &READ_ROSTER, &query)?;
    let members = roster.map(|roster| roster.members).unwrap_or_default();
    Ok(members
        .into_iter()
        .filter(|member| !member.agent)
        .map(|member| member.who)
        .collect())
}

/// Another pack's read, or the core's, at this act's place and inside its caller's own limits. A refusal is passed on as
/// it is: it names the power that is missing, and no state is told of a thread whose tasks could not be read.
pub(super) fn inner_read<A: Serialize, T: DeserializeOwned>(
    core: &dyn CoreCalls,
    verb: &Name,
    args: &A,
) -> Result<T, Refusal> {
    let input = ActInput {
        args: encode(args),
        ..ActInput::default()
    }
    .encode();
    match core.call_verb(verb, &input) {
        // A form grows at its end: what a later build added there is passed over.
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes)
            .map_err(|_| unreadable(&format!("the answer of {verb} does not decode as its form"))),
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::DoneNotAtHand(_) | InnerCall::Held(_) => Err(unreadable(&format!(
            "{verb} gave no answer inside this read"
        ))),
    }
}
