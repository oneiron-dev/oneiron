//! The kept frame: one `board.frame` row per reader, run, step and part, written in the act that builds the frame.
//! The row names every row a line shows (and the step's turn) as its sources: it is given only to a reader of all
//! of them, and an erase of any of them reaches it. Its key starts with the reader and the run, so the frames of
//! one reader's run are the rows under one prefix, and ends with its turn, so a fold decodes only the frames of the
//! turns it names. A frame built in a dispatch child names that child last: the run in a key is the caller's own
//! word, and two children of one agent may name one run.

use super::layout_rows::{self, LayoutRow};
use super::{Call, assembly, explain, unreadable};
use crate::forms::{
    Cut, Dropped, ExpandArgs, Expanded, Explain, FoldArgs, Folded, Frame, FrameAnswer, FrameLine,
    FrameMore, FrameReadCall, FrameRef, Part,
};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KEY_PART, Row, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The most turns one fold names: a ceiling in code.
pub const FOLD_TURNS_MAX: usize = 256;

/// The bytes of a stored id.
const STORED_ID: usize = 33;

const PURPOSE_FRAME: Purpose = Purpose::new("board.frame");
const PURPOSE_TURN: Purpose = Purpose::new("board.frame.turn");

/// The stored form of a `board.frame` row. Until a row can be read at a named earlier version, the lines are
/// kept as the bytes that were served. After a fold the row keeps the hash of its text, its turn and its token
/// counts, and nothing else: no line, no text, no key of a served row. (A put again of a row replaces its sources:
/// the fold's put names every row the build was served and the turn, since the hash and the token counts it keeps
/// are made from their words; so Memory's lineage row of a folded frame still names them, and an erase of any of
/// them still takes it.)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptFrame<F = Frame> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<RowKey>,
    pub folded: bool,
    /// Every row the build was served for this frame, shown or not (a folded, collapsed or cut section was still
    /// read): with the step's turn, the sources the row names. Keys, no content; a fold drops them from the row and
    /// still names them as the folded row's sources ([`sources`]).
    pub served: Vec<RowKey>,
    pub frame: F,
    /// The reader's layout row as it stood before this build made its waiting edits the layout in force: what a
    /// drop of the frame puts back. `None`: the build applied no edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_before: Option<LayoutRow>,
}

/// [`KeptFrame`] as its row holds it: with what was said of the view it was drawn from, the record of why it is as it
/// is above all. A frame kept before views has none, and neither has a folded one.
#[derive(Serialize, Deserialize)]
struct Stored<F = Frame, V = FrameMore> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    turn: Option<RowKey>,
    folded: bool,
    served: Vec<RowKey>,
    frame: F,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout_before: Option<LayoutRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    view: Option<V>,
}

/// A frame row as it reads: the frame, and what was said of its view.
fn stored(row: &Row) -> Option<(KeptFrame, Option<FrameMore>)> {
    let Stored { turn, folded, served, frame, layout_before, view }: Stored = row.read_in_form().ok()?;
    Some((KeptFrame { turn, folded, served, frame, layout_before }, view))
}

impl KeptFrame {
    /// The row a fold leaves: the frame's id, the hash of its text, its turn and its token counts.
    fn folded(self) -> KeptFrame {
        let frame = Frame { sections: Vec::new(), state_text: String::new(), query_text: None, delta: None, cut: Cut::default(), ..self.frame };
        KeptFrame { turn: self.turn, folded: true, served: Vec::new(), frame, layout_before: None }
    }
}

/// A frame's id: the reader, the run, the step and the part, and the dispatch child the build is made in. One frame
/// row stands for each part of a step; a child is never answered with a frame of its parent or of another child, nor a
/// facet with one of its person or of another facet (`facet`: its `cache_key_material`).
pub(crate) fn id_of(call: &Call<'_>, run: Id, step: Id, part: Part, facet: Option<&[u8; 32]>) -> Id {
    let own = [call.cx.for_whom.id, run, step].map(|id| id.to_stored());
    let child = call.child_run().map(|child| child.to_stored());
    let part = [part as u8];
    let mut parts: Vec<&[u8]> = own.iter().map(|id| id.as_slice()).collect();
    parts.push(&part);
    parts.extend(child.as_ref().map(|child| child.as_slice()));
    // A child's id has 33 bytes and this has 32, so neither is ever read as the other.
    parts.extend(facet.map(|facet| facet.as_slice()));
    Id::of(PURPOSE_FRAME, &parts)
}

