//! Step 3's tables of the live part (1.13): "a row that arrives" and "one machine's copy of a
//! part of the vault" (a copy that is behind), with the RP invariants they keep. The tables of a
//! copy brought back, the vault archive and the home machine are in `copies`.

use core_base::register::{Invariant, Life, Row};

/// The states of "a row that arrives" (the Gate's `receive`; it does not pass `call`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrivalState {
    /// "a row arrives".
    Arrives,
    Applied,
    /// "unchanged (an exact repeat)".
    Unchanged,
    /// "waiting (its body, or a row it needs, is not here yet)".
    Waiting,
    /// "set aside (bad form; or, for audit and guard rows, a different payload under one identity)".
    SetAside,
    /// "refused (the thing is deleted here)", and every refusal of the check.
    Refused,
    /// "a delete mark arrives for a row the engine protects".
    ProtectedMarkArrives,
}

/// The moves of "a row that arrives".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrivalMove {
    TakeIn,
    /// "what it needs arrives".
    NeedsArrive,
    /// "re-link", by a person or a guard with that power.
    Relink,
    Drop,
    /// "refuse the mark".
    RefuseMark,
}

/// The states of one machine's copy of a part of the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehindState {
    /// "a copy, not yet filled".
    NotFilled,
    Behind,
    /// "caught up, only when both sides confirm".
    CaughtUp,
    /// "behind an erase, or behind the oldest history kept for that part".
    BehindErase,
}

/// The moves of a copy that is behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehindMove {
    /// "fill to its residence level".
    Fill,
    Exchange,
    /// "take a replacement".
    TakeReplacement,
    /// A change was made or arrived after the copy was caught up.
    Change,
    /// The copy missed an erase, or was found older than the history kept.
    FallBehindErase,
}

use ArrivalMove as AM;
use ArrivalState as AS;
use BehindMove as BM;
use BehindState as BS;

/// Step 3, 1.13, "A row that arrives".
pub static ARRIVAL_LIFE: Life<ArrivalState, ArrivalMove> = Life {
    of: "Replica, a row that arrives, step 3 1.13",
    rows: &[
        Row { from: AS::Arrives, by: AM::TakeIn, to: AS::Applied, keeps: &["RP-1", "RP-2", "RP-5", "RP-6", "RP-13"] },
        Row { from: AS::Arrives, by: AM::TakeIn, to: AS::Unchanged, keeps: &["RP-2"] },
        Row { from: AS::Arrives, by: AM::TakeIn, to: AS::Waiting, keeps: &["RP-1"] },
        Row { from: AS::Arrives, by: AM::TakeIn, to: AS::SetAside, keeps: &["RP-10"] },
        Row { from: AS::Arrives, by: AM::TakeIn, to: AS::Refused, keeps: &["RP-3", "RP-6", "RP-13"] },
        Row { from: AS::Waiting, by: AM::NeedsArrive, to: AS::Applied, keeps: &["RP-2"] },
        Row { from: AS::Waiting, by: AM::NeedsArrive, to: AS::SetAside, keeps: &[] },
        Row { from: AS::Waiting, by: AM::NeedsArrive, to: AS::Refused, keeps: &[] },
        // TRIAL[replica-8]: the table has no row for a held act whose one missing parent arrived while another is still missing; added: waiting to waiting.
        Row { from: AS::Waiting, by: AM::NeedsArrive, to: AS::Waiting, keeps: &[] },
        Row { from: AS::SetAside, by: AM::Relink, to: AS::Applied, keeps: &["RP-10"] },
        Row { from: AS::SetAside, by: AM::Drop, to: AS::Refused, keeps: &["RP-10"] },
        Row { from: AS::ProtectedMarkArrives, by: AM::RefuseMark, to: AS::Unchanged, keeps: &["RP-3"] },
    ],
};

/// Step 3, 1.13, "One machine's copy of a part of the vault".
pub static BEHIND_LIFE: Life<BehindState, BehindMove> = Life {
    of: "Replica, one machine's copy of a part, step 3 1.13",
    rows: &[
        Row { from: BS::NotFilled, by: BM::Fill, to: BS::Behind, keeps: &["RP-6", "RP-7"] },
        Row { from: BS::Behind, by: BM::Exchange, to: BS::CaughtUp, keeps: &["RP-11"] },
        // TRIAL[replica-8]: an exchange after which the two sides do not yet hold the same leaves the copy behind; the table names only the end "caught up".
        Row { from: BS::Behind, by: BM::Exchange, to: BS::Behind, keeps: &["RP-11"] },
        Row { from: BS::BehindErase, by: BM::TakeReplacement, to: BS::Behind, keeps: &["RP-4", "RP-14"] },
        // TRIAL[replica-8]: the table has no move from "caught up" back to "behind", nor into "behind an erase"; both are added.
        Row { from: BS::CaughtUp, by: BM::Change, to: BS::Behind, keeps: &[] },
        Row { from: BS::Behind, by: BM::FallBehindErase, to: BS::BehindErase, keeps: &["RP-4"] },
        Row { from: BS::CaughtUp, by: BM::FallBehindErase, to: BS::BehindErase, keeps: &["RP-4"] },
    ],
};

/// The RP invariants of step 3, 1.13 that the live part carries. RP-8, RP-9 (the home machine)
/// and RP-12, RP-15, RP-16 (a copy brought back) are carried by `copies`.
pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "RP-1", says: "An arriving row is checked for form and signature; the rules for content are not run on it again." },
    Invariant {
        id: "RP-2",
        says: "The same update applied twice, or admitted updates applied in any order, give the same rows and the same delete marks once two machines have exchanged everything; whether a derived row is sealed may differ by machine.",
    },
    Invariant {
        id: "RP-3",
        says: "A hard delete outranks any later change that arrives, and its mark is kept for good; a delete mark for a row the engine protects is refused.",
    },
    Invariant { id: "RP-4", says: "A machine behind an erase gets a fresh state of that part and is never sent what was erased." },
    Invariant { id: "RP-5", says: "Sync carries rows and judges nothing about who may do what." },
    Invariant { id: "RP-6", says: "A machine is sent only what its Grant admits, and a machine whose Grant was taken back is sent nothing new." },
    Invariant { id: "RP-7", says: "Dropping a local copy is never a delete." },
    Invariant { id: "RP-10", says: "Two different payloads under one identity, for audit and guard rows, are set aside for a person and never merged." },
    Invariant { id: "RP-11", says: "A machine says caught up only after both sides have compared what they hold." },
    Invariant { id: "RP-13", says: "A machine that is removed is believed only up to the point the remover saw." },
    Invariant { id: "RP-14", says: "A write that gives way when a part is replaced is kept on the machine that made it and shown to its writer." },
];
