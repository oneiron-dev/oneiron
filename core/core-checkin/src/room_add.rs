// PORTED FROM crates/oneiron/src/check_in/room_add.rs @ fc850abbb26
//! An add of someone else to a room or to one of its threads (ARCH-0082 `#agent-room-add`,
//! `#closed-room`): what Check-in must know of it beyond its class, `member_add`. The room, its
//! roster and its owners are a pack's rows; the Gate hands the facts in as values. Two rules are
//! kept. An agent's add that shows the newcomer the earlier history widens what the people in that
//! history shared, so it asks them ([`room_add_reaches`]). Any add to a closed room asks the room's
//! owners, whoever adds, unless a person who owns the room adds ([`closed_room_ask`]). Everything
//! else about the add (the adder's power, the mode of its role, the model's "unsure", the spend of
//! the answer by the exact add) is the one decision and the one ask, with nothing of its own here.

use crate::act::{ActClassDecl, effects};
use crate::decide::{AskPlan, AskTo, always_ask};
use core_base::register::Name;
use core_people::{PersonId, PersonKind};
use std::collections::BTreeSet;

/// The facts of one add, as the Gate read them from the pack's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomAdd<'a> {
    pub adder: PersonId,
    pub adder_kind: PersonKind,
    /// The newcomer is to see what was written before the add, not only what comes from now on.
    pub full_history: bool,
    /// The owners of the room when it is closed; `None` for an open room.
    pub closed_room_owners: Option<&'a [PersonId]>,
}

/// The effects an add reaches beyond what its verb declares, bound to what the add does (card T15):
/// an agent's add with the earlier history reaches the widening of a world, so the people it affects
/// are asked under every mode, row and switch ([`crate::decide_with_guards`]); the Gate hands the
/// people that history holds in as `LadderValues.affected`. An agent's add from now on, and a
/// person's add, reach nothing here.
pub fn room_add_reaches(add: &RoomAdd<'_>) -> BTreeSet<Name> {
    if add.full_history && add.adder_kind == PersonKind::Agent {
        [effects::WORLD_WIDENING].into_iter().collect()
    } else {
        BTreeSet::new()
    }
}

/// The ask an add to a closed room opens, whoever adds: the room's owners, all on one rung, always,
/// with no wait and no window, so an unanswered ask holds. `None` for an open room and for a person
/// who owns the room (that add is decided like any other). The Gate hands the owners to the ladder
/// as `LadderValues.affected`.
pub fn closed_room_ask(add: &RoomAdd<'_>, class: Option<&ActClassDecl>) -> Option<AskPlan> {
    let owners = add.closed_room_owners?;
    let adds_as_an_owner = add.adder_kind == PersonKind::Human && owners.contains(&add.adder);
    (!adds_as_an_owner).then(|| always_ask(AskTo::Affected, class))
}
