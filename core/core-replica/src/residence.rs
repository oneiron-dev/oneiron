//! The residence dial: ONE table for the whole crate (second pass, item 5). The live part reads a
//! level from it for what a peer is sent and who holds what; the copies part reads it for which
//! machine may become the home and whether a copy may give a whole archive.
//!
//! The accepted page: "Residence is a dial with six levels. Thin, shallow (the default), follow
//! worlds, recent N months, predicted, full copy" (CROSS-ARCH-0024 `#my-network`, item 02); "Only a
//! full copy can become home" (item 04); "Only the home machine keeps everything. Every other
//! machine holds the root document, a thin index and what it opened" (`#path-e-residence`, after
//! ARCH-0023b `#partial-sync`); the predicted level (`#predicted-level`; ARCH-0023b
//! `#predicted-residence`). So 6 is the full copy and 5 the level that predicts.
//!
//! Third pass (item 5a): each row says what a machine at its level is sent (`sent`, as
//! `crate::units_for_peer` builds it from the machine's Grant, its level and its own word,
//! `crate::Follows`), the sentence of the page it rests on (`source`), and the sentence the pages
//! do not have (`missing`), each a trial point.
// TRIAL[replica-6]: DESIGN.md 3.13 ("The sixth residence level predicts") and Machine's fixed `Residence` comment ("6 the level that predicts with the graph") read the dial in another order than the page; this table follows the page, as Machine's own `ResidenceLevel` does.

use crate::behind::Level;
use core_machine::Residence;

/// One level of the dial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResidenceLevelRow {
    /// Machine's number for it (`core_machine::Residence`, 1 the least).
    pub number: u8,
    /// The page's name for it.
    pub name: &'static str,
    pub level: Level,
    /// What a machine at this level holds, always inside what its Grant admits ("Grants cap every
    /// level", `#my-network` item 03).
    pub holds: &'static str,
    /// Whether a machine at this level may become the home machine (RP-8).
    pub may_become_home: bool,
    /// What a machine at this level is sent by `units_for_peer`, inside its Grant, beside the
    /// authority log, the catalogue, Replica's vault-wide rows and the marks of its worlds.
    pub sent: &'static str,
    /// The sentence of the pages the level rests on.
    pub source: &'static str,
    /// What the pages do not say of this level, and what was built in its place.
    pub missing: Option<&'static str>,
}

/// What every level above thin holds, the base the others add to.
const BASE: &str = "the structure (every row of a core notion's table), the thin index of its window (an entity written since the window's start, without its parts), and every row it opened, an entity with its parts";

/// The six levels, in the page's order.
pub const RESIDENCE_LEVELS: &[ResidenceLevelRow] = &[
    ResidenceLevelRow {
        number: 1,
        name: "thin",
        level: Level::Thin,
        holds: "no copy of the vault: it asks a serving machine over the wire",
        may_become_home: false,
        sent: "nothing",
        source: "ARCH-0068 `#sync-kinds`, \"Client residence\": \"A client may instead be thin: no local vault, querying a serving node over the wire\"",
        missing: Some("CROSS-ARCH-0024 names the level only; what it holds is on ARCH-0068, a page of repo custody, not on the residence page"),
    },
    ResidenceLevelRow {
        number: 2,
        name: "shallow (the default)",
        level: Level::Shallow,
        holds: "the root document, a thin index of the current windows (what exists, titles and times) and what it opened",
        may_become_home: false,
        sent: BASE,
        source: "ARCH-0023b `#partial-sync`: \"On enrol it takes the root document and a thin index of the current windows: what exists, titles and times. It does not take the full window documents\"",
        missing: Some("how long \"the current windows\" reach back, and what a thin index entry holds; the core has no entry without its row: an entity row is sent whole (its fields too), a record or a claim not at all"),
    },
    ResidenceLevelRow {
        number: 3,
        name: "follow worlds",
        level: Level::FollowWorlds,
        holds: "every row of the worlds it follows",
        may_become_home: false,
        sent: "the base and every row in the worlds and places it follows; when it follows places, the window alone gives only thin-index entries",
        source: "ARCH-0023b `#partial-sync`: \"Window documents are keyed by world (project) as well as by month, so a device follows only the projects it picks\"; `#predicted-residence`: a per-world \"follow fully\"",
        missing: Some("whether a followed world brings its whole history or only its recent windows; built: every row of the world"),
    },
    ResidenceLevelRow {
        number: 4,
        name: "recent N months",
        level: Level::RecentMonths,
        holds: "every row written in the last N months",
        may_become_home: false,
        sent: "the base, and every row written since the window's start",
        source: "CROSS-ARCH-0024 `#my-network` item 02: the name, and \"It extends OF-534 along the world and month windows\"",
        missing: Some("what N is and who sets it, and whether a row's month is when it was written; built: the start moment the machine says, against the row's recording moment"),
    },
    ResidenceLevelRow {
        number: 5,
        name: "predicted",
        level: Level::Predicted,
        holds: "the structure, and the windows and entity documents the home machine's walk over its admitted worlds predicts",
        may_become_home: false,
        sent: "the base, and the rows predicted for it (handed in: the home's walk from the machine's seeds, `crate::path::predict`)",
        source: "ARCH-0023b `#predicted-residence`: \"Home computes PPR over the machine's admitted world set ... It picks window and entity documents, never single items, with hysteresis\"",
        missing: Some("nothing of the level itself; the core has no window documents, so the budget of 32 windows has nothing to count, and the home's touch log is the machine's own word of what it opened"),
    },
    ResidenceLevelRow {
        number: 6,
        name: "full copy",
        level: Level::FullCopy,
        holds: "everything its Grant admits: a live backup and a standby home",
        may_become_home: true,
        sent: "every row its Grant admits",
        source: "CROSS-ARCH-0024 `#my-network` item 04: \"A full copy earns roles. It is a live backup and a standby home. Only a full copy can become home\"",
        missing: None,
    },
];

/// The row of Machine's number. A number below 1 reads as thin and one above 6 as a full copy, as
/// the live part read them before the table.
pub fn residence_level(r: Residence) -> &'static ResidenceLevelRow {
    let n = r.0.clamp(1, 6);
    RESIDENCE_LEVELS.iter().find(|row| row.number == n).expect("the table holds each number from 1 to 6")
}

/// The row of a level.
pub fn level_row(level: Level) -> &'static ResidenceLevelRow {
    RESIDENCE_LEVELS.iter().find(|row| row.level == level).expect("the table holds each of the six levels")
}
