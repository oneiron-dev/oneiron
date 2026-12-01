// PORTED FROM crates/oneiron/src/reaction/read.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/reaction/signal.rs @ fc850abbb26
//! Reading reactions: the pills of a turn, and what is new on one's own turns. Values in, values out: the body
//! hands in only the entries its act's view gave.

use crate::forms::{Pill, ReactionEntry, Reactor};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;

/// The names a line shows before the rest is counted as `+N`.
/// Old `reaction/read.rs`, `NAMED_REACTORS`.
pub const NAMED_REACTORS: usize = 2;

/// The pills of one turn from every entry on it (oldest first): the marks that are live, each with the count of
/// its reactors and whether `me` is one of them. Two entries of one reactor and mark count once; a mark whose
/// every chain is taken back has no pill. Marks stand in the order of their first live put.
/// Old `reaction/read.rs`, `pills_in`.
pub fn pills(entries: &[ReactionEntry], me: &Reactor) -> Vec<Pill> {
    let _ = (entries, me);
    todo!("port of old reaction/read.rs, pills_in")
}

/// One line for a reader: the mark, its count, the first names and how many more (`mark x8 (Anna, Ben, +6)` with
/// the old file's own signs). `names` holds only the reactors the reader may be told.
/// Old `reaction/read.rs`, `reaction_line`.
pub fn reaction_line(mark: &str, count: usize, names: &[String]) -> String {
    let _ = (mark, count, names);
    todo!("port of old reaction/read.rs, reaction_line")
}

/// A put or a take-back of a mark on one of the reader's own turns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    pub turn: RowKey,
    pub by: Reactor,
    pub mark: String,
    /// When the entry was written here.
    pub recorded_at: Moment,
    pub taken_back: bool,
    /// The key of the entry's row: it orders two signals of one moment.
    pub entry: RowKey,
}

/// Why a cursor is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadCursor;

/// The cursor of a signal: its moment, its entry and whether it is a take-back, as text.
/// Old `reaction/signal.rs`, `ReactionSignal::key` and `cursor_hex`.
pub fn cursor_of(signal: &Signal) -> String {
    let _ = signal;
    todo!("port of old reaction/signal.rs, ReactionSignal::key and cursor_hex")
}

/// What is new for `me`: the signals strictly after `after`, in feed order (by moment, then by entry, a put
/// before its take-back), never one `me` made (FIX 15412), with the cursor of the last one given. A cursor that
/// is no signal cursor is refused (FIX 1435). The caller hands in only signals of turns the reader may read, so
/// a cursor never names a signal the reader was not shown.
/// Old `reaction/signal.rs`, `ReactionSignalPaging::checked`, `page` and `page_reaction_signals`.
pub fn signals_after(signals: Vec<Signal>, me: &Reactor, after: Option<&str>) -> Result<(Vec<Signal>, Option<String>), BadCursor> {
    let _ = (signals, me, after);
    todo!("port of old reaction/signal.rs, page_reaction_signals")
}
