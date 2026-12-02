// PORTED FROM crates/oneiron/src/feedback/conversation_training/anonymous/apply.rs and reconcile/receipts_v2.rs @ fc850abbb26
//! The rules by which a signed receipt moves a piece's state: values in, values out. Ported from old
//! `crates/oneiron/src/feedback/conversation_training/anonymous/apply.rs` (`apply_receipt`, `holds`) and
//! `reconcile/receipts_v2.rs` (a receipt for a scope this vault did not use is refused). Whether the intake's receipt
//! key signed it is the core's check (need SHARE-SEAL); this module is handed only receipts that passed it.

use crate::forms::{ReceiptRow, ReceiptState};

/// What one receipt did to the piece's held receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    /// The piece's state moved.
    Applied,
    /// An exact repeat, or an older revision: nothing changes.
    Repeated,
    /// Another receipt at a revision already applied: nothing changes, and it stays to be asked again.
    Contradicted,
    /// The receipt names a batch (a scope) this vault did not use: refused and left where it is.
    ForeignScope,
}

/// Applies one verified receipt to the piece's held receipt (`None`: the first receipt the piece takes). Only a
/// strictly newer revision moves it, by the state it names; an exact repeat is idempotent; a different receipt at a
/// revision already applied applies nothing. One exception (old FIX 7469): an intake that lost the piece's row
/// answers `Unknown` at a LOWER revision, signed no earlier than what the piece holds; the piece then goes again from
/// its start, and that revision is the baseline the new receipts rise from. A signed state never clears a withdrawal
/// intent: the caller keeps the intent beside this row.
pub fn apply(held: &mut Option<ReceiptRow>, incoming: &ReceiptRow, scope_is_ours: bool) -> Applied {
    if !scope_is_ours {
        return Applied::ForeignScope;
    }
    let Some(piece) = held else {
        *held = Some(ReceiptRow { fenced: incoming.state.is_final(), ..incoming.clone() });
        return Applied::Applied;
    };
    let fenced = piece.fenced || piece.state.is_final() || incoming.state.is_final();
    if incoming.revision < piece.revision && incoming.state == ReceiptState::Unknown && incoming.at >= piece.at {
        *piece = ReceiptRow { fenced, ..incoming.clone() };
        return Applied::Applied;
    }
    if incoming.revision <= piece.revision {
        let holds = piece.state == incoming.state && piece.reason == incoming.reason && piece.at == incoming.at;
        return if incoming.revision < piece.revision || holds { Applied::Repeated } else { Applied::Contradicted };
    }
    *piece = ReceiptRow { fenced, ..incoming.clone() };
    Applied::Applied
}

/// Whether the piece's code may be uploaded (again): never once the intake signed it final (old `shipper.rs`, FIX
/// 7414), even after a later receipt moved its state; a signed removal is still taken by [`apply`].
pub fn may_upload(held: Option<&ReceiptRow>) -> bool {
    held.is_none_or(|r| !r.fenced && !r.state.is_final())
}

/// Whether a piece's state proves it reached the intake: "accepted" is quarantine and not "stored", but either
/// proves the bytes arrived; "unknown" proves nothing.
pub fn proves_arrival(state: ReceiptState) -> bool {
    matches!(state, ReceiptState::Accepted | ReceiptState::Stored | ReceiptState::Eligible | ReceiptState::Refused | ReceiptState::Rejected | ReceiptState::Conflict | ReceiptState::InvalidSubmission)
}

/// Whether a withdrawal of the piece is done: only the intake's signed "removed"; "unknown" never stands in for it.
pub fn withdrawal_done(state: Option<ReceiptState>) -> bool {
    state == Some(ReceiptState::Removed)
}
