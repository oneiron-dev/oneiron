//! Step 3's table 1.3 as four lives, and the Store's invariants ST-1 to ST-8.
//!
//! The table holds four small lives in one table: the store (closed, open), one change (staged,
//! committed, its owed work done), a reader's place in the feed, and the off-record overlay. Each
//! is written here as its own [`Life`]; rows keep the table's order. Rows that are not in step 3
//! are marked TRIAL and explained in `NOTES.md`.

use core_base::register::{Invariant, Life, Row as LifeRow};

/// ST-1 to ST-8 (step 3, 1.3), each in one line.
pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "ST-1", says: "One writer per vault on one machine at a time." },
    Invariant {
        id: "ST-2",
        says: "A change lands whole or not at all: rows, index entries kept in step, the markers and the receipt.",
    },
    Invariant {
        id: "ST-3",
        says: "Work owed is never lost and never cleared by the wrong worker: a marker leaves only when the work it names is done.",
    },
    Invariant {
        id: "ST-4",
        says: "A stored row never changes meaning under an unchanged format stamp, and a build opens only a store with exactly its own stamp.",
    },
    Invariant { id: "ST-5", says: "Inside one read transaction a reader sees one moment." },
    Invariant {
        id: "ST-6",
        says: "Off-record bytes that nobody saved reach no index, no other machine and no export; and no disk of the engine's, if he rules memory only on A2-04.",
    },
    Invariant {
        id: "ST-7",
        says: "Bytes of a kind this machine does not know are kept untouched, and shown to nobody until the kind's declaration arrives.",
    },
    Invariant {
        id: "ST-8",
        says: "A reader's cursor never moves back; a reader gets each committed change it may see at least once, in commit order, or is told there is a gap and takes a fresh state.",
    },
];

