//! Step 3, part 1.4: Vault's four tables as [`Life`] statics, and its invariants VA-1 to VA-13.
//!
//! Each table is written in the table's own order and words. Where the code needs a row the table
//! does not have, the row carries a `TRIAL[vault-n]` mark and `NOTES.md` says why.

use core_base::register::{Invariant, Life, Row};

/// Every invariant of step 3, part 1.4, by id, in one line each.
pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "VA-1", says: "A vault's id is fixed by its first signed act; two vaults made with the same first key are still two vaults." },
    // OPEN[C-06]: whether a shared vault made with no Owner named takes its maker as Owner is his; Vault holds no Owner either way.
    Invariant { id: "VA-2", says: "A vault always has an Owner (GR-5); whether a shared vault made with no Owner named takes its maker is C-06." },
    Invariant { id: "VA-3", says: "After any change of keys, owners or recovery, one way to own the vault and one way to open it both remain; the Gate checks it in that commit." },
    Invariant { id: "VA-4", says: "The way back in never falls silently to a weaker proof." },
    Invariant { id: "VA-5", says: "While the way back in waits, any other machine of an owner or the kit can cancel, and a cancel is final." },
    Invariant { id: "VA-6", says: "Two hand-overs of the root that shut each other out install neither." },
    Invariant { id: "VA-7", says: "No staff override." },
    Invariant { id: "VA-8", says: "A restore of old data never rolls back who may do what, and opens only the newest key store." },
    Invariant { id: "VA-9", says: "Two machines that hold the same set of signed acts read the same folded state, whatever order the acts arrived in." },
    Invariant { id: "VA-10", says: "A signed act is folded in the commit that stores it; a row that states a permission gives nothing until its act counts." },
    Invariant { id: "VA-11", says: "A power is live for an act only when its start is among the act's ancestors and every proved end of it held here has the act among its own ancestors." },
    Invariant { id: "VA-12", says: "A vault with no root yet is one machine: nothing of it travels and nothing arrives." },
    Invariant { id: "VA-13", says: "Deleting the vault and erasing it are two acts: a deleted vault can be returned while its backups are kept; an erased one cannot." },
];

// ---------------------------------------------------------------------------------------------
// From nothing to a root
// ---------------------------------------------------------------------------------------------

/// The states of the table "From nothing to a root".
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RootState {
    /// An empty folder.
    EmptyFolder,
    /// Made, not rooted (start C; and every vault between its first commit and its rooting).
    MadeNotRooted,
    /// Rooted on our host, for an owner who holds no key yet (start B).
    RootedNoOwnerKey,
    /// Rooted. Also the table's "rooted, new root" (TRIAL[vault-1]).
    Rooted,
    /// Rooted, no root key left after a fork.
    RootedNoRootKey,
}

/// The moves of the table "From nothing to a root".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootMove {
    FirstCommit,
    WorkAsOneMachine,
    RootWithOwnerKey,
    RootOnOurHost,
    OwnersFirstKey,
    HandRootOn,
    /// Two hand-overs from one root that fence each other (VA-6).
    HandOversConflict,
    AppointRoot,
}

pub static ROOT_LIFE: Life<RootState, RootMove> = Life {
    of: "Vault, step 3 1.4, from nothing to a root",
    rows: &[
        Row { from: RootState::EmptyFolder, by: RootMove::FirstCommit, to: RootState::MadeNotRooted, keeps: &["VA-2", "VA-12"] },
        Row { from: RootState::MadeNotRooted, by: RootMove::WorkAsOneMachine, to: RootState::MadeNotRooted, keeps: &["VA-12"] },
        Row { from: RootState::MadeNotRooted, by: RootMove::RootWithOwnerKey, to: RootState::Rooted, keeps: &["VA-1", "VA-3", "VA-10"] },
        Row { from: RootState::MadeNotRooted, by: RootMove::RootOnOurHost, to: RootState::RootedNoOwnerKey, keeps: &["VA-1", "VA-7", "VA-10"] },
        Row { from: RootState::RootedNoOwnerKey, by: RootMove::OwnersFirstKey, to: RootState::Rooted, keeps: &["VA-3", "VA-4"] },
        // TRIAL[vault-1]: the table's "rooted, new root" is Rooted again, else the root could be handed on once only.
        Row { from: RootState::Rooted, by: RootMove::HandRootOn, to: RootState::Rooted, keeps: &["VA-6", "VA-11"] },
        // TRIAL[vault-2]: the table has no move into "no root key left after a fork"; VA-6's conflict is that move.
        Row { from: RootState::Rooted, by: RootMove::HandOversConflict, to: RootState::RootedNoRootKey, keeps: &["VA-6", "VA-9"] },
        Row { from: RootState::RootedNoRootKey, by: RootMove::AppointRoot, to: RootState::Rooted, keeps: &["VA-7", "VA-11"] },
    ],
};