/// The key prefix of one reader's frames; with a run, of that reader's frames of the run.
fn prefix_of(reader: Id, run: Option<Id>) -> Vec<u8> {
    [reader.to_stored().as_slice(), run.map(|run| run.to_stored()).as_ref().map_or(&[], |run| run.as_slice())].concat()
}

/// [`prefix_of`] the reader the call is for.
fn prefix(call: &Call<'_>, run: Option<Id>) -> Vec<u8> {
    prefix_of(call.cx.for_whom.id, run)
}

/// The last part of a frame row's key: the fingerprint of the step's turn; nothing for a step without one.
fn turn_part(turn: Option<&RowKey>) -> Vec<u8> {
    turn.map_or_else(Vec::new, |turn| Id::of(PURPOSE_TURN, &[turn.table.as_str().as_bytes(), &turn.key]).to_stored().to_vec())
}

/// The key of a frame row up to its frame's id: the reader the call is for, the run, the frame's id. At most one
/// row stands under it. A frame of another reader is at another key: it answers as one that is not here. (A power
/// bound to the rows the caller made is the core's to give; until then the key keeps read, drop, expand and a
/// repeat to one's own frames.)
fn key_to_frame(call: &Call<'_>, run: Id, frame: Id) -> Vec<u8> {
    [prefix(call, Some(run)).as_slice(), frame.to_stored().as_slice()].concat()
}

/// A frame row's key: [`key_to_frame`], then [`turn_part`]; for a frame built in a dispatch child, then `/` and
/// that child.
fn key(call: &Call<'_>, run: Id, frame: Id, turn: Option<&RowKey>) -> RowKey {
    let mut key = [key_to_frame(call, run, frame), turn_part(turn)].concat();
    if let Some(child) = call.child_run() {
        key.push(KEY_PART);
        key.extend_from_slice(&child.to_stored());
    }
    RowKey::new(kinds::FRAME, key)
}

/// The turn part of a frame row's key, and the dispatch child its frame was built in. The reader, the run and the
/// frame's id stand before them, and [`KEY_PART`] begins no stored id.
fn turn_and_child(key: &[u8]) -> (&[u8], Option<Id>) {
    let after = key.get(3 * STORED_ID..).unwrap_or_default();
    let turn = if after.first() == Some(&KEY_PART) { 0 } else { STORED_ID.min(after.len()) };
    let (turn, tail) = after.split_at(turn);
    (turn, tail.strip_prefix(&[KEY_PART]).and_then(Id::from_stored))
}

pub(crate) fn gone() -> Refusal {
    Refusal::new(words::FRAME_GONE, "no kept frame of that id is here")
}

pub(crate) fn beyond_fold() -> Refusal {
    Refusal::new(words::BEYOND_FOLD, "the frame's turn was folded: its hash stands, its lines are gone")
}

/// The reader's own kept frame of that run and id at the call's place, as today's view gives it. An act of a
/// dispatch child finds the frames of that child alone.
pub(crate) fn find(call: &Call<'_>, run: Id, frame: Id) -> Option<(KeptFrame, Option<FrameMore>)> {
    found(call, run, frame).map(|found| (found.kept, found.view))
}

/// A frame row found: its whole key, the row, and what it holds.
struct Found {
    key: Vec<u8>,
    row: Row,
    kept: KeptFrame,
    view: Option<FrameMore>,
}

/// [`find`], with the frame row's whole key.
fn found(call: &Call<'_>, run: Id, frame: Id) -> Option<Found> {
    let own = call.child_run();
    let rows = call.own_rows(&kinds::FRAME, &key_to_frame(call, run, frame));
    let (key, row) = rows
        .into_iter()
        .find(|(key, _)| own.is_none() || turn_and_child(key).1 == own)?;
    let (kept, view) = stored(&row)?;
    Some(Found { key, row, kept, view })
}

/// The rows a frame shows: one per line that has an address.
fn shown(frame: &Frame) -> Vec<RowKey> {
    frame.sections.iter().flat_map(|section| &section.lines).filter_map(|line| line.row.clone()).collect::<BTreeSet<_>>().into_iter().collect()
}

/// The rows a frame row is written from: every row its build was served and the step's turn. Taken from the frame
/// as built: the folded row holds no served key and is still written from them.
fn sources<F>(built: &KeptFrame<F>) -> Vec<RowKey> {
    built.served.iter().cloned().chain(built.turn.clone()).collect::<BTreeSet<_>>().into_iter().collect()
}

