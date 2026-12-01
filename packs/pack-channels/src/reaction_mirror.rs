// PORTED FROM crates/oneiron/src/reaction/mirror.rs @ fc850abbb26
//! A reaction mirrored from a platform: it lands once by the platform's own id of the add, and a removal takes
//! back that entry and no other. Values in, a verdict out.

use crate::forms::{ReactionEntry, Reactor};

/// One reaction fact a platform reported, already bound to its turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MirroredReaction {
    pub by: Reactor,
    pub mark: String,
    /// The platform's own id of the add: an add carries its own, a removal names the add it removes.
    pub reaction_id: String,
    pub taken_back: bool,
}

/// What a mirrored fact asks of the entries on its turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorMove {
    /// Write a new entry that puts the mark, with this fact's id as its origin.
    Put,
    /// Write a new entry that takes back the put whose origin is this fact's id.
    TakeBack,
    /// Write nothing: the add landed before, the removal was applied before, or the fact is the echo of a
    /// reaction sent from here.
    Known,
}

/// Why a mirrored fact is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorFault {
    /// The platform's id names an entry of another reactor or another mark.
    NamesAnotherReaction,
    /// The echo's reactor or mark differs from the reaction sent from here.
    EchoDiffers,
    /// A removal that names no add this turn holds.
    NothingToRemove,
}

/// What one mirrored fact asks of every entry on its turn (oldest first). `sent_from_here` holds the service's
/// ids of the reactions this vault sent to the platform for this turn: a fact that carries one of them is the
/// echo of an entry that already stands.
/// Old `reaction/mirror.rs`, `Vault::ingest_reaction` with `named_in` and `bind_echo_in_txn`.
pub fn mirror_move(entries: &[ReactionEntry], sent_from_here: &[String], fact: &MirroredReaction) -> Result<MirrorMove, MirrorFault> {
    let _ = (entries, sent_from_here, fact);
    todo!("port of old reaction/mirror.rs, Vault::ingest_reaction")
}
