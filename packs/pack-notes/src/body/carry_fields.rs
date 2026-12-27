//! What a note's own author is told beside its words, so that the note can be carried to another place as it is: its
//! own overrides apart from what its kind gives, the values in force, and the rows that decide who else reads it.
//! No other reader's view holds any of it. The values are the pack's one resolver's (`Act::defaults_of`).

use super::Act;
use super::note::{Note, note_key};
use crate::forms::CarryFields;
use crate::kinds;
use crate::note_kinds::Level;
use core_pack_api::rows::store::RowKey;

/// The fields for the reader of this act; `None` for every reader but the note's author.
pub(super) fn for_author(act: &Act, note: &Note) -> Option<CarryFields> {
    if note.row.stamp.who != act.cx.actor.id {
        return None;
    }
    let mut in_force = act.defaults_of(note);
    // Born for its writer alone, it is a row only its holders read, whatever its kind gives since.
    if note.row.kind == kinds::PRIVATE_NOTE {
        in_force.level = Level::WriterOnly;
    }
    let (written_from, not_shown) = sources(act, note);
    Some(CarryFields {
        overrides: note.overrides().into(),
        kind_defaults: act.kind_defaults_of(note),
        in_force,
        written_from,
        not_shown: not_shown.try_into().unwrap_or(u32::MAX),
        sealed: act.sealed(note.id),
    })
}

/// The rows the note was written from that this act is shown, and how many more there are. Memory names no source of
/// an archived row: there every source is counted, so that a note with sources never reads as a note with none.
fn sources(act: &Act, note: &Note) -> (Vec<RowKey>, usize) {
    let key = note_key(note.id);
    if let Some(sources) = act.core.memory().sources_of(act.view, &key) {
        return (sources.shown, sources.not_shown);
    }
    let counted = act.core.memory().sources_seen(act.view, &key);
    let all = counted.map_or(0, |seen| seen.shown + seen.withheld + seen.gone);
    (Vec::new(), all)
}