/// The batch that puts the frame row `kept` at `key`, written from `sources`, with its lineage, by Memory's move.
/// A put again replaces the row's sources: every put names all of them.
fn put_at(
    call: &Call<'_>,
    key: RowKey,
    kept: KeptFrame<impl Serialize>,
    view: Option<&FrameMore>,
    sources: &[RowKey],
    place: Place,
) -> Result<Batch, Refusal> {
    let KeptFrame { turn, folded, served, frame, layout_before } = kept;
    let stored = Stored { turn, folded, served, frame, layout_before, view };
    let draft = Draft::in_form(key, kinds::FRAME, place, &stored)
        .map_err(|_| unreadable("the frame row"))?;
    call.core.memory().put_table_row(call.view, call.kind(&kinds::FRAME), &call.writer(), draft, sources)
}

/// The batch that keeps the frame a build made for `run`, at the call's place.
pub(crate) fn put(call: &Call<'_>, run: Id, frame: Id, kept: KeptFrame<&Frame>, view: &FrameMore) -> Result<Batch, Refusal> {
    let (key, sources) = (key(call, run, frame, kept.turn.as_ref()), sources(&kept));
    put_at(call, key, kept, Some(view), &sources, call.cx.place)
}

/// The frame as a build, a peek and a read answer it to who asks nothing of its view: with the prefix, which `more`
/// holds apart, at the head of the state.
pub(crate) fn plain(mut frame: Frame, more: &FrameMore) -> Frame {
    if !more.prefix_text.is_empty() {
        frame.state_text = format!("{}\n{}", more.prefix_text, frame.state_text);
    }
    frame
}

/// `board.frame.read`: the kept frame at the served versions, whole or not at all; asked why, with the record made
/// with it, to a reader of every row the frame was made from, shown or not.
pub(crate) fn read(call: &Call<'_>, asked: FrameReadCall) -> Result<FrameAnswer, Refusal> {
    let (asked, why) = (asked.plain, asked.explain);
    if let Some(Explain::Step(step)) = why {
        return explain::of_step(call, asked.run, step);
    }
    let (kept, view) = find(call, asked.run, asked.frame).ok_or_else(gone)?;
    if kept.folded {
        return Err(beyond_fold());
    }
    let made_from = if why.is_some() { kept.served } else { shown(&kept.frame) };
    if made_from.iter().any(|source| call.view.get(source).is_none()) {
        return Err(Refusal::new(words::SOURCE_HIDDEN, "a row this frame showed is gone or hidden from today's reader"));
    }
    let view = view.unwrap_or_default();
    Ok(match why {
        None => FrameAnswer { plain: plain(kept.frame, &view), view: None },
        Some(_) => FrameAnswer { plain: kept.frame, view: Some(view) },
    })
}

/// `board.frame.drop`, the undo of a build: the frame row goes, and the layout edits its build made the layout in
/// force wait again. A frame that is not here is dropped already; a folded frame is the step's record and is not
/// dropped (its build is not made again).
pub(crate) fn drop(call: &Call<'_>, asked: FrameRef) -> Result<(Dropped, Batch), Refusal> {
    let Some(Found { key, row, kept, .. }) = found(call, asked.run, asked.frame) else {
        return Ok((Dropped { frame: asked.frame, was_there: false }, Batch::new()));
    };
    if kept.folded {
        return Err(beyond_fold());
    }
    let (_, child) = turn_and_child(&key);
    let mut batch = Batch::new().delete(RowKey::new(kinds::FRAME, key.clone()));
    if let Some(before) = kept.layout_before {
        let taken_back = layout_rows::taken_back(call, asked.frame, before, row.place, child)?;
        batch = batch.and(taken_back);
    }
    Ok((Dropped { frame: asked.frame, was_there: true }, batch))
}

/// `board.frame.fold`: the kept frames of the named turns keep their hash, their turn and their token counts, and
/// lose their lines, their text and the keys of the rows they were served (`// CHOICE[BOARD-7]`). The caller is
/// the pack that folds the log: it names the reader and the run, whose frames are the rows under one prefix, and
/// only the frames whose key names one of the turns are decoded.
pub(crate) fn fold(call: &Call<'_>, asked: FoldArgs) -> Result<(Folded, Batch), Refusal> {
    if asked.turns.len() > FOLD_TURNS_MAX {
        return Err(unreadable("a fold of more than 256 turns"));
    }
    let named: BTreeSet<Vec<u8>> = asked.turns.iter().map(|turn| turn_part(Some(turn))).collect();
    let of_run = prefix_of(asked.reader.unwrap_or(call.cx.for_whom.id), Some(asked.run));
    let (mut frames, mut batch) = (0, Batch::new());
    for (key, row) in call.own_rows(&kinds::FRAME, &of_run) {
        if !named.contains(turn_and_child(&key).0) {
            continue;
        }
        let Some((kept, _)) = stored(&row) else { continue };
        if kept.folded {
            continue;
        }
        // The folded row stays at the place its frame was built at, which is the call's place or inside it, and is
        // written from the rows the frame was: its hash and token counts are made from their words.
        let written_from = sources(&kept);
        batch = batch.and(put_at(
            call,
            RowKey::new(kinds::FRAME, key),
            kept.folded(),
            None,
            &written_from,
            row.place,
        )?);
        frames += 1;
    }
    Ok((Folded { frames }, batch))
}

