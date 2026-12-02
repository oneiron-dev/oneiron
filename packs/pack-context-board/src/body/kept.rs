//! The kept frame: one `board.frame` row per reader, run, step and part, written in the act that builds the frame.
//! The row names every row a line shows (and the step's turn) as its sources: it is given only to a reader of all
//! of them, and an erase of any of them reaches it. Its key starts with the reader and the run, so the frames of
//! one reader's run are the rows under one prefix.

use super::layout_rows::{self, LayoutRow};
use super::{Call, unreadable};
use crate::forms::{Cut, Dropped, ExpandArgs, Expanded, FoldArgs, Folded, Frame, FrameRef, Part};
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
/// kept as the bytes that were served. After a fold the row keeps the hash of its text, its turn and its token
/// counts, and nothing else: no line, no text, no key of a served row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptFrame {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<RowKey>,
    pub folded: bool,
    /// Every row the build was served for this frame, shown or not (a folded, collapsed or cut section was still
    /// read): with the step's turn, the sources the row names. Keys, no content; a fold drops them.
    pub served: Vec<RowKey>,
    pub frame: Frame,
    /// The reader's layout row as it stood before this build made its waiting edits the layout in force: what a
    /// drop of the frame puts back. `None`: the build applied no edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_before: Option<LayoutRow>,
}

/// A frame's id: the reader, the run, the step and the part. One frame row stands for each part of a step.
pub(crate) fn id_of(reader: Id, run: Id, step: Id, part: Part) -> Id {
    Id::of(PURPOSE_FRAME, &[&reader.to_stored(), &run.to_stored(), &step.to_stored(), &[part as u8]])
}

/// The key prefix of the frames of the reader the call is for; with a run, of that reader's frames of the run.
fn prefix(call: &Call<'_>, run: Option<Id>) -> Vec<u8> {
    [call.cx.for_whom.id.to_stored().as_slice(), run.map(|run| run.to_stored()).as_ref().map_or(&[], |run| run.as_slice())].concat()
}

/// A frame row's key: the reader the call is for, the run, the frame's id. A frame of another reader is at
/// another key: it answers as one that is not here. (A power bound to the rows the caller made is the core's to
/// give; until then the key keeps read, drop, expand and a repeat to one's own frames.)
fn key(call: &Call<'_>, run: Id, frame: Id) -> RowKey {
    RowKey::new(kinds::FRAME, [prefix(call, Some(run)).as_slice(), frame.to_stored().as_slice()].concat())
}

fn gone() -> Refusal {
    Refusal::new(words::FRAME_GONE, "no kept frame of that id is here")
}

pub(crate) fn beyond_fold() -> Refusal {
    Refusal::new(words::BEYOND_FOLD, "the frame's turn was folded: its hash stands, its lines are gone")
}

/// The reader's own kept frame of that run and id at the call's place, as today's view gives it.
pub(crate) fn find(call: &Call<'_>, run: Id, frame: Id) -> Option<(Row, KeptFrame)> {
    let row = call.own_row(&key(call, run, frame))?;
    let kept = row.read_in_form::<KeptFrame>().ok()?;
    Some((row, kept))
}

/// The rows a frame shows: one per line that has an address.
fn shown(frame: &Frame) -> Vec<RowKey> {
    frame.sections.iter().flat_map(|section| &section.lines).filter_map(|line| line.row.clone()).collect::<BTreeSet<_>>().into_iter().collect()
}

/// The batch that puts a frame row at `key`, with its lineage, by Memory's move. Its sources are every row the
/// build was served and the step's turn.
fn put_at(call: &Call<'_>, key: RowKey, kept: &KeptFrame, place: Place) -> Result<Batch, Refusal> {
    let sources: Vec<RowKey> = kept.served.iter().cloned().chain(kept.turn.clone()).collect::<BTreeSet<_>>().into_iter().collect();
    let draft = Draft::in_form(key, kinds::FRAME, place, kept).map_err(|_| unreadable("the frame row"))?;
    call.core.memory().put_table_row(call.view, call.kind(&kinds::FRAME), &call.writer(), draft, &sources)
}

/// The batch that keeps the frame a build made for `run`, at the call's place.
pub(crate) fn put(call: &Call<'_>, run: Id, frame: Id, kept: &KeptFrame) -> Result<Batch, Refusal> {
    put_at(call, key(call, run, frame), kept, call.cx.place)
}

