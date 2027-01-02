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
            facet_id: wake.facet_id,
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
    for (key, row) in view.scan(&outside::NOTES_EDIT_DELIVERY, &args.agent.to_stored()) {
        if let Some(shown) = super::wake::note_edit_wake(cx, core, &key, &row, args.agent) {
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
