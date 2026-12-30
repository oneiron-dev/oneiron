//! The one reading of a turn. `talk` writes a turn as the core's row of one ([`TurnBody`]) and keeps its own fields in
//! it ([`TurnKept`], of the crate `forms-talk`). Both forms are named here and spelt nowhere in this pack, so a renamed
//! or changed field stops the build; the four bodies that read a turn (`hear`, `claim`, `who`, `offer`) read it here.

use super::id_of_key;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::conversation::{TABLE_TURN, TurnBody};
use core_pack_api::rows::form::decode;
use core_pack_api::rows::store::{Row, RowKey};
use forms_talk::TurnKept;

/// The stamped fields of a turn that this pack reads. Its text is not among them (ROOM-I1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StampedTurn {
    /// The turn's own id, never its conversation's.
    pub id: Id,
    pub room: Id,
    /// The trunk turn whose thread it stands in; `None` on the trunk.
    pub thread: Option<Id>,
    pub author: Id,
    /// The people it addresses, as `talk` resolved them under the room's roster.
    pub addressed_to: Vec<Id>,
}

/// The turn whose row stands at `key`. `None` for a row of another kind, and for a turn that keeps no fields in the
/// form of a posted one (an imported session's turn keeps its source's own words about it, and addresses nobody).
pub fn stamped_turn(key: &RowKey, row: &Row) -> Option<StampedTurn> {
    stamped_turn_heard(key, row).map(|(turn, ..)| turn)
}

pub(crate) fn stamped_turn_heard(
    key: &RowKey,
    row: &Row,
) -> Option<(StampedTurn, forms_talk::End, Vec<Id>)> {
    if row.kind != TABLE_TURN {
        return None;
    }
    let body: TurnBody = row.read_in_form().ok()?;
    let kept: TurnKept = decode(&body.kept).ok()?;
    let turn = StampedTurn {
        id: id_of_key(key)?,
        room: kept.room,
        thread: body.thread.map(|trunk| trunk.0),
        author: body.author,
        addressed_to: kept.addressed_to,
    };
    Some((turn, kept.end, kept.thread_participants))
}