/// `board.frame.read`: the kept frame at the served versions, whole or not at all.
pub(crate) fn read(call: &Call<'_>, asked: FrameRef) -> Result<Frame, Refusal> {
    let (_, kept) = find(call, asked.run, asked.frame).ok_or_else(gone)?;
    if kept.folded {
        return Err(beyond_fold());
    }
    if shown(&kept.frame).iter().any(|source| call.view.get(source).is_none()) {
        return Err(Refusal::new(words::SOURCE_HIDDEN, "a row this frame showed is gone or hidden from today's reader"));
    }
    Ok(kept.frame)
}

/// `board.frame.drop`, the undo of a build: the frame row goes, and the layout edits its build made the layout in
/// force wait again. A frame that is not here is dropped already.
pub(crate) fn drop(call: &Call<'_>, asked: FrameRef) -> Result<(Dropped, Batch), Refusal> {
    let Some((row, kept)) = find(call, asked.run, asked.frame) else { return Ok((Dropped { frame: asked.frame, was_there: false }, Batch::new())) };
    let mut batch = Batch::new().delete(key(call, asked.run, asked.frame));
    if let Some(before) = kept.layout_before {
        batch = batch.and(layout_rows::taken_back(call, asked.frame, before, row.place)?);
    }
    Ok((Dropped { frame: asked.frame, was_there: true }, batch))
}

/// `board.frame.fold`: the kept frames of the named turns keep their hash, their turn and their token counts, and
/// lose their lines, their text and the keys of the rows they were served (`// CHOICE[BOARD-7]`). The caller is
/// the pack that folds the log, and a turn names no reader and no run: the frames of the call's place are read.
pub(crate) fn fold(call: &Call<'_>, asked: FoldArgs) -> Result<(Folded, Batch), Refusal> {
    if asked.turns.len() > FOLD_TURNS_MAX {
        return Err(unreadable("a fold of more than 256 turns"));
    }
    let (mut frames, mut batch) = (0, Batch::new());
    for (key, row) in call.own_rows(&kinds::FRAME, &[]) {
        let Ok(kept) = row.read_in_form::<KeptFrame>() else { continue };
        if kept.folded || !kept.turn.as_ref().is_some_and(|turn| asked.turns.contains(turn)) {
            continue;
        }
        let frame = Frame { sections: Vec::new(), state_text: String::new(), query_text: None, delta: None, cut: Cut::default(), ..kept.frame };
        // The folded row stays at the place its frame was built at, which is the call's place or inside it.
        batch = batch.and(put_at(call, RowKey::new(kinds::FRAME, key), &KeptFrame { turn: kept.turn, folded: true, served: Vec::new(), frame, layout_before: None }, row.place)?);
        frames += 1;
    }
    Ok((Folded { frames }, batch))
}

/// `board.expand`: one line of the reader's last frame of a run.
pub(crate) fn expand(call: &Call<'_>, asked: ExpandArgs) -> Result<Expanded, Refusal> {
    let (row, kept) = find(call, asked.run, asked.frame).ok_or_else(gone)?;
    if kept.folded {
        return Err(beyond_fold());
    }
    if call.own_rows(&kinds::FRAME, &prefix(call, Some(asked.run))).iter().any(|(_, other)| other.stamp.when > row.stamp.when) {
        return Err(Refusal::new(words::STALE_FRAME, "the line is of an older frame than the reader's last"));
    }
    let line = kept.frame.sections.into_iter().flat_map(|section| section.lines).find(|line| line.row.as_ref() == Some(&asked.row));
    let line = line.filter(|_| call.view.get(&asked.row).is_some()).ok_or_else(|| Refusal::new(words::SOURCE_HIDDEN, "the frame shows no such row to today's reader"))?;
    Ok(Expanded { line })
}

/// The turn of the last kept frame, at the call's place, of the reader the call is for.
pub(crate) fn last_turn(call: &Call<'_>) -> Option<RowKey> {
    let (_, last) = call.own_rows(&kinds::FRAME, &prefix(call, None)).into_iter().max_by_key(|(_, row)| row.stamp.when)?;
    last.read_in_form::<KeptFrame>().ok()?.turn
}
