//! The kept frame: one `board.frame` row per reader, run and step, written in the act that builds the frame. The
//! row names every row a line shows (and the step's turn) as its sources: it is given only to a reader of all of
//! them, and an erase of any of them reaches it.

use super::{Call, unreadable};
use crate::forms::{Dropped, ExpandArgs, Expanded, FoldArgs, Folded, Frame, FrameRef, Part};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The most turns one fold names: a ceiling in code.
pub const FOLD_TURNS_MAX: usize = 256;

const PURPOSE_FRAME: Purpose = Purpose::new("board.frame");

/// The stored form of a `board.frame` row. Until a row can be read at a named earlier version, the lines are
/// kept as the bytes that were served; after a fold the hash alone stays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptFrame {
    pub run: Id,
    pub step: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<RowKey>,
    pub reader: Id,
    pub part: Part,
    pub folded: bool,
    /// Every row the build was served for this frame, shown or not (a folded, collapsed or cut section was still
    /// read): with the step's turn, the sources the row names. Keys, no content; they stay through a fold so
    /// that the row keeps its reader rule and still goes with an erase of any of them.
    pub served: Vec<RowKey>,
    pub frame: Frame,
}

/// A frame's id: the reader, the run and the step. One frame row stands for each step of a reader's run.
pub(crate) fn id_of(reader: Id, run: Id, step: Id) -> Id {
    Id::of(PURPOSE_FRAME, &[&reader.to_stored(), &run.to_stored(), &step.to_stored()])
}

fn key(frame: Id) -> RowKey {
    RowKey::by_id(kinds::FRAME, frame)
}

fn gone() -> Refusal {
    Refusal::new(words::FRAME_GONE, "no kept frame of that id is here")
}

/// The kept frame of that id at the call's place, as today's view gives it.
pub(crate) fn find(call: &Call<'_>, frame: Id) -> Option<(Row, KeptFrame)> {
    let row = call.own_row(&key(frame))?;
    let kept = row.read_in_form::<KeptFrame>().ok()?;
    Some((row, kept))
}

/// The kept frame of that id when it is the reader's OWN (the one the call is for): a frame of another reader
/// answers as one that is not here. A power bound to the rows the caller made is the core's to give; until then
/// the reader, the run and the step are in the frame's id, and this cut keeps the three verbs to one's own frames.
fn own(call: &Call<'_>, frame: Id) -> Option<(Row, KeptFrame)> {
    find(call, frame).filter(|(_, kept)| kept.reader == call.cx.for_whom.id)
}

/// Every kept frame at the call's place that today's view gives.
fn frames_here(call: &Call<'_>) -> Vec<(Row, KeptFrame)> {
    call.own_rows(&kinds::FRAME, &[]).into_iter().filter_map(|(_, row)| row.read_in_form::<KeptFrame>().ok().map(|kept| (row, kept))).collect()
}

/// The rows a frame shows: one per line that has an address.
fn shown(frame: &Frame) -> Vec<RowKey> {
    frame.sections.iter().flat_map(|section| &section.lines).filter_map(|line| line.row.clone()).collect::<BTreeSet<_>>().into_iter().collect()
}

/// The batch that keeps the frame: the row and its lineage, by Memory's move. Its sources are every row the build
/// was served and the step's turn.
pub(crate) fn put(call: &Call<'_>, kept: &KeptFrame, place: Place) -> Result<Batch, Refusal> {
    let id = kept.frame.frame.unwrap_or_else(|| id_of(kept.reader, kept.run, kept.step));
    let sources: Vec<RowKey> = kept.served.iter().cloned().chain(kept.turn.clone()).collect::<BTreeSet<_>>().into_iter().collect();
    let draft = Draft::in_form(key(id), kinds::FRAME, place, kept).map_err(|_| unreadable("the frame row"))?;
    call.core.memory().put_table_row(call.view, call.kind(&kinds::FRAME), &call.writer(), draft, &sources)
}

/// `board.frame.read`: the kept frame at the served versions, whole or not at all.
pub(crate) fn read(call: &Call<'_>, asked: FrameRef) -> Result<Frame, Refusal> {
    let (_, kept) = own(call, asked.frame).ok_or_else(gone)?;
    if kept.folded {
        return Err(Refusal::new(words::BEYOND_FOLD, "the frame's turn was folded: its hash stands, its lines are gone"));
    }
    if shown(&kept.frame).iter().any(|source| call.view.get(source).is_none()) {
        return Err(Refusal::new(words::SOURCE_HIDDEN, "a row this frame showed is gone or hidden from today's reader"));
    }
    Ok(kept.frame)
}

/// `board.frame.drop`: the frame row goes; a frame that is not here is dropped already.
pub(crate) fn drop(call: &Call<'_>, asked: FrameRef) -> (Dropped, Batch) {
    let was_there = own(call, asked.frame).is_some();
    let batch = if was_there { Batch::new().delete(key(asked.frame)) } else { Batch::new() };
    (Dropped { frame: asked.frame, was_there }, batch)
}

/// `board.frame.fold`: the kept frames of the named turns keep their hash and lose their lines and keys.
pub(crate) fn fold(call: &Call<'_>, asked: FoldArgs) -> Result<(Folded, Batch), Refusal> {
    if asked.turns.len() > FOLD_TURNS_MAX {
        return Err(unreadable("a fold of more than 256 turns"));
    }
    let (mut frames, mut batch) = (0, Batch::new());
    for (row, kept) in frames_here(call) {
        if kept.folded || !kept.turn.as_ref().is_some_and(|turn| asked.turns.contains(turn)) {
            continue;
        }
        let frame = Frame { sections: Vec::new(), state_text: String::new(), query_text: None, delta: None, ..kept.frame };
        // The folded row stays at the place its frame was built at, which is the call's place or inside it.
        batch = batch.and(put(call, &KeptFrame { folded: true, frame, ..kept }, row.place)?);
        frames += 1;
    }
    Ok((Folded { frames }, batch))
}

/// `board.expand`: one line of the reader's last frame of a run.
pub(crate) fn expand(call: &Call<'_>, asked: ExpandArgs) -> Result<Expanded, Refusal> {
    let (row, kept) = own(call, asked.frame).ok_or_else(gone)?;
    if kept.folded {
        return Err(Refusal::new(words::BEYOND_FOLD, "the frame's turn was folded: its hash stands, its lines are gone"));
    }
    let newer = |(other, frame): &(Row, KeptFrame)| frame.reader == kept.reader && frame.run == kept.run && other.stamp.when > row.stamp.when;
    if frames_here(call).iter().any(newer) {
        return Err(Refusal::new(words::STALE_FRAME, "the line is of an older frame than the reader's last"));
    }
    let line = kept.frame.sections.into_iter().flat_map(|section| section.lines).find(|line| line.row.as_ref() == Some(&asked.row));
    let line = line.filter(|_| call.view.get(&asked.row).is_some()).ok_or_else(|| Refusal::new(words::SOURCE_HIDDEN, "the frame shows no such row to today's reader"))?;
    Ok(Expanded { line })
}

/// The turn of the reader's last kept frame at the call's place.
pub(crate) fn last_turn_of(call: &Call<'_>, reader: Id) -> Option<RowKey> {
    frames_here(call).into_iter().filter(|(_, kept)| kept.reader == reader).max_by_key(|(row, _)| row.stamp.when).and_then(|(_, kept)| kept.turn)
}
