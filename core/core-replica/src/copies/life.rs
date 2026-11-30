//! Step 3, 1.13: the three tables of Replica that are about copies taken out and brought back
//! ("A copy brought back", "The vault archive taken out", "The home machine"), as `Life` statics,
//! and the invariants of 1.13 this part carries.

use core_base::register::{Invariant, Life, Row};
use serde::{Deserialize, Serialize};

/// The states of "A copy brought back" (step 3, 1.13), with the table's own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopyBackState {
    /// "a saved image, over a live vault"
    SavedImageOverLiveVault,
    /// "a saved image, into an empty place"
    SavedImageIntoEmptyPlace,
    /// "the owner's own vault archive, verified whole, and who made it"
    OwnArchiveVerified,
    /// "an archive from someone else"
    ArchiveFromSomeoneElse,
    /// "retained"
    Retained,
    /// "restored, not joined"
    RestoredNotJoined,
    /// "restored, not joined, and no other machine is left": derived from the copy's row and the
    /// owner's act that says so; nothing moves a copy into it (TRIAL[replica-copies-9]).
    RestoredNotJoinedNoOtherMachineLeft,
    /// "a sealed copy for a legal order"
    SealedCopyForLegalOrder,
    /// "the live vault, with the image's content"
    LiveVaultWithImageContent,
    /// "in force"
    InForce,
    /// "gone"
    Gone,
    /// "joined"
    Joined,
    /// "kept apart"
    KeptApart,
}

/// The moves of "A copy brought back".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopyBackMove {
    Restore,
    Land,
    BringIn,
    Approve,
    Drop,
    /// "(work)": what may run on a copy that has not joined.
    Work,
    /// "join, through a machine that is joined"
    JoinThroughJoinedMachine,
    /// "join, on the owner's word"
    JoinOnOwnersWord,
    Make,
}

use CopyBackMove as CM;
use CopyBackState as CS;

/// "A copy brought back", row by row in the table's order.
pub static COPY_BACK_LIFE: Life<CopyBackState, CopyBackMove> = Life {
    of: "Replica, a copy brought back, step 3 1.13",
    rows: &[
        Row { from: CS::SavedImageOverLiveVault, by: CM::Restore, to: CS::LiveVaultWithImageContent, keeps: &["RP-16"] },
        Row { from: CS::SavedImageIntoEmptyPlace, by: CM::Land, to: CS::RestoredNotJoined, keeps: &["RP-12", "RP-16"] },
        Row { from: CS::OwnArchiveVerified, by: CM::BringIn, to: CS::RestoredNotJoined, keeps: &["RP-12", "RP-16"] },
        Row { from: CS::ArchiveFromSomeoneElse, by: CM::BringIn, to: CS::Retained, keeps: &["RP-16"] },
        Row { from: CS::Retained, by: CM::Approve, to: CS::InForce, keeps: &[] },
        Row { from: CS::Retained, by: CM::Drop, to: CS::Gone, keeps: &[] },
        Row { from: CS::RestoredNotJoined, by: CM::Work, to: CS::RestoredNotJoined, keeps: &["RP-12"] },
        Row { from: CS::RestoredNotJoined, by: CM::JoinThroughJoinedMachine, to: CS::Joined, keeps: &["RP-15"] },
        Row { from: CS::RestoredNotJoinedNoOtherMachineLeft, by: CM::JoinOnOwnersWord, to: CS::Joined, keeps: &["RP-15"] },
        Row { from: CS::SealedCopyForLegalOrder, by: CM::Make, to: CS::KeptApart, keeps: &[] },
    ],
};

/// The one state of "The vault archive taken out": "(a vault)", and after the export "the vault
/// unchanged; one more copy given away on purpose" (ME-6, Memory's), which is the same state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveOutState {
    Vault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveOutMove {
    Export,
}

/// "The vault archive taken out".
pub static ARCHIVE_OUT_LIFE: Life<ArchiveOutState, ArchiveOutMove> = Life {
    of: "Replica, the vault archive taken out, step 3 1.13",
    rows: &[Row { from: ArchiveOutState::Vault, by: ArchiveOutMove::Export, to: ArchiveOutState::Vault, keeps: &[] }],
};

/// The states of "The home machine". A is the home machine a hand-over starts from, B the one it
/// goes to; the next hand-over starts again from "home machine is A" with B as its A.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HomeState {
    /// "home machine is A"
    HomeIsA,
    /// "sealed, not yet adopted": A is frozen, B has not adopted.
    SealedNotYetAdopted,
    /// "home machine is B"
    HomeIsB,
    /// "home machine is A, and A cannot be reached": a fact handed in, not a stored state.
    HomeIsAAndACannotBeReached,
    /// "home machine is B; and A too, by A's own copy, until they meet"
    HomeIsBAndAByItsOwnCopy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HomeMove {
    HandOver,
    Adopt,
    PickAnother,
    Cancel,
}

/// "The home machine", row by row in the table's order.
pub static HOME_LIFE: Life<HomeState, HomeMove> = Life {
    of: "Replica, the home machine, step 3 1.13",
    rows: &[
        Row { from: HomeState::HomeIsA, by: HomeMove::HandOver, to: HomeState::SealedNotYetAdopted, keeps: &["RP-8", "RP-9"] },
        Row { from: HomeState::SealedNotYetAdopted, by: HomeMove::Adopt, to: HomeState::HomeIsB, keeps: &["RP-8", "RP-9"] },
        Row {
            from: HomeState::HomeIsAAndACannotBeReached,
            by: HomeMove::PickAnother,
            to: HomeState::HomeIsBAndAByItsOwnCopy,
            keeps: &["RP-8", "RP-9"],
        },
        Row { from: HomeState::SealedNotYetAdopted, by: HomeMove::Cancel, to: HomeState::HomeIsA, keeps: &["RP-9"] },
    ],
};

/// The invariants of step 3, 1.13 that name an archive, an image, a restore, a join or the home.
/// The others of 1.13 (RP-1 to RP-7, RP-10, RP-11, RP-13, RP-14) are carried by the part of
/// Replica that takes in what arrives from a live peer.
pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "RP-8", says: "Only a full copy becomes the home machine, and becoming it moves no key and no root." },
    Invariant {
        id: "RP-9",
        says: "In a hand-over the old home machine freezes before anything is sent, and the new one does no work that needs the home machine before it has adopted.",
    },
    Invariant {
        id: "RP-12",
        says: "A restored copy that has not joined starts no work that came with its image, lets no send leave and writes no hold.",
    },
    Invariant { id: "RP-15", says: "Two copies of one image cannot join each other, and a copy that has not joined vouches for no other." },
    Invariant {
        id: "RP-16",
        says: "A copy that comes back brings no choice of one install into force on another; and until it has joined, each stored row of its image is a bound and nothing more.",
    },
];