// ---------------------------------------------------------------------------------------------
// One signed act in the frame
// ---------------------------------------------------------------------------------------------

/// The states of one signed act in the frame of the authority log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActState {
    /// A signed act is met (at `open`, `call` or `receive`).
    Met,
    /// The frame holds: the act is in the log, not yet folded.
    Framed,
    /// Held aside: an act it builds on is not here, or its signer is not known yet.
    Waiting,
    Counted,
    /// Counts for nothing, and is kept in the log as a proposal, shown to its writer, with one tap to make it
    /// again (card T2).
    CountsForNothing,
    /// An end of standing proved on its own branch: it holds whichever branch wins (card T2). One row leaves it: the
    /// owner's ruling that two Owners never leave a vault without an Owner ([`ActMove::NoOwnerLeft`]). None goes to
    /// `Counted`.
    Proved,
    /// Set aside as not valid by the frame. Nothing is written.
    Refused,
}

/// The moves of one signed act in the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActMove {
    CheckFrame,
    Fold,
    Wait,
    /// What it needs arrives.
    NeedsArrive,
    /// A late act lands before this one in the fold order and the fold is made again (VA-9).
    Refold,
    /// An end of standing is proved on its own branch: its signer's standing among the end's own ancestors (card T2).
    Prove,
    /// A proved end arrives that had not seen this act (card T2).
    ProvedEndArrives,
    /// The proved ends of one moment would leave no Owner: the one the Gate's fold names (the later in Vault's order)
    /// counts for nothing (the owner's ruling of 1 Dec 2026: two Owners never leave a vault without an Owner).
    NoOwnerLeft,
}

pub static ACT_LIFE: Life<ActState, ActMove> = Life {
    of: "Vault, step 3 1.4, one signed act in the frame",
    rows: &[
        Row { from: ActState::Met, by: ActMove::CheckFrame, to: ActState::Framed, keeps: &["VA-1", "VA-9"] },
        Row { from: ActState::Met, by: ActMove::CheckFrame, to: ActState::Refused, keeps: &[] },
        Row { from: ActState::Framed, by: ActMove::Fold, to: ActState::Counted, keeps: &["VA-9", "VA-10", "VA-11"] },
        Row { from: ActState::Framed, by: ActMove::Fold, to: ActState::CountsForNothing, keeps: &["VA-9", "VA-10"] },
        Row { from: ActState::Framed, by: ActMove::Wait, to: ActState::Waiting, keeps: &["VA-10"] },
        // TRIAL[vault-3]: the table goes from waiting straight to counted; the frame (Vault) and the fold (Gate) are two steps.
        Row { from: ActState::Waiting, by: ActMove::NeedsArrive, to: ActState::Framed, keeps: &["VA-9", "VA-10"] },
        Row { from: ActState::Waiting, by: ActMove::NeedsArrive, to: ActState::Refused, keeps: &[] },
        // TRIAL[vault-4]: the table has no row for a verdict that changes when the fold is made again after a late act.
        Row { from: ActState::Counted, by: ActMove::Refold, to: ActState::CountsForNothing, keeps: &["VA-9"] },
        Row { from: ActState::CountsForNothing, by: ActMove::Refold, to: ActState::Counted, keeps: &["VA-9"] },
        // Card T2, the design mend of 1 Dec: "framed, an end | prove | proved; or counts for nothing".
        Row { from: ActState::Framed, by: ActMove::Prove, to: ActState::Proved, keeps: &["VA-9", "VA-11"] },
        Row { from: ActState::Framed, by: ActMove::Prove, to: ActState::CountsForNothing, keeps: &["VA-9", "VA-10"] },
        // Card T2: "counted | a proved end arrives that had not seen it | counts for nothing: a proposal".
        Row { from: ActState::Counted, by: ActMove::ProvedEndArrives, to: ActState::CountsForNothing, keeps: &["VA-9", "VA-11"] },
        // Card T2, "an end that counts is proved": an end first counted (at the tip, or on one branch) is proved after an
        // arrival or in a refold. Only for a kind that ends standing (`log::record_end_proof`); no row goes back.
        Row { from: ActState::Counted, by: ActMove::Prove, to: ActState::Proved, keeps: &["VA-9", "VA-11"] },
        // TRIAL[vault-15]: the design's table has no row for a proof that meets a stored verdict other than `counted |
        // proved`. An end counted at the tip whose own branch does not prove it counts for nothing; an end that counted
        // for nothing (at the tip, or reached by a proved end) and is proved on its own branch is proved. The proof holds
        // whichever branch wins (card T2), so the stored row follows it, as it does in the other arrival order.
        Row { from: ActState::Counted, by: ActMove::Prove, to: ActState::CountsForNothing, keeps: &["VA-9", "VA-10"] },
        Row { from: ActState::CountsForNothing, by: ActMove::Prove, to: ActState::Proved, keeps: &["VA-9", "VA-11"] },
        // TRIAL[vault-15]: the owner's ruling: of the proved ends of one moment that would leave no Owner, the later counts
        // for nothing. The design's table has no move out of `Proved`.
        Row { from: ActState::Proved, by: ActMove::NoOwnerLeft, to: ActState::CountsForNothing, keeps: &["VA-2", "VA-9"] },
    ],
};

