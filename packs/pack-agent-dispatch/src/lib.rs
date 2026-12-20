//! The **agent-dispatch** pack (`dispatch`): starts one bound child run for an already admitted
//! agent definition (`dispatch.spawn`) and drives its queued tries (`dispatch.step`) through the
//! `dispatch.seat` port.

mod body;
mod declaration;
pub mod forms;

#[cfg(test)]
mod tests;

pub use body::{AgentDispatch, body};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("dispatch");

/// Its kinds of row (private plain table holding references only).
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// Repeat record per child run, keyed by the child id. Holds references only, never
    /// instruction or prompt text.
    pub const CHILD: Name = Name::new("dispatch.child");
}

/// Its verbs: `dispatch.spawn` (caller-facing) and `dispatch.step` (CoreOnly work entry).
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const SPAWN: Name = Name::new("dispatch.spawn");
    pub const STEP: Name = Name::new("dispatch.step");
}

/// The port this pack offers to seat fillers.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const SEAT: Name = Name::new("dispatch.seat");
    pub const SEAT_DESCRIBE: Name = Name::new("dispatch.seat.describe");
    pub const SEAT_RUN: Name = Name::new("dispatch.seat.run");
    pub const SEAT_NOTE: Name = Name::new("dispatch.seat.note");
}

/// Its declared effect (ungarded: private run bookkeeping rows only).
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const RUN_ROWS: Name = Name::new("dispatch.run_rows");
}

/// Its fingerprint purposes.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::base::register::Name;
    pub const RUN_ID: Purpose = Purpose::new("dispatch.run.id");
    pub const ALL: [Name; 1] = [Name::new("dispatch.run.id")];
}

/// Error words declared by this pack.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const UNREADABLE: Name = Name::new("dispatch.unreadable");
    pub const NO_SUCH_AGENT: Name = Name::new("dispatch.no_such_agent");
    pub const SPAWN_CONFLICT: Name = Name::new("dispatch.spawn_conflict");
    pub const NOT_BUILT: Name = Name::new("dispatch.not_built");
    pub const SEAT_GAVE_BACK: Name = Name::new("dispatch.seat_gave_back");
    pub const SEAT_HELD: Name = Name::new("dispatch.seat_held");
    pub const SEAT_UNREADABLE: Name = Name::new("dispatch.seat_unreadable");
    pub const ERRORS: [Name; 7] = [
        UNREADABLE,
        NO_SUCH_AGENT,
        SPAWN_CONFLICT,
        NOT_BUILT,
        SEAT_GAVE_BACK,
        SEAT_HELD,
        SEAT_UNREADABLE,
    ];
}

/// Published names of `agentdef` verbs and error words this pack calls or propagates.
pub mod outside {
    use core_pack_api::base::register::Name;
    pub const AGENTDEF_GET: Name = Name::new("agentdef.get");
    pub const AGENTDEF_MADE_FROM: Name = Name::new("agentdef.made_from");
    pub const AGENTDEF_SEAT_OF: Name = Name::new("agentdef.seat_of");
    pub const AGENTDEF_OFF: Name = Name::new("agentdef.off");
    pub const AGENTDEF_RETIRED: Name = Name::new("agentdef.retired");
    pub const AGENTDEF_NO_SUCH_DEFINITION: Name = Name::new("agentdef.no_such_definition");
}

/// Published deterministic child id function: derived from the proved asker and the explicit
/// repeat key (or the spawn act id when no repeat key is supplied).
pub fn child_id(asker: &Id, id_or_act: &Id) -> Id {
    Id::of(
        purposes::RUN_ID,
        &[&asker.to_stored(), &id_or_act.to_stored()],
    )
}

/// Walks every form the declaration names, once each, with its Rust type.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w);
}