// ---------------------------------------------------------------------------------------------
// The store of one vault on one machine
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreState {
    Closed,
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreMove {
    Open,
    Close,
    ApplyAChange,
    Read,
    /// TRIAL[store-16]: not a move of step 3's table; a compaction keeps the open store open and its moment unchanged.
    Compact,
}

pub static STORE_LIFE: Life<StoreState, StoreMove> = Life {
    of: "Store, step 3 1.3: the store of one vault on one machine",
    rows: &[
        LifeRow { from: StoreState::Closed, by: StoreMove::Open, to: StoreState::Open, keeps: &["ST-1", "ST-4"] },
        LifeRow { from: StoreState::Open, by: StoreMove::Close, to: StoreState::Closed, keeps: &["ST-1"] },
        LifeRow { from: StoreState::Open, by: StoreMove::ApplyAChange, to: StoreState::Open, keeps: &["ST-1", "ST-2"] },
        LifeRow { from: StoreState::Open, by: StoreMove::Read, to: StoreState::Open, keeps: &["ST-5"] },
        LifeRow { from: StoreState::Open, by: StoreMove::Compact, to: StoreState::Open, keeps: &["ST-2", "ST-3", "ST-8"] },
    ],
};

// ---------------------------------------------------------------------------------------------
// One change
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeState {
    /// Handed to the Store, not yet applied.
    Staged,
    /// Landed, and it wrote at least one marker of work owed.
    CommittedWorkOwed,
    /// Landed, and nothing it owed is left.
    CommittedClean,
    /// The table's "or nothing": the change did not land, and nothing of it is there.
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeMove {
    ApplyAChange,
    Drain,
}

pub static CHANGE_LIFE: Life<ChangeState, ChangeMove> = Life {
    of: "Store, step 3 1.3: one change",
    rows: &[
        // TRIAL[store-6]: the table's one row "open | apply a change | committed, or nothing" is three rows here.
        LifeRow {
            from: ChangeState::Staged,
            by: ChangeMove::ApplyAChange,
            to: ChangeState::CommittedWorkOwed,
            keeps: &["ST-2", "ST-3"],
        },
        LifeRow { from: ChangeState::Staged, by: ChangeMove::ApplyAChange, to: ChangeState::CommittedClean, keeps: &["ST-2"] },
        LifeRow { from: ChangeState::Staged, by: ChangeMove::ApplyAChange, to: ChangeState::Nothing, keeps: &["ST-2"] },
        LifeRow { from: ChangeState::CommittedWorkOwed, by: ChangeMove::Drain, to: ChangeState::CommittedClean, keeps: &["ST-3"] },
    ],
};

// ---------------------------------------------------------------------------------------------
// A reader's place in the feed
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedPlace {
    /// TRIAL[store-7]: a reader that has no cursor yet; step 3 does not say how a place begins.
    NoCursor,
    /// A place in the feed: the cursor is at or after what the feed still keeps.
    Place,
    /// The cursor is older than what the feed keeps: pruned past it, or cut at a change of the
    /// kinds known (store-20). Not stored: it is what a read of such a cursor answers.
    // TRIAL[store-8]: "not acknowledged for longer than the feed is kept" is a condition on values, not a state; gap is derived from the cursor and the prune floor.
    Gap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedMove {
    Acknowledge,
    Read,
    Resync,
    /// TRIAL[store-20]: not a move of step 3's table; a table of kinds that makes a kind known or unknown moves every reader.
    ChangeWhatIsShown,
}

pub static FEED_PLACE_LIFE: Life<FeedPlace, FeedMove> = Life {
    of: "Store, step 3 1.3: a reader's place in the feed",
    rows: &[
        LifeRow { from: FeedPlace::Place, by: FeedMove::Acknowledge, to: FeedPlace::Place, keeps: &["ST-8"] },
        LifeRow { from: FeedPlace::Place, by: FeedMove::Read, to: FeedPlace::Gap, keeps: &["ST-8"] },
        LifeRow { from: FeedPlace::Gap, by: FeedMove::Resync, to: FeedPlace::Place, keeps: &["ST-8"] },
        // TRIAL[store-7]: the ordinary read, and the first place of a new reader, are not rows of step 3.
        // ST-7 beside ST-8 since store-20: the read passes over unknown kinds, and a put under another kind is told as a delete first.
        LifeRow { from: FeedPlace::Place, by: FeedMove::Read, to: FeedPlace::Place, keeps: &["ST-7", "ST-8"] },
        LifeRow { from: FeedPlace::NoCursor, by: FeedMove::Resync, to: FeedPlace::Place, keeps: &["ST-8"] },
        // TRIAL[store-20]: rule (b) of the mend of PF-1, "a gap, never a skip" carried to a change of what is shown.
        LifeRow { from: FeedPlace::Place, by: FeedMove::ChangeWhatIsShown, to: FeedPlace::Gap, keeps: &["ST-7", "ST-8"] },
        LifeRow { from: FeedPlace::Gap, by: FeedMove::ChangeWhatIsShown, to: FeedPlace::Gap, keeps: &["ST-8"] },
    ],
};

// ---------------------------------------------------------------------------------------------
// The off-record overlay
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayState {
    NoOverlay,
    Live,
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayMove {
    GoOffTheRecord,
    /// TRIAL[store-9]: writing a turn into a live overlay is not a row of step 3.
    WriteOffTheRecord,
    SaveAStretch,
    CloseStopOrCrash,
}

pub static OVERLAY_LIFE: Life<OverlayState, OverlayMove> = Life {
    of: "Store, step 3 1.3: the off-record overlay",
    rows: &[
        LifeRow { from: OverlayState::NoOverlay, by: OverlayMove::GoOffTheRecord, to: OverlayState::Live, keeps: &["ST-6"] },
        LifeRow { from: OverlayState::Live, by: OverlayMove::SaveAStretch, to: OverlayState::Live, keeps: &["ST-6", "ST-2"] },
        LifeRow { from: OverlayState::Live, by: OverlayMove::CloseStopOrCrash, to: OverlayState::Gone, keeps: &["ST-6"] },
        LifeRow { from: OverlayState::Live, by: OverlayMove::WriteOffTheRecord, to: OverlayState::Live, keeps: &["ST-6"] },
    ],
};