// ---------------------------------------------------------------------------------------------
// The way back in (for an owner who lost every machine, on our host)
// ---------------------------------------------------------------------------------------------

/// The states of the way back in. Its moves are People's kinds of signed act and the Gate's
/// `tick` (DESIGN.md 3.1: "it is kept with People"); Vault holds the table as data only
/// (TRIAL[vault-5]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WayBackState {
    Rooted,
    Waiting,
    Cancelled,
    Landed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WayBackMove {
    /// Start the way back in, by sign-in and recovery PIN.
    Start,
    Cancel,
    WaitEnds,
}

pub static WAY_BACK_LIFE: Life<WayBackState, WayBackMove> = Life {
    of: "Vault, step 3 1.4, the way back in",
    rows: &[
        Row { from: WayBackState::Rooted, by: WayBackMove::Start, to: WayBackState::Waiting, keeps: &["VA-4", "VA-7"] },
        Row { from: WayBackState::Waiting, by: WayBackMove::Cancel, to: WayBackState::Cancelled, keeps: &["VA-5"] },
        Row { from: WayBackState::Waiting, by: WayBackMove::WaitEnds, to: WayBackState::Landed, keeps: &["VA-3", "VA-4"] },
    ],
};

// ---------------------------------------------------------------------------------------------
// The whole vault deleted, or erased
// ---------------------------------------------------------------------------------------------

/// The states of the table "The whole vault deleted, or erased".
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EndState {
    Rooted,
    Waiting,
    Held,
    Deleted,
    Gone,
    Erased,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndMove {
    AskDelete,
    AskErase,
    Object,
    ObjectionEnds,
    Delete,
    Return,
    KeptTimeEnds,
    Erase,
}

pub static END_LIFE: Life<EndState, EndMove> = Life {
    of: "Vault, step 3 1.4, the whole vault deleted or erased",
    rows: &[
        Row { from: EndState::Rooted, by: EndMove::AskDelete, to: EndState::Waiting, keeps: &["VA-13"] },
        Row { from: EndState::Rooted, by: EndMove::AskErase, to: EndState::Waiting, keeps: &["VA-13"] },
        Row { from: EndState::Waiting, by: EndMove::Object, to: EndState::Held, keeps: &[] },
        Row { from: EndState::Held, by: EndMove::ObjectionEnds, to: EndState::Waiting, keeps: &[] },
        Row { from: EndState::Waiting, by: EndMove::Delete, to: EndState::Deleted, keeps: &["VA-13"] },
        Row { from: EndState::Deleted, by: EndMove::Return, to: EndState::Rooted, keeps: &["VA-8", "VA-13"] },
        Row { from: EndState::Deleted, by: EndMove::KeptTimeEnds, to: EndState::Gone, keeps: &["VA-13"] },
        Row { from: EndState::Waiting, by: EndMove::Erase, to: EndState::Erased, keeps: &["VA-13"] },
    ],
};
