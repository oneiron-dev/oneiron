//! `dispatch.inbox`: the ONE read of what waits for an agent, over the wakes that `dispatch.wake` keeps in
//! `dispatch.cursor`. It gives them from a cursor on, the oldest first, each with its cause and its class, and keeps
//! nothing: whoever reads holds the cursor. A wake is shown only to a reader who may read what it stands on
//! (`ReaderRule::ReadersOfSources`), also to one who may read the inbox.

use super::wake::{UNREADABLE_ROW, WAKE_ROW, WAKES_BY_AGENT, message_class_from_u8, wake_of};
use super::{decode_exact, encode};
use crate::forms::{InboxArgs, InboxMark, InboxShown, WakeShown};
use crate::{kinds, outside, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Row, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls};

/// How many wakes a page holds at the most.
const PAGE: u32 = 100;

/// The number of the projection of `loop.steps` that shows no step and only counts them.
const COUNT_ONLY: u32 = 1;

pub(crate) fn run_inbox(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args_bytes: &[u8],
) -> Result<Answer, Refusal> {
    let args: InboxArgs = decode_exact(args_bytes, "the arguments of dispatch.inbox")?;
    may_read(cx, core, args.agent)?;
    let mut recorded = Vec::new();
    for (key, row) in page_rows(view, args.agent) {
        if !key.ends_with(WAKE_ROW) || !row.place.is_inside(&cx.place) {
            continue;
        }
        let wake = wake_of(&row)?;
        if wake.agent != args.agent {
            continue;
        }
        let shown = WakeShown {
            wake: wake.wake,
            cause: wake.cause,
            class: message_class_from_u8(wake.class)?,
            from: wake.from,
            at: wake.woken_at,
            place: wake.place,
            job: wake.job,
        };
        recorded.push((row.stamp.machine, shown));
    }
    // The delivery table is keyed by recipient, so a page need not scan
    // anyone else's feedback. Use the same clock and cursor as cursor wakes.
    for (key, row) in view.scan(&outside::REVIEW_DELIVERY, &args.agent.to_stored()) {
        if let Some(shown) = super::wake::review_wake(cx, core, &key, &row, args.agent) {
            recorded.push((row.stamp.machine, shown));
        }
    }
    let size = args.size.unwrap_or(PAGE).clamp(1, PAGE);
    Ok(Answer {
        output: encode(&page(recorded, args.cursor, size as usize)),
        ..Answer::default()
    })
}

/// The rows a page of `agent`'s inbox is made of, in key order: where the view keeps [`WAKES_BY_AGENT`], those it files
/// under the agent and under [`UNREADABLE_ROW`], so that a page costs the agent's own wakes and not the place's whole
/// history (row the-inbox-page-reads-one-agents-wakes-by-an-index). Elsewhere every row of `dispatch.cursor`, as
/// before. Every wake of the agent's is among them either way, and the same filters make the page of them.
fn page_rows(view: &dyn View, agent: Id) -> Vec<(Vec<u8>, Row)> {
    let filed = |key: &[u8]| view.indexed(&WAKES_BY_AGENT, key);
    match (filed(&agent.to_stored()), filed(UNREADABLE_ROW)) {
        (Some(mut rows), Some(unreadable)) => {
            rows.extend(unreadable);
            rows.sort_by(|(a, _), (b, _)| a.cmp(b));
            rows
        }
        _ => view.scan(&kinds::CURSOR, b""),
    }
}

/// The agent's own key reads its own inbox. Anybody else reads it by the power that reads that agent's runs today,
/// `loop.steps` at this place: a read of no step is asked for as the caller's own, never under this pack's Grant.
/// Where no installed pack has that read, nobody else reads the inbox either.
pub(super) fn may_read(cx: &ActContext, core: &dyn CoreCalls, agent: Id) -> Result<(), Refusal> {
    if cx.actor.person_id() == Some(agent) {
        return Ok(());
    }
    let asked = (agent, 0_u64, Some(1_u32), COUNT_ONLY);
    let frame = ActInput {
        args: encode(&asked),
        ..ActInput::default()
    };
    let steps = &outside::LOOP_STEPS;
    match core.read_as_viewer(steps, &frame.encode()) {
        Ok(_) => Ok(()),
        Err(refused) => Err(Refusal::new(
            words::NOT_ALLOWED,
            format!(
                "an inbox is read with its agent's own key, or by {steps} at this place: {}",
                refused.word
            ),
        )),
    }
}