/// `board.expand`: one line of the reader's last frame of a run; of a dispatch child's, that child's last frame. A pin
/// whose line has a part of its row's words is opened with all of them, as they are now.
pub(crate) fn expand(call: &Call<'_>, asked: ExpandArgs) -> Result<Expanded, Refusal> {
    let Found { key, row, kept, .. } = found(call, asked.run, asked.frame).ok_or_else(gone)?;
    if kept.folded {
        return Err(beyond_fold());
    }
    let (_, child) = turn_and_child(&key);
    let of_run = call.own_rows(&kinds::FRAME, &prefix(call, Some(asked.run)));
    if of_run.iter().any(|(key, other)| {
        turn_and_child(key).1 == child && other.stamp.when > row.stamp.when
    }) {
        return Err(Refusal::new(words::STALE_FRAME, "the line is of an older frame than the reader's last"));
    }
    let lines = kept.frame.sections.into_iter().flat_map(|section| section.lines);
    let mut of_row = lines.filter(|line| line.row.as_ref() == Some(&asked.row));
    let first = of_row.next();
    let expandable = |line: &FrameLine| line.pinned && line.verbs.contains(&verbs::EXPAND);
    let part = first.as_ref().is_some_and(expandable) || of_row.any(|line| expandable(&line));
    let line = if part { assembly::whole_pin(call, &asked.row).or(first) } else { first };
    let line = line.filter(|_| call.view.get(&asked.row).is_some()).ok_or_else(|| Refusal::new(words::SOURCE_HIDDEN, "the frame shows no such row to today's reader"))?;
    Ok(Expanded { line })
}

/// The turn of the last kept frame, at the call's place, of the reader the call is for: in a dispatch child, of
/// that child's frames; elsewhere, of the frames of no child.
pub(crate) fn last_turn(call: &Call<'_>) -> Option<RowKey> {
    let own = call.child_run();
    let (_, last) = call
        .own_rows(&kinds::FRAME, &prefix(call, None))
        .into_iter()
        .filter(|(key, _)| turn_and_child(key).1 == own)
        .max_by_key(|(_, row)| row.stamp.when)?;
    stored(&last)?.0.turn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folded_frame_keeps_its_id_its_hash_its_turn_and_its_token_counts_and_nothing_else() {
        let id = Id::of(PURPOSE_FRAME, &[b"a frame"]);
        let row = |name: &str| RowKey::new(kinds::PIN, name.as_bytes().to_vec());
        let cut = Cut { collapsed: vec!["worlds".into()], ..Cut::default() };
        let frame = Frame { frame: Some(id), none: false, sections: Vec::new(), state_text: "served words".into(), query_text: Some("a question".into()), text_hash: id, delta: None, budget_tokens: 1200, rendered_tokens: 7, cut };
        let folded = KeptFrame { turn: Some(row("turn")), folded: false, served: vec![row("served")], frame: frame.clone(), layout_before: None }.folded();
        let kept_of_the_frame = Frame { state_text: String::new(), query_text: None, cut: Cut::default(), ..frame };
        assert_eq!(folded, KeptFrame { turn: Some(row("turn")), folded: true, served: Vec::new(), frame: kept_of_the_frame, layout_before: None });
    }

    #[test]
    fn a_frame_rows_key_gives_back_its_turn_and_the_child_it_was_built_in() {
        let id = |name: &str| Id::of(PURPOSE_FRAME, &[name.as_bytes()]);
        let to_frame = ["reader", "run", "frame"].map(|part| id(part).to_stored()).concat();
        let turn = turn_part(Some(&RowKey::new(kinds::PIN, b"a turn".to_vec())));
        let tail = [&[KEY_PART][..], &id("child").to_stored()].concat();
        for (turn, child) in [
            (&[][..], None),
            (&turn[..], None),
            (&[][..], Some(id("child"))),
            (&turn[..], Some(id("child"))),
        ] {
            let tail = child.map_or(&[][..], |_| &tail[..]);
            let key = [&to_frame[..], turn, tail].concat();
            assert_eq!(turn_and_child(&key), (turn, child));
        }
    }
}