/// Of the wakes `recorded`, each with the machine that recorded it, the page past `cursor`: at most `size`, the oldest
/// first and those of one moment by their ids, and the cursor past them.
fn page(mut recorded: Vec<(Id, WakeShown)>, mut cursor: Vec<InboxMark>, size: usize) -> InboxShown {
    recorded.retain(|(machine, wake)| {
        let mark = cursor.iter().find(|mark| mark.machine == *machine);
        mark.is_none_or(|mark| {
            wake.at > mark.at || (wake.at == mark.at && !mark.given.contains(&wake.wake))
        })
    });
    recorded.sort_by_key(|(_, wake)| (wake.at, wake.wake));
    recorded.truncate(size);
    for (machine, wake) in &recorded {
        let given = vec![wake.wake];
        match cursor.iter_mut().find(|mark| mark.machine == *machine) {
            Some(mark) if mark.at == wake.at => mark.given.extend(given),
            Some(mark) => (mark.at, mark.given) = (wake.at, given),
            None => cursor.push(InboxMark {
                machine: *machine,
                at: wake.at,
                given,
            }),
        }
    }
    let wakes = recorded.into_iter().map(|(_, wake)| wake).collect();
    InboxShown { wakes, cursor }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{Cause, MessageClass};
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::RowKey;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    fn id(what: &str, n: usize) -> Id {
        let purpose = Purpose::new("dispatch.tests.inbox");
        Id::of(purpose, &[what.as_bytes(), &n.to_le_bytes()])
    }

    fn wake(n: usize, at: u64) -> WakeShown {
        let kind = outside::TASKS_FACT;
        WakeShown {
            wake: id("wake", n),
            cause: Cause {
                row: RowKey::new(kind.clone(), Vec::new()),
                kind,
            },
            class: MessageClass::FollowUp,
            from: None,
            at: Moment(at),
            place: Place::whole_world(id("world", 0)),
            job: None,
        }
    }

    proptest! {
        /// A cursor is as good as a memory of every wake it was given. The wakes of three machines arrive, each
        /// machine's in the order of its own clock and all of them in any order, some of one moment. They are read on
        /// small pages, at any time between two of them and in the end until none waits.
        #[test]
        fn reading_on_by_the_cursor_gives_the_oldest_of_what_was_not_given_yet(
            arrivals in prop::collection::vec((0..3_usize, 0..3_u64, 0..3_usize), 1..24),
            size in 1..4_usize,
        ) {
            let (mut clocks, mut recorded) = ([0; 3], Vec::new());
            let (mut cursor, mut given) = (Vec::new(), BTreeSet::new());
            let last = arrivals.len() - 1;
            for (n, (machine, later, pages)) in arrivals.into_iter().enumerate() {
                clocks[machine] += later;
                recorded.push((id("machine", machine), wake(n, clocks[machine])));
                let pages = if n == last { recorded.len() } else { pages };
                for _ in 0..pages {
                    let read = page(recorded.clone(), cursor, size);
                    let told = |wake: &WakeShown| (wake.at, wake.wake);
                    let all = recorded.iter().map(|(_, wake)| told(wake));
                    let mut waits: Vec<_> = all.filter(|(_, wake)| !given.contains(wake)).collect();
                    waits.sort();
                    waits.truncate(size);
                    let read_now: Vec<_> = read.wakes.iter().map(told).collect();
                    prop_assert_eq!(&read_now, &waits);
                    given.extend(read_now.iter().map(|(_, wake)| *wake));
                    cursor = read.cursor;
                }
            }
            prop_assert_eq!(given.len(), recorded.len());
        }
    }
}
