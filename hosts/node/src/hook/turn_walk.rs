//! THE ONE WALKER (objective 61 row 1: `one-walk-of-the-log-decides-a-turns-own-inputs`):
//! ONE function ([`walk_turn_inputs`]) answers, from the open mark and the log alone, where a
//! turn's stretch begins, which inputs it took in, and where a later ask cuts it.
//!
//! Every decision site asks it:
//! - the tie of every end ([`OpenMark::tie`] in `resumed.rs`)
//! - the cut recorded before a dropped-start end (`record_cut_before_end` in `resumed.rs`)
//! - the stretch and cut moment of a cut or died turn (`Transcript::stretch_and_cut_at` and
//!   `Handed::said_until_it_died` in `closing.rs`, called by `reconcile_prior_opening`)
//! - the first input of a turn that went on (`Handed::said_since_its_first_ask` in `exchange.rs`)
//! - whether an unmatched end may book writes (`EndMatcher::new` via [`may_book_without_turn`])
//!
//! Words only refuse in ONE spot ([`ask_contradicts`]) for every shape, including turns that went
//! on. With a place at the opening, place and order decide everything (Design 02:05 a-d, 02:51 2a,
//! 05:10 d1-d4). With no place at the opening, the tie is Rule C (plain case only; never cuts)
//! while the turn's own words are found backward by its typed opening ask as one branch of this
//! same function (Design 02:51 2b-2c, 05:10 d1-d4).

use super::closing::{CutMoment, LogRange, Transcript};
use super::resumed::{AskDigest, BoundAsk, EndTie, OpenMark};
use super::{Handed, flat};
use pack_source_import::history::claude_code;

/// Byte offset of a user ask row inside a transcript file. A distinct type so a log input's
/// position can never be used as a raw `usize` index into another list (such as `Handed::before`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct InputRow(pub(super) u64);

/// One user ask row in a transcript, recorded in chronological order with its byte range, typed
/// words (after undoing any known harness wrapper in the reader), image-only flag, and optional
/// timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TranscriptInput {
    /// Starting byte offset of this user ask row in the transcript.
    pub(super) row: u64,
    /// Ending byte offset of this user ask row (`row + line.len()`).
    pub(super) end: u64,
    /// Typed ask text (none for an image-only prompt).
    pub(super) asked: Option<String>,
    /// True when the row carried a user image with no text words.
    pub(super) image_only: bool,
    /// Row timestamp in epoch milliseconds, when present on the JSONL row.
    pub(super) timestamp_ms: Option<u64>,
}

/// Complete single-pass index of a readable transcript's ask inputs and work timestamps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct TranscriptScan {
    /// Starting byte offset in the transcript of the scanned stretch (`0` for a whole log).
    pub(super) from: u64,
    /// Exact byte length of the full transcript (`from + stretch.len()`).
    pub(super) bytes: u64,
    /// User ask rows in chronological order, at their byte offsets in the full transcript.
    pub(super) inputs: Vec<TranscriptInput>,
    /// Work rows (assistant output or tool results): `(row_start_byte, timestamp_ms)`.
    pub(super) work_rows: Vec<(u64, Option<u64>)>,
}

impl TranscriptScan {
    /// Maps a scanned byte stretch starting at `offset` in the full transcript onto the
    /// transcript's true byte coordinates.
    pub(super) fn from_offset(mut self, offset: u64) -> Self {
        if offset == 0 {
            return self;
        }
        self.from = self.from.saturating_add(offset);
        self.bytes = self.bytes.saturating_add(offset);
        for inp in &mut self.inputs {
            inp.row = inp.row.saturating_add(offset);
            inp.end = inp.end.saturating_add(offset);
        }
        for (row, _) in &mut self.work_rows {
            *row = row.saturating_add(offset);
        }
        self
    }
}

/// Where a later non-own user ask row cuts the open turn in the transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CutPoint {
    /// Digest of the cutting row's typed ask (promptless digest for an image-only row).
    pub(super) by: AskDigest,
    /// Moment of the cut: strictly before the cutting row's timestamp, else last own timestamp,
    /// else `0` (fail-closed).
    pub(super) at: CutMoment,
}

/// The turn's inputs and stretch when the opening mark had a valid place in `log` (Design 02:05
/// a-d, 02:51 2a & 2d).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PlacedWalk {
    /// The log holds zero user ask rows so far: `tie` falls back to Rule C; a closing stretch keeps
    /// any work at or after `begins`.
    NoInputs { range: LogRange },
    /// Every user ask row in the log stands strictly before `begins` (late end of an earlier turn):
    /// `tie` is `OwnTurnOnly`; a closing stretch keeps any work at or after `begins`.
    BeforePlace { range: LogRange },
    /// At least one user ask row stands at or after `begins`.
    AtPlace {
        /// Indices in `scan.inputs` of all inputs belonging to this turn (non-empty: index 0 is
        /// the opening input at/after `begins`, followed by each taken-in `went_on` input).
        own_inputs: Vec<usize>,
        /// First own input (or opening) whose words contradicted its bound ask (Rule B refusal).
        contradicted: Option<usize>,
        /// Cut timestamp boundary before `contradicted`, when set.
        contradicted_at: Option<CutMoment>,
        /// First later user ask row not taken in by this turn (cuts the turn there).
        cut: Option<CutPoint>,
        /// Bounded transcript byte range of this turn's own work (stops before `cut` and before
        /// any `contradicted` input).
        range: LogRange,
    },
}

/// The turn's words found backward by its typed opening ask when the opening mark had no place
/// (Design 02:51 2c). It FINDS; it never ties, cuts, or completes an end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FoundTurn {
    pub(super) own_inputs: Vec<usize>,
    pub(super) event_contradicted: bool,
    pub(super) cut: Option<CutPoint>,
    pub(super) range: LogRange,
}

/// Result of [`walk_turn_inputs`]: the single decision type every hook site reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TurnWalk {
    ByPlace(PlacedWalk),
    FoundWithoutPlace(FoundTurn),
    NoPlace,
}

/// The ONE spot where words refuse a bound ask (Design 02:05 c, 02:51 1a):
/// promptless asks never contradict; a named ask is contradicted by differing typed words or an
/// image-only input.
fn ask_contradicts(bound: &BoundAsk, input: &TranscriptInput) -> bool {
    let BoundAsk::Named(expected) = bound else {
        return false;
    };
    match input.asked.as_deref().map(flat).filter(|a| !a.is_empty()) {
        Some(asked) => AskDigest::of(&asked) != *expected,
        None => input.image_only,
    }
}

/// Computes the cut timestamp boundary before `scan.inputs[cut_index]`: strictly before that row's
/// timestamp when present, else the latest timestamp among this turn's own inputs and work rows
/// within `[work_from, work_until)`, else `0` (fail-closed).
fn cut_moment_at(
    scan: &TranscriptScan,
    cut_index: usize,
    own_inputs: &[usize],
    work_from: u64,
    work_until: u64,
) -> CutMoment {
    let cut_row = &scan.inputs[cut_index];
    if let Some(ms) = cut_row.timestamp_ms {
        return CutMoment::At(ms.saturating_sub(1));
    }
    let last_input_ts = own_inputs
        .iter()
        .filter(|&&i| i < cut_index)
        .filter_map(|&i| {
            let inp = &scan.inputs[i];
            inp.timestamp_ms.map(|ts| (inp.row, ts))
        })
        .max_by_key(|(row, _)| *row);
    let last_work_ts = scan
        .work_rows
        .iter()
        .filter(|&&(row, _)| row >= work_from && row < work_until)
        .filter_map(|&(row, ts)| ts.map(|ts| (row, ts)))
        .max_by_key(|(row, _)| *row);
    let last_own_ts = match (last_input_ts, last_work_ts) {
        (Some(a), Some(b)) => Some(if a.0 >= b.0 { a.1 } else { b.1 }),
        (Some(a), None) => Some(a.1),
        (None, Some(b)) => Some(b.1),
        (None, None) => None,
    };
    CutMoment::At(last_own_ts.unwrap_or(0))
}

fn make_cut_point(
    scan: &TranscriptScan,
    cut_index: usize,
    own_inputs: &[usize],
    work_from: u64,
) -> CutPoint {
    let cut_row = &scan.inputs[cut_index];
    let asked = cut_row.asked.as_deref().map(flat).filter(|a| !a.is_empty());
    let by = AskDigest::of(asked.as_deref().unwrap_or_default());
    let at = cut_moment_at(scan, cut_index, own_inputs, work_from, cut_row.row);
    CutPoint { by, at }
}

/// Normalizes an explicit event ask into typed words (undoing any closed-list harness command
/// wrapper via `claude_code::unwrapped_command`, then flattening whitespace).
fn typed_event_ask(event_asked: Option<&str>) -> Option<String> {
    let raw = event_asked?;
    let unwrapped = claude_code::unwrapped_command(raw);
    let typed = unwrapped.as_deref().unwrap_or(raw);
    let asked = flat(typed);
    (!asked.is_empty()).then_some(asked)
}

const INPUT_CLAIMED: u8 = 1;
const INPUT_REFUSED: u8 = 2;

fn claim_input(state: &mut [u8], inputs: &[TranscriptInput], ask: &BoundAsk, idx: usize) {
    state[idx] |= INPUT_CLAIMED;
    if ask_contradicts(ask, &inputs[idx]) {
        state[idx] |= INPUT_REFUSED;
    }
}

fn next_placed_byte(went_on: &[super::resumed::WentOn], log: &Transcript) -> Option<u64> {
    went_on.iter().find_map(|later| {
        later
            .log
            .as_ref()
            .filter(|l| l.same_log(log))
            .map(Transcript::bytes)
    })
}

/// Walks `went_on` in chronological order against `inputs` starting from `first`, returning
/// `(own_inputs, first_contradicted, cut_idx)`.
///
/// One rule in one spot for both `walk_placed` and `walk_without_place` (Design 05:10 d1-d3):
/// - d1. A PLACED goes-on's own input is the first input at or after its place in `log`, whatever
///   stands before it in `went_on`; several marks may share one input, and a place at or before
///   the turn's first input has `first` as its own input.
/// - d2. An UNPLACED goes-on has at most one own input: the next input after the turn's last own
///   input so far, and only when it lies before the place of the next placed goes-on after it in
///   `went_on` (and not before any preceding placed goes-on's place in `log`). Else it has none
///   and changes nothing.
/// - d3. A named goes-on refuses a contradicting input at its own input only: at `first` that
///   refuses `first`; at `idx > first` that input cuts. Any input after `first` that is nobody's
///   own cuts. Nothing after a cut is own.
fn walk_continuations(
    went_on: &[super::resumed::WentOn],
    log: &Transcript,
    inputs: &[TranscriptInput],
    first: usize,
) -> (Vec<usize>, Option<usize>, Option<usize>) {
    if went_on.is_empty() {
        let cut = (first + 1 < inputs.len()).then_some(first + 1);
        return (vec![first], None, cut);
    }
    let mut state = vec![0u8; inputs.len()];
    state[first] = INPUT_CLAIMED;
    let mut last_own = first;
    let mut prev_place: Option<u64> = None;
    let mut blocked_by_other_log = false;

    for (j, w) in went_on.iter().enumerate() {
        let Some(w_log) = &w.log else {
            let cand = last_own + 1;
            let next_place = next_placed_byte(&went_on[j + 1..], log);
            if !blocked_by_other_log
                && let Some(inp) = inputs.get(cand)
                && prev_place.is_none_or(|pp| inp.row >= pp)
                && next_place.is_none_or(|np| inp.row < np)
            {
                claim_input(&mut state, inputs, &w.ask, cand);
                last_own = cand;
            }
            continue;
        };
        if !w_log.same_log(log) {
            blocked_by_other_log = true;
            continue;
        }
        blocked_by_other_log = false;
        let place = w_log.bytes();
        prev_place = Some(prev_place.map_or(place, |p| p.max(place)));
        if place <= log.bytes()
            && let Some(raw) = inputs.iter().position(|inp| inp.row >= place)
        {
            let own = raw.max(first);
            claim_input(&mut state, inputs, &w.ask, own);
            last_own = last_own.max(own);
        }
    }

    let first_contradicted = (state[first] & INPUT_REFUSED != 0).then_some(first);
    let cut_idx = state
        .iter()
        .enumerate()
        .skip(first + 1)
        .find_map(|(idx, &flags)| {
            (flags & INPUT_CLAIMED == 0 || flags & INPUT_REFUSED != 0).then_some(idx)
        });
    let own_inputs = (first..cut_idx.unwrap_or(inputs.len())).collect();
    (own_inputs, first_contradicted, cut_idx)
}

/// Compares an end's own asked words strictly against the turn's own inputs as the walk found them
/// in the log (as typed, after undoing a harness's command wrapper), never against the marks: a
/// promptless mark is never a wildcard, and where no own input holds readable words matching
/// `event_asked`, Rule B refuses (`true`).
fn event_asked_contradicts(
    own_inputs: &[usize],
    inputs: &[TranscriptInput],
    event_asked: Option<&str>,
) -> bool {
    let Some(asked) = typed_event_ask(event_asked) else {
        return false;
    };
    let expected = BoundAsk::of(&asked);
    !own_inputs.iter().any(|&i| {
        inputs.get(i).is_some_and(|inp| {
            inp.asked
                .as_deref()
                .map(flat)
                .is_some_and(|a| !a.is_empty())
                && !ask_contradicts(&expected, inp)
        })
    })
}

fn walk_placed(
    open: &OpenMark,
    log: &Transcript,
    scan: &TranscriptScan,
    begins: u64,
    event_asked: Option<&str>,
) -> PlacedWalk {
    let inputs = &scan.inputs;
    // Only a whole-log scan starting at byte 0 can prove the log holds zero user ask rows; a
    // stretch starting at `from > 0` with no asks at or after `from` never claims `NoInputs`
    // (earlier asks before `from` give `BeforePlace`, and a non-ask-only prefix fails closed to
    // `BeforePlace` as well).
    if inputs.is_empty() && scan.from == 0 {
        return PlacedWalk::NoInputs {
            range: LogRange::new(begins, scan.bytes),
        };
    }
    let Some(first) = inputs.iter().position(|inp| inp.row >= begins) else {
        return PlacedWalk::BeforePlace {
            range: LogRange::new(begins, scan.bytes),
        };
    };

    // Rule B in ONE spot for every shape (plain and went-on alike).
    let mut contradicted: Option<usize> = open
        .asks
        .as_ref()
        .is_some_and(|b| ask_contradicts(b, &inputs[first]))
        .then_some(first);

    let (own_inputs, wo_contradicted, cut_idx) =
        walk_continuations(&open.went_on, log, inputs, first);
    if let Some(ci) = wo_contradicted {
        contradicted.get_or_insert(ci);
    }

    let event_contradicted = cut_idx.is_none()
        && contradicted.is_none()
        && event_asked_contradicts(&own_inputs, inputs, event_asked);
    if event_contradicted {
        contradicted = Some(first);
    }

    let cut = cut_idx.map(|ci| make_cut_point(scan, ci, &own_inputs, inputs[first].end));
    let (from, until, contradicted_at) = match contradicted {
        Some(ci) if !event_contradicted && ci == first => {
            let until = inputs[ci].row.max(begins);
            let at = cut_moment_at(scan, ci, &[], begins, until);
            (begins, until, Some(at))
        }
        _ => {
            let from = inputs[first].end;
            let until = cut_idx.map_or(scan.bytes, |ci| inputs[ci].row).max(from);
            (from, until, None)
        }
    };
    PlacedWalk::AtPlace {
        own_inputs,
        contradicted,
        contradicted_at,
        cut,
        range: LogRange::new(from, until),
    }
}

fn walk_without_place(
    open: &OpenMark,
    log: &Transcript,
    scan: &TranscriptScan,
    next_ask: Option<&AskDigest>,
    event_asked: Option<&str>,
) -> TurnWalk {
    let Some(BoundAsk::Named(own)) = &open.asks else {
        return TurnWalk::NoPlace;
    };
    if next_ask == Some(own) {
        // Without an opening place, equal words cannot be told apart.
        return TurnWalk::NoPlace;
    }
    let own_bound = BoundAsk::Named(own.clone());
    let mut skip = open
        .went_on
        .iter()
        .filter(|w| matches!(&w.ask, BoundAsk::Named(d) if d == own))
        .count();
    let found_first = scan.inputs.iter().enumerate().rev().find_map(|(i, inp)| {
        if ask_contradicts(&own_bound, inp) {
            return None;
        }
        if skip == 0 {
            Some(i)
        } else {
            skip -= 1;
            None
        }
    });
    let Some(first) = found_first else {
        return TurnWalk::NoPlace;
    };
    let (own_inputs, wo_contradicted, cut_idx) =
        walk_continuations(&open.went_on, log, &scan.inputs, first);
    if wo_contradicted.is_some() {
        return TurnWalk::NoPlace;
    }
    let event_contradicted = event_asked_contradicts(&own_inputs, &scan.inputs, event_asked);
    let from = scan.inputs[first].end;
    let until = cut_idx
        .map_or(scan.bytes, |ci| scan.inputs[ci].row)
        .max(from);
    let cut = cut_idx.map(|ci| make_cut_point(scan, ci, &own_inputs, from));
    TurnWalk::FoundWithoutPlace(FoundTurn {
        own_inputs,
        event_contradicted,
        cut,
        range: LogRange::new(from, until),
    })
}

/// THE ONE WALKER: answers, from `open` and `log` (`scan`) alone, where the turn's stretch begins,
/// which inputs it took in, and where a later ask cuts it.
///
/// - `next_ask`: the cutting start's ask digest (used ONLY by the no-place branch to refuse
///   ambiguous equal words when the opening had no place).
/// - `event_asked`: explicit `asked` carried on an event (such as a `died` or failure event) so
///   Rule B refuses when it is not among the turn's own inputs in the log.
pub(super) fn walk_turn_inputs(
    open: &OpenMark,
    log: &Transcript,
    scan: &TranscriptScan,
    next_ask: Option<&AskDigest>,
    event_asked: Option<&str>,
) -> TurnWalk {
    if let Some(begins) = open.begins_in(log).filter(|&b| b <= scan.bytes) {
        if scan.from <= begins {
            TurnWalk::ByPlace(walk_placed(open, log, scan, begins, event_asked))
        } else {
            TurnWalk::NoPlace
        }
    } else if scan.from == 0 {
        walk_without_place(open, log, scan, next_ask, event_asked)
    } else {
        TurnWalk::NoPlace
    }
}

/// Rule C fallback when no readable log or no opening place is available: only the plain case ties
/// (contradicting words refuse); never returns `CutsOpen` and never alters the open mark.
pub(super) fn words_allow_plain(open: &OpenMark, handed: &Handed) -> bool {
    let Some(bound) = &open.asks else {
        return true;
    };
    let asked = typed_event_ask(handed.asked.as_deref());
    let mut asks = std::iter::once(bound).chain(open.went_on.iter().map(|w| &w.ask));
    match asked {
        None if handed.asked_image => asks.any(|b| matches!(b, BoundAsk::Promptless)),
        None => true,
        Some(asked) => {
            let inp = TranscriptInput {
                row: 0,
                end: 0,
                asked: Some(asked),
                image_only: false,
                timestamp_ms: None,
            };
            asks.any(|b| !ask_contradicts(b, &inp))
        }
    }
}

/// When the opening has a place in `log` but the log holds zero user ask rows yet (`NoInputs`),
/// a named mark may still match an explicit ask, while a promptless mark is never a wildcard for
/// explicit asked words (F3: where the turn's own inputs cannot be read, the end is its own turn).
fn words_allow_without_inputs(open: &OpenMark, handed: &Handed) -> bool {
    let Some(asked) = typed_event_ask(handed.asked.as_deref()) else {
        return words_allow_plain(open, handed);
    };
    let Some(bound) = &open.asks else {
        return false;
    };
    let inp = TranscriptInput {
        row: 0,
        end: 0,
        asked: Some(asked),
        image_only: false,
        timestamp_ms: None,
    };
    std::iter::once(bound)
        .chain(open.went_on.iter().map(|w| &w.ask))
        .any(|b| matches!(b, BoundAsk::Named(_)) && !ask_contradicts(b, &inp))
}

/// Whether an unmatched end (`open.is_none()` in `end_recording`) may book session notes via
/// `wrote_without_turn`:
/// - False when `handed` carries an explicit ask that contradicts the latest input in its readable
///   transcript (e.g. a late end of an earlier cut turn while a newer ask stands in the log).
/// - False when a standing open mark with a place judges this end strictly before its place
///   (`PlacedWalk::BeforePlace`).
pub(super) fn may_book_without_turn(
    mark: Option<&OpenMark>,
    handed: &Handed,
    room: Option<&str>,
) -> bool {
    // A stretch starting past byte 0 with zero scanned inputs cannot confirm `asked` against an
    // unseen latest ask before `scan.from`: fail closed.
    if let Some(scan) = handed.transcript_scan.as_ref()
        && let Some(asked) = typed_event_ask(handed.asked.as_deref())
        && scan.inputs.last().map_or(scan.from > 0, |last| {
            ask_contradicts(&BoundAsk::of(&asked), last)
        })
    {
        return false;
    }
    if let (Some(mark), Some(log), Some(scan)) = (
        mark,
        handed.transcript.as_ref(),
        handed.transcript_scan.as_ref(),
    ) && mark.cut.is_none()
        && mark
            .room
            .as_deref()
            .is_none_or(|r| room.is_none_or(|er| r == er))
        && matches!(
            walk_turn_inputs(mark, log, scan, None, handed.asked.as_deref()),
            TurnWalk::ByPlace(PlacedWalk::BeforePlace { .. })
        )
    {
        return false;
    }
    true
}

impl TurnWalk {
    /// Converts this walk into the [`EndTie`] decision for `OpenMark::tie`.
    /// Only `ByPlace` may decide by place or return `CutsOpen`; `NoInputs`, `FoundWithoutPlace`,
    /// and `NoPlace` all use Rule C (`words_allow_plain`).
    pub(super) fn end_tie(&self, open: &OpenMark, handed: &Handed) -> EndTie {
        match self {
            Self::ByPlace(PlacedWalk::BeforePlace { .. }) => EndTie::OwnTurnOnly,
            Self::ByPlace(PlacedWalk::AtPlace { cut: Some(_), .. }) => EndTie::CutsOpen,
            Self::ByPlace(PlacedWalk::AtPlace {
                contradicted: Some(_),
                cut: None,
                ..
            }) => EndTie::OwnTurnOnly,
            Self::ByPlace(PlacedWalk::AtPlace {
                contradicted: None,
                cut: None,
                ..
            }) => EndTie::CompletesOpen,
            Self::ByPlace(PlacedWalk::NoInputs { .. })
                if words_allow_without_inputs(open, handed) =>
            {
                EndTie::CompletesOpen
            }
            Self::FoundWithoutPlace(found)
                if !found.event_contradicted && words_allow_plain(open, handed) =>
            {
                EndTie::CompletesOpen
            }
            Self::NoPlace if words_allow_plain(open, handed) => EndTie::CompletesOpen,
            Self::ByPlace(PlacedWalk::NoInputs { .. })
            | Self::FoundWithoutPlace(_)
            | Self::NoPlace => EndTie::OwnTurnOnly,
        }
    }

    /// Converts this walk into the bounded [`LogRange`] and [`CutMoment`] used by cut
    /// reconciliation and `died` transcript recovery.
    pub(super) fn into_cut_range(self) -> Option<(LogRange, CutMoment)> {
        match self {
            Self::ByPlace(PlacedWalk::NoInputs { range })
            | Self::ByPlace(PlacedWalk::BeforePlace { range }) => {
                Some((range, CutMoment::NotInLog))
            }
            Self::ByPlace(PlacedWalk::AtPlace {
                range,
                cut,
                contradicted_at,
                ..
            }) => Some((
                range,
                contradicted_at
                    .or_else(|| cut.map(|c| c.at))
                    .unwrap_or(CutMoment::NotInLog),
            )),
            Self::FoundWithoutPlace(found) => {
                Some((found.range, found.cut.map_or(CutMoment::NotInLog, |c| c.at)))
            }
            Self::NoPlace => None,
        }
    }

    /// Index of the turn's first input in `scan.inputs`.
    pub(super) fn first_input_index(&self) -> Option<usize> {
        match self {
            Self::ByPlace(PlacedWalk::AtPlace {
                own_inputs,
                contradicted: None,
                cut: None,
                ..
            }) => own_inputs.first().copied(),
            Self::FoundWithoutPlace(found) if !found.event_contradicted => {
                found.own_inputs.first().copied()
            }
            _ => None,
        }
    }

    /// Log byte offset and image-only flag of the turn's first input in `scan.inputs` (a key in
    /// the log, never a raw `usize` index into another list), for `Handed::said_since_its_first_ask`.
    pub(super) fn first_input_row(&self, scan: &TranscriptScan) -> Option<(InputRow, bool)> {
        self.first_input_index()
            .and_then(|i| scan.inputs.get(i))
            .map(|inp| (InputRow(inp.row), inp.image_only))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook::exchange;
    use crate::hook::resumed::{WentOn, is_mark_meta};
    use pack_source_import::history::{
        HistoryFile, HistoryRole, MAX_RECORD_BYTES, decode_claude_code_log,
    };
    use serde_json::json;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    /// Strips Rust line comments, block comments, string literals, and char literals so structural
    /// source scans inspect code tokens alone.
    fn strip_comments_and_strings(src: &str) -> String {
        let bytes = src.as_bytes();
        let n = bytes.len();
        let mut out = String::with_capacity(n);
        let mut i = 0usize;
        while i < n {
            let b = bytes[i];
            if b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
                while i < n && bytes[i] != b'\n' {
                    i += 1;
                }
            } else if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
                let mut depth = 1usize;
                i += 2;
                while i < n && depth > 0 {
                    if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if i + 1 < n && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                out.push(' ');
            } else if b == b'r' && i + 1 < n && (bytes[i + 1] == b'"' || bytes[i + 1] == b'#') {
                let mut j = i + 1;
                let mut hashes = 0usize;
                while j < n && bytes[j] == b'#' {
                    hashes += 1;
                    j += 1;
                }
                if j < n && bytes[j] == b'"' {
                    let end_seq = format!("\"{}", "#".repeat(hashes));
                    if let Some(pos) = src[j + 1..].find(&end_seq) {
                        out.push_str("\"\"");
                        i = j + 1 + pos + end_seq.len();
                        continue;
                    }
                }
                out.push(b as char);
                i += 1;
            } else if b == b'"' || (b == b'b' && i + 1 < n && bytes[i + 1] == b'"') {
                if b == b'b' {
                    i += 1;
                }
                i += 1;
                while i < n {
                    if bytes[i] == b'\\' {
                        i += 2;
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
                out.push_str("\"\"");
            } else if b == b'\'' {
                if i + 2 < n && bytes[i + 1] == b'\\' {
                    if let Some(pos) = src[i + 2..].find('\'')
                        && pos <= 6
                    {
                        out.push_str("' '");
                        i = i + 2 + pos + 1;
                        continue;
                    }
                } else if i + 2 < n && bytes[i + 2] == b'\'' {
                    out.push_str("' '");
                    i += 3;
                    continue;
                }
                out.push('\'');
                i += 1;
            } else {
                let ch = src[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
        }
        out
    }

    /// Removes `#[cfg(test)]` items from stripped code so guards scan shipped code alone.
    fn non_test_code(src: &str) -> String {
        let cleaned = strip_comments_and_strings(src);
        let bytes = cleaned.as_bytes();
        let n = bytes.len();
        let mut out = String::with_capacity(n);
        let mut i = 0usize;
        while i < n {
            if let Some(rel) = find_cfg_test(&cleaned[i..]) {
                out.push_str(&cleaned[i..i + rel.0]);
                let mut j = i + rel.1;
                let mut brace = 0usize;
                let mut saw_brace = false;
                while j < n {
                    match bytes[j] {
                        b'{' => {
                            brace += 1;
                            saw_brace = true;
                        }
                        b'}' => {
                            brace = brace.saturating_sub(1);
                            if saw_brace && brace == 0 {
                                j += 1;
                                break;
                            }
                        }
                        b';' if !saw_brace => {
                            j += 1;
                            break;
                        }
                        _ => {}
                    }
                    j += 1;
                }
                i = j;
            } else {
                out.push_str(&cleaned[i..]);
                break;
            }
        }
        out
    }

    /// Strips comments and `#[cfg(test)]` items while keeping string literals in shipped code
    /// intact (so any literal wrapper tag in shipped code is detected without tripping on docs).
    fn strip_cfg_test_items(src: &str) -> String {
        let bytes = src.as_bytes();
        let n = bytes.len();
        let mut no_comments = String::with_capacity(n);
        let mut i = 0usize;
        while i < n {
            if bytes[i] == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
                while i < n && bytes[i] != b'\n' {
                    i += 1;
                }
            } else if bytes[i] == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
                let mut depth = 1usize;
                i += 2;
                while i < n && depth > 0 {
                    if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if i + 1 < n && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                no_comments.push(' ');
            } else if bytes[i] == b'"' {
                let start = i;
                i += 1;
                while i < n {
                    if bytes[i] == b'\\' {
                        i += 2;
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
                no_comments.push_str(&src[start..i.min(n)]);
            } else {
                let ch = src[i..].chars().next().unwrap();
                no_comments.push(ch);
                i += ch.len_utf8();
            }
        }
        let cb = no_comments.as_bytes();
        let cn = cb.len();
        let mut out = String::with_capacity(cn);
        let mut pos = 0usize;
        while pos < cn {
            if let Some((rel_start, rel_end)) = find_cfg_test(&no_comments[pos..]) {
                out.push_str(&no_comments[pos..pos + rel_start]);
                let mut j = pos + rel_end;
                let mut brace = 0usize;
                let mut saw_brace = false;
                while j < cn {
                    if cb[j] == b'"' {
                        j += 1;
                        while j < cn {
                            if cb[j] == b'\\' {
                                j += 2;
                            } else if cb[j] == b'"' {
                                j += 1;
                                break;
                            } else {
                                j += 1;
                            }
                        }
                        continue;
                    }
                    match cb[j] {
                        b'{' => {
                            brace += 1;
                            saw_brace = true;
                        }
                        b'}' => {
                            brace = brace.saturating_sub(1);
                            if saw_brace && brace == 0 {
                                j += 1;
                                break;
                            }
                        }
                        b';' if !saw_brace => {
                            j += 1;
                            break;
                        }
                        _ => {}
                    }
                    j += 1;
                }
                pos = j;
            } else {
                out.push_str(&no_comments[pos..]);
                break;
            }
        }
        out
    }

    fn find_cfg_test(s: &str) -> Option<(usize, usize)> {
        let mut idx = 0usize;
        while let Some(pos) = s[idx..].find("#[") {
            let start = idx + pos;
            if let Some(close) = s[start..].find(']') {
                let inner: String = s[start + 2..start + close]
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                if inner == "cfg(test)" {
                    return Some((start, start + close + 1));
                }
                idx = start + close + 1;
            } else {
                break;
            }
        }
        None
    }

    /// Extracts `(fn_name, fn_text)` pairs from stripped non-test Rust code.
    fn functions_in(code: &str) -> Vec<(String, String)> {
        let bytes = code.as_bytes();
        let n = bytes.len();
        let mut fns = Vec::new();
        let mut i = 0usize;
        while i + 3 < n {
            let is_fn = bytes[i..].starts_with(b"fn")
                && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
                && bytes[i + 2].is_ascii_whitespace();
            if !is_fn {
                i += 1;
                continue;
            }
            let fn_start = i;
            let mut j = i + 2;
            while j < n && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let name_start = j;
            while j < n && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j == name_start {
                i = j;
                continue;
            }
            let name = code[name_start..j].to_owned();
            // Skip optional generic parameter list `<...>` before `(`.
            while j < n && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < n && bytes[j] == b'<' {
                let mut angle = 1usize;
                j += 1;
                while j < n && angle > 0 {
                    if bytes[j] == b'<' {
                        angle += 1;
                    } else if bytes[j] == b'>' {
                        angle -= 1;
                    }
                    j += 1;
                }
            }
            while j < n && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= n || bytes[j] != b'(' {
                i = j;
                continue;
            }
            let mut paren = 1usize;
            j += 1;
            while j < n && paren > 0 {
                if bytes[j] == b'(' {
                    paren += 1;
                } else if bytes[j] == b')' {
                    paren -= 1;
                }
                j += 1;
            }
            while j < n && bytes[j] != b'{' && bytes[j] != b';' {
                j += 1;
            }
            if j < n && bytes[j] == b'{' {
                let mut brace = 1usize;
                j += 1;
                while j < n && brace > 0 {
                    if bytes[j] == b'{' {
                        brace += 1;
                    } else if bytes[j] == b'}' {
                        brace -= 1;
                    }
                    j += 1;
                }
                fns.push((name, code[fn_start..j].to_owned()));
            }
            i = fn_start + 3;
        }
        fns
    }

    fn hook_source_files() -> Vec<(String, PathBuf)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut out = vec![("hook.rs".to_owned(), root.join("hook.rs"))];
        let mut todo = vec![root.join("hook")];
        while let Some(dir) = todo.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    todo.push(path);
                } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                    let rel = path
                        .strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    if rel.ends_with("/tests.rs") || rel == "hook/turn_walk.rs" {
                        continue;
                    }
                    out.push((rel, path));
                }
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Guard: ONE function (`turn_walk::walk_turn_inputs`) decides, from the open mark and the log
    /// alone, where a turn's stretch begins, which inputs it took in, and where a later ask cuts
    /// it. Enumerates every non-test site in `hosts/node/src/hook.rs` and `hosts/node/src/hook/`
    /// that reads log inputs or compares asks and fails if any unlisted site touches them, any
    /// forbidden duplicate walker reappears, or any decision site decides without the function.
    ///
    /// Break: in `hosts/node/src/hook/closing.rs`, `Transcript::stretch_and_cut_at`, replace
    /// `turn_walk::walk_turn_inputs(open, self, &scan, next, None).into_cut_stretch()` with a
    /// direct scan over `scan.inputs` or `open.went_on` (or reintroduce `consume_went_on` in
    /// `hosts/node/src/hook/exchange.rs`).
    #[test]
    fn one_function_decides_which_inputs_are_a_turns_own() {
        const WATCHED_TOKENS: &[&str] = &[
            "transcript_scan",
            "transcript_inputs",
            "parse_user_ask",
            "raw_user_text",
            "scan_transcript",
            "user_ask_text",
            "host_wrote_user",
            "unwrapped_command",
            "wrapped_command",
            "is_injected",
            "INJECTED_PREFIXES",
            "AskDigest::of",
            "asks_digest",
            "contradicts_ask",
            "accepts_input",
            "consume_went_on",
            "went_on",
            "begins_in",
            "same_session_and_ask",
            "stretch_and_cut_at",
            "find_own_ask_end",
            "first_of",
            "walk_turn_inputs",
            "words_allow_plain",
            "may_book_without_turn",
            "tie_by_place",
            "opening_words_contradict",
            "exchange::asks",
        ];

        const FORBIDDEN_DUPLICATES: &[&str] = &[
            "consume_went_on",
            "find_own_ask_end",
            "first_of",
            "tie_by_place",
            "opening_words_contradict",
            "exchange::asks",
            "contradicts_ask",
            "accepts_input",
            "transcript_inputs",
        ];

        // Closed list of EVERY non-test function outside `turn_walk.rs` that reads log inputs or
        // compares/handles asks, together with the token(s) each decision site MUST call.
        const ALLOWED_SITES: &[(&str, &str, &[&str])] = &[
            // hook.rs: sessionless mark & room-turn helpers (never read transcript logs)
            ("hook.rs", "doors_taken", &[]),
            ("hook.rs", "asks_digest", &[]),
            ("hook.rs", "sessionless_mark", &[]),
            ("hook.rs", "close_sessionless_in", &[]),
            ("hook.rs", "noted_without_turn", &[]),
            ("hook.rs", "own_turn", &[]),
            // hook/closing.rs: log scan + decision sites delegating to `walk_turn_inputs`
            ("hook/closing.rs", "scan", &["scan_transcript_bytes"]),
            (
                "hook/closing.rs",
                "stretch_and_cut_at",
                &["walk_turn_inputs"],
            ),
            (
                "hook/closing.rs",
                "said_until_it_died",
                &["walk_turn_inputs"],
            ),
            // hook/ending.rs: unmatched-end booking gate asks `turn_walk` via `EndMatcher`
            (
                "hook/ending.rs",
                "end_recording",
                &["may_book_without_turn"],
            ),
            // hook/exchange.rs: ONE user-ask row reader + went-on slice delegating to `walk_turn_inputs`
            (
                "hook/exchange.rs",
                "parse_user_ask",
                &["user_ask_text", "host_wrote_user_map"],
            ),
            ("hook/exchange.rs", "raw_user_text", &[]),
            (
                "hook/exchange.rs",
                "scan_transcript_bytes",
                &["parse_user_ask"],
            ),
            (
                "hook/exchange.rs",
                "scan_transcript_file",
                &["scan_transcript_bytes"],
            ),
            (
                "hook/exchange.rs",
                "said_since_its_first_ask",
                &["walk_turn_inputs"],
            ),
            ("hook/exchange.rs", "event", &["scan_transcript_file"]),
            ("hook/exchange.rs", "transcript", &["transcript_scan"]),
            ("hook/exchange.rs", "read_lines", &["parse_user_ask"]),
            // hook/resumed.rs: digest types, mark I/O, room-turn matcher, and decision sites
            ("hook/resumed.rs", "of", &[]),
            ("hook/resumed.rs", "is_promptless", &[]),
            ("hook/resumed.rs", "digest_str", &[]),
            ("hook/resumed.rs", "parse", &[]),
            ("hook/resumed.rs", "begins_in", &[]),
            ("hook/resumed.rs", "tie", &["walk_turn_inputs"]),
            (
                "hook/resumed.rs",
                "new",
                &["may_book_without_turn", ".tie("],
            ),
            ("hook/resumed.rs", "may_book_without_turn", &[]),
            ("hook/resumed.rs", "matches_turn", &[]),
            ("hook/resumed.rs", "run_start", &[]),
            ("hook/resumed.rs", "open_turn", &[]),
            (
                "hook/resumed.rs",
                "record_cut_before_end",
                &["walk_turn_inputs"],
            ),
            ("hook/resumed.rs", "same_session_and_ask", &[]),
            (
                "hook/resumed.rs",
                "handed_from_event",
                &["scan_transcript_file"],
            ),
            ("hook/resumed.rs", "interrupted_file", &[]),
            ("hook/resumed.rs", "persist_cut", &[]),
            ("hook/resumed.rs", "opened_by_record", &[]),
            (
                "hook/resumed.rs",
                "reconcile_prior_opening",
                &["stretch_and_cut_at"],
            ),
        ];

        let mut seen = BTreeSet::new();
        for (rel, path) in hook_source_files() {
            let src = std::fs::read_to_string(&path).unwrap();
            let code = non_test_code(&src);
            for dup in FORBIDDEN_DUPLICATES {
                assert!(
                    !code.contains(dup),
                    "{rel} contains forbidden duplicate walker token `{dup}`"
                );
            }
            for (fn_name, body) in functions_in(&code) {
                let hits: Vec<&str> = WATCHED_TOKENS
                    .iter()
                    .copied()
                    .filter(|t| body.contains(t))
                    .collect();
                if hits.is_empty() {
                    continue;
                }
                let allowed = ALLOWED_SITES
                    .iter()
                    .find(|(f, n, _)| *f == rel && *n == fn_name);
                let Some((_, _, required)) = allowed else {
                    panic!(
                        "unlisted site {rel}::{fn_name} touches log inputs or ask comparisons                          ({hits:?}) -- route it through turn_walk::walk_turn_inputs and list it"
                    );
                };
                seen.insert((rel.clone(), fn_name.clone()));
                for req in *required {
                    assert!(
                        body.contains(req),
                        "site {rel}::{fn_name} must call `{req}` instead of deciding on its own"
                    );
                }
                if rel == "hook/exchange.rs" && fn_name == "read_lines" {
                    for forbidden in ["AskDigest", "went_on", "consume_went_on"] {
                        assert!(
                            !body.contains(forbidden),
                            "hook/exchange.rs::read_lines must not decide ask ownership (`{forbidden}`)"
                        );
                    }
                }
            }
        }
        for (file, func, _) in ALLOWED_SITES {
            assert!(
                seen.contains(&((*file).to_owned(), (*func).to_owned())),
                "listed site {file}::{func} was not found in non-test hook source"
            );
        }
    }

    /// Guard (Design 02:51 1c & K2): the hook reader and `pack-source-import`'s Claude Code
    /// decoder share ONE knowledge (`pack_source_import::history::claude_code`), agree on every
    /// fixture row (command wrappers, host-injected rows, host-written flags, unknown wrappers,
    /// ordinary prose), and no second wrapper parser exists in `hosts/node/src/hook*`.
    ///
    /// Break: in `hosts/node/src/hook/exchange.rs`, `parse_user_ask`, replace
    /// `claude_code::user_ask_text(&s)` with `Some(s)` (or add a local `<command-name>` parser in
    /// `hosts/node/src/hook/exchange.rs`).
    #[test]
    fn the_hook_reader_and_the_import_agree_on_a_harness_written_ask() {
        let row = |uuid: &str, content: serde_json::Value| {
            json!({
                "type": "user",
                "uuid": uuid,
                "sessionId": "s-agree",
                "message": {"role": "user", "content": content}
            })
        };

        // 1. Wrapped command with args: BOTH hook reader and import produce "/mend the gate".
        let with_args = row(
            "u-args",
            json!(
                "<command-message>mend</command-message>\n<command-name>/mend</command-name>\n<command-args>the gate</command-args>"
            ),
        );
        // 2. Wrapped command without args: hook reader produces "/mend" via the shared
        //    `claude_code::wrapped_command` parser; import skips no-arg commands by design.
        let bare_cmd = row("u-bare", json!("<command-name>/mend</command-name>"));
        let empty_args = row(
            "u-empty-args",
            json!("<command-name>/mend</command-name>\n<command-args>   </command-args>"),
        );
        // 3. Multi-block text array carrying a wrapped command.
        let array_cmd = row(
            "u-arr",
            json!([
                {"type": "text", "text": "<command-name>/mend</command-name>"},
                {"type": "text", "text": "<command-args>the latch</command-args>"}
            ]),
        );
        // 4. Every host-injected prefix from INJECTED_PREFIXES (K2): BOTH skip all of them.
        let injected_rows = [
            row(
                "u-inj-task",
                json!(
                    "<task-notification><task-id>t1</task-id><status>completed</status></task-notification>"
                ),
            ),
            row(
                "u-inj-task-cmd",
                json!(
                    "<task-notification>ran <command-name>/mend</command-name> earlier</task-notification>"
                ),
            ),
            row(
                "u-inj-int",
                json!("[Request interrupted by user for tool use]"),
            ),
            row(
                "u-inj-rem",
                json!("<system-reminder>follow the rules</system-reminder>"),
            ),
            row(
                "u-inj-local",
                json!("<local-command-stdout>ok</local-command-stdout>"),
            ),
            row("u-inj-bash", json!("<bash-stdout>done</bash-stdout>")),
            row(
                "u-inj-hook",
                json!("<user-prompt-submit-hook>note</user-prompt-submit-hook>"),
            ),
            row(
                "u-inj-caveat",
                json!("Caveat: The messages below were generated locally."),
            ),
        ];
        // 5. Host-written metadata flags / non-human origin: BOTH skip all of them.
        let flagged_rows = [
            json!({"type": "user", "uuid": "u-meta", "sessionId": "s-agree", "isMeta": true, "message": {"role": "user", "content": "meta text"}}),
            json!({"type": "user", "uuid": "u-compact", "sessionId": "s-agree", "isCompactSummary": true, "message": {"role": "user", "content": "summary"}}),
            json!({"type": "user", "uuid": "u-vis", "sessionId": "s-agree", "isVisibleInTranscriptOnly": true, "message": {"role": "user", "content": "ui only"}}),
            json!({"type": "user", "uuid": "u-origin", "sessionId": "s-agree", "origin": {"kind": "task-notification"}, "message": {"role": "user", "content": "not human"}}),
        ];
        // 6. Unknown wrapper NOT on the closed list: BOTH keep it verbatim.
        let unknown = row("u-unk", json!("<other-wrapper>/mend</other-wrapper>"));
        // 7. Ordinary prose mentioning `<command-name>` in the middle: BOTH keep it verbatim.
        let prose = row(
            "u-prose",
            json!("please explain <command-name>/mend</command-name>"),
        );

        let mut all = vec![with_args, bare_cmd, empty_args, array_cmd];
        all.extend(injected_rows);
        all.extend(flagged_rows);
        all.push(unknown);
        all.push(prose);
        let jsonl = all
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";

        let scan = exchange::scan_transcript_bytes(jsonl.as_bytes()).unwrap();
        let hook_asks: Vec<&str> = scan
            .inputs
            .iter()
            .filter_map(|i| i.asked.as_deref())
            .collect();
        assert_eq!(
            hook_asks,
            vec![
                "/mend the gate",
                "/mend",
                "/mend",
                "/mend the latch",
                "<other-wrapper>/mend</other-wrapper>",
                "please explain <command-name>/mend</command-name>",
            ],
            "hook reader must unwrap closed command forms, drop injected/flagged rows, and keep unknown wrappers verbatim"
        );

        let imported = decode_claude_code_log(
            &jsonl,
            &HistoryFile {
                stem: "s-agree".into(),
                parent: None,
            },
            MAX_RECORD_BYTES,
        );
        let import_asks: Vec<&str> = imported
            .iter()
            .flat_map(|c| &c.messages)
            .filter(|m| m.role == HistoryRole::User)
            .map(|m| m.text.as_str())
            .collect();
        // Import skips no-arg slash commands (`/mend`) by design and agrees on every other ask.
        assert_eq!(
            import_asks,
            vec![
                "/mend the gate",
                "/mend the latch",
                "<other-wrapper>/mend</other-wrapper>",
                "please explain <command-name>/mend</command-name>",
            ]
        );
        assert_eq!(
            claude_code::wrapped_command("<command-name>/mend</command-name>"),
            Some(("/mend", None))
        );

        // Structural guard: no second command-wrapper or injected-prefix parser in `hosts/node/src/hook*`.
        let exchange_src = non_test_code(
            &std::fs::read_to_string(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("src/hook/exchange.rs"),
            )
            .unwrap(),
        );
        assert!(
            exchange_src.contains("claude_code::user_ask_text")
                && exchange_src.contains("claude_code::host_wrote_user_map"),
            "hook/exchange.rs must call pack_source_import::history::claude_code directly"
        );
        for (rel, path) in hook_source_files() {
            let raw = std::fs::read_to_string(&path).unwrap();
            let shipped = strip_cfg_test_items(&raw);
            for tag in [
                "<command-name>",
                "<command-args>",
                "<task-notification",
                "[Request interrupted by user",
            ] {
                assert!(
                    !shipped.contains(tag),
                    "{rel} must not hold a second wrapper/injected parser containing {tag:?}"
                );
            }
        }
    }

    /// Verifies bidirectional compatibility of the `went on log <bytes> <path>` mark line:
    /// - New program reads both new marks (with `went on log `) and older marks (without it).
    /// - Every `went on log ` line starts with `went on `, so an older program's `is_mark_meta`
    ///   classifies it as metadata and its `BoundAsk::parse` ignores it cleanly while preserving
    ///   the preceding `went on <digest>` and every other mark field.
    #[test]
    fn went_on_log_mark_format_is_compatible_both_ways() {
        let d_open = BoundAsk::of("mend the gate").digest_str();
        let d_go = BoundAsk::of("go on").digest_str();
        let d_door = BoundAsk::of("").digest_str();
        let new_mark_text = format!(
            "s-compat\n12345\n99/1\nmachine h 1\nharness 99/1\nroom r1\nturn t1\nasks {d_open}\nlog 10 /tmp/s.jsonl\nwent on {d_go}\nwent on log 120 /tmp/s.jsonl\nwent on {d_door}\n"
        );
        let parsed = OpenMark::parse(&new_mark_text).unwrap();
        assert_eq!(parsed.went_on.len(), 2);
        assert_eq!(parsed.went_on[0].ask, BoundAsk::of("go on"));
        assert_eq!(
            parsed.went_on[0].log,
            Transcript::marked("120 /tmp/s.jsonl")
        );
        assert_eq!(parsed.went_on[1].ask, BoundAsk::Promptless);
        assert_eq!(parsed.went_on[1].log, None);

        // Simulate an older program reading `new_mark_text`: every `went on log ` line is
        // metadata (`is_mark_meta`) and `BoundAsk::parse` rejects `"log 120 /tmp/s.jsonl"` while
        // keeping both `went on <digest>` lines intact.
        let mut older_went_on = Vec::new();
        for line in new_mark_text.lines().map(str::trim) {
            if line.starts_with("went on log ") {
                assert!(is_mark_meta(line));
            }
            if let Some(rest) = line.strip_prefix("went on ") {
                older_went_on.extend(BoundAsk::parse(rest));
            }
        }
        assert_eq!(
            older_went_on,
            vec![BoundAsk::of("go on"), BoundAsk::Promptless]
        );

        // Older mark (no `went on log ` line) read by the new program:
        let old_mark_text = format!(
            "s-compat\n12345\n99/1\nmachine h 1\nharness 99/1\nroom r1\nturn t1\nasks {d_open}\nlog 10 /tmp/s.jsonl\nwent on {d_go}\n"
        );
        let parsed_old = OpenMark::parse(&old_mark_text).unwrap();
        assert_eq!(
            parsed_old.went_on,
            vec![WentOn {
                ask: BoundAsk::of("go on"),
                log: None
            }]
        );
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(512))]

        /// Law of `walk_turn_inputs` (Design 02:05 a-d, 02:51 2a-2c, 05:10 d1-d4):
        /// Generates 0 to 3 goes-ons (each placed or unplaced, named or promptless, in every
        /// order) with 0 to 2 unclaimed inputs (plus optional input before `begins`), and checks
        /// the walker's `own_inputs`, `cut`, `contradicted`, `stretch`, and `end_tie` against an
        /// independent plain-Rust implementation of d1-d3 inside this test (calling none of the
        /// walker's helpers).
        #[test]
        fn walk_turn_inputs_law_holds_across_placed_unplaced_and_unread_shapes(
            begins_offset in 10u64..100u64,
            before_count in 0usize..=1usize,
            has_opening_place in proptest::bool::ANY,
            opening_matches in proptest::bool::ANY,
            goes_on_specs in proptest::collection::vec(
                (proptest::bool::ANY, 0u8..4u8, 0usize..8usize, proptest::bool::ANY),
                0..=3,
            ),
            mid_asks in proptest::collection::vec(0u8..3u8, 0..=3),
            tail_unclaimed in 0usize..=2usize,
            unread_set in proptest::bool::ANY,
        ) {
            let path = "/tmp/walk-law.jsonl";
            let far_name = "walk-law.jsonl";
            let open_ask = "mend the gate";
            let wrong_ask = "paint the fence";
            let word_for = |kind: u8| match kind {
                0 => "go on",
                1 => "next",
                _ => wrong_ask,
            };

            let first = before_count;
            let begins = if before_count == 0 {
                begins_offset
            } else {
                100 + begins_offset
            };
            let mut inputs = Vec::new();
            if before_count == 1 {
                inputs.push(TranscriptInput {
                    row: 0,
                    end: 20,
                    asked: Some("earlier".into()),
                    image_only: false,
                    timestamp_ms: Some(500),
                });
            }
            inputs.push(TranscriptInput {
                row: begins,
                end: begins + 20,
                asked: Some(if opening_matches { open_ask } else { wrong_ask }.into()),
                image_only: false,
                timestamp_ms: Some(1_000),
            });
            for (k, &ask_kind) in mid_asks.iter().enumerate() {
                let row = begins + 100 * (k as u64 + 1);
                inputs.push(TranscriptInput {
                    row,
                    end: row + 20,
                    asked: Some(word_for(ask_kind).into()),
                    image_only: false,
                    timestamp_ms: Some(2_000 + (k as u64) * 1_000),
                });
            }
            for k in 0..tail_unclaimed {
                let idx_after = mid_asks.len() + k;
                let row = begins + 100 * (idx_after as u64 + 1);
                inputs.push(TranscriptInput {
                    row,
                    end: row + 20,
                    asked: Some(wrong_ask.into()),
                    image_only: false,
                    timestamp_ms: Some(2_000 + (idx_after as u64) * 1_000),
                });
            }
            let work_rows: Vec<(u64, Option<u64>)> = inputs
                .iter()
                .map(|inp| (inp.end, inp.timestamp_ms.map(|t| t + 500)))
                .collect();
            let scan_bytes = inputs.last().unwrap().end + 100;
            let scan = TranscriptScan {
                from: 0,
                bytes: scan_bytes,
                inputs,
                work_rows,
            };
            let log = Transcript::marked(&format!("{} {path}", scan.bytes)).unwrap();
            let far_log =
                Transcript::marked(&Transcript::far(far_name, scan.bytes).unwrap().line()).unwrap();

            // Assign monotonic places to placed goes-on marks (including before `first`, at
            // `first`, at or between later inputs, shared places, and unreached places after the
            // last input), mirrored identically for local and far transcripts.
            let max_slot = before_count + 1 + mid_asks.len();
            let mut placed_slots: Vec<usize> = goes_on_specs
                .iter()
                .filter(|(is_placed, _, _, _)| *is_placed)
                .map(|(_, _, seed, _)| seed % (max_slot + 1))
                .collect();
            placed_slots.sort_unstable();
            let mut slot_iter = placed_slots.into_iter();
            let mut prev_assigned_place = 0u64;
            let mut went_on = Vec::with_capacity(goes_on_specs.len());
            let mut went_on_far = Vec::with_capacity(goes_on_specs.len());
            for &(is_placed, ask_kind, _, before_row) in &goes_on_specs {
                let ask = match ask_kind {
                    0 => BoundAsk::Promptless,
                    1 => BoundAsk::of("go on"),
                    2 => BoundAsk::of("next"),
                    _ => BoundAsk::of("wrong"),
                };
                let (w_log, w_far) = if is_placed {
                    let slot = slot_iter.next().unwrap();
                    let raw_place = if slot < scan.inputs.len() {
                        let row = scan.inputs[slot].row;
                        if before_row && slot > 0 {
                            row - 40
                        } else {
                            row
                        }
                    } else {
                        scan.inputs.last().unwrap().end + 50
                    };
                    let place = raw_place.max(prev_assigned_place);
                    prev_assigned_place = place;
                    (
                        Some(Transcript::marked(&format!("{place} {path}")).unwrap()),
                        Some(
                            Transcript::marked(&Transcript::far(far_name, place).unwrap().line())
                                .unwrap(),
                        ),
                    )
                } else {
                    (None, None)
                };
                went_on.push(WentOn {
                    ask: ask.clone(),
                    log: w_log,
                });
                went_on_far.push(WentOn { ask, log: w_far });
            }

            // Independent copy of Design 05:10 d1-d3 written in plain lines here (calling none of
            // the walker's helpers):
            // - d1: a placed goes-on's own input is the first input at or after its place (clamped
            //   up to `first` when at or before the turn's first input); several marks may share
            //   one input.
            // - d2: an unplaced goes-on takes at most one input (`last_own + 1`), only when it
            //   lies before the next placed goes-on's place (and not before an earlier placed
            //   goes-on's place); else it has none and changes nothing.
            // - d3: a named goes-on refuses a contradicting input at its own input only (at `first`
            //   it refuses the turn; at `> first` it cuts); any input after `first` that is
            //   nobody's own cuts; nothing after a cut is own.
            let mut claimed = vec![false; scan.inputs.len()];
            let mut refused = vec![false; scan.inputs.len()];
            claimed[first] = true;
            let mut last_own = first;
            let mut prev_place: Option<u64> = None;
            for (j, w) in went_on.iter().enumerate() {
                if let Some(w_log) = &w.log {
                    let place = w_log.bytes();
                    prev_place = Some(prev_place.map_or(place, |p| p.max(place)));
                    if let Some(raw) = scan.inputs.iter().position(|inp| inp.row >= place) {
                        let own = raw.max(first);
                        claimed[own] = true;
                        if let BoundAsk::Named(expected) = &w.ask
                            && AskDigest::of(scan.inputs[own].asked.as_deref().unwrap_or(""))
                                != *expected
                        {
                            refused[own] = true;
                        }
                        last_own = last_own.max(own);
                    }
                } else {
                    let cand = last_own + 1;
                    let next_place = went_on[j + 1..]
                        .iter()
                        .find_map(|later| later.log.as_ref().map(Transcript::bytes));
                    if let Some(inp) = scan.inputs.get(cand)
                        && prev_place.is_none_or(|pp| inp.row >= pp)
                        && next_place.is_none_or(|np| inp.row < np)
                    {
                        claimed[cand] = true;
                        if let BoundAsk::Named(expected) = &w.ask
                            && AskDigest::of(inp.asked.as_deref().unwrap_or("")) != *expected
                        {
                            refused[cand] = true;
                        }
                        last_own = cand;
                    }
                }
            }
            let mut expected_own = vec![first];
            let mut expected_cut: Option<usize> = None;
            for idx in (first + 1)..scan.inputs.len() {
                if !claimed[idx] || refused[idx] {
                    expected_cut = Some(idx);
                    break;
                }
                expected_own.push(idx);
            }
            let expected_first_refused = !opening_matches || refused[first];

            let mark = OpenMark {
                session: "s".into(),
                place: None,
                room: Some("r1".into()),
                turn: Some("t1".into()),
                asks: Some(BoundAsk::of(open_ask)),
                took: Vec::new(),
                log: has_opening_place
                    .then(|| Transcript::marked(&format!("{begins} {path}")).unwrap()),
                cut: None,
                booked: BTreeSet::new(),
                went_on,
            };
            let mark_far = OpenMark {
                log: has_opening_place.then(|| {
                    Transcript::marked(&Transcript::far(far_name, begins).unwrap().line()).unwrap()
                }),
                went_on: went_on_far,
                ..mark.clone()
            };
            let last_asked = scan.inputs.last().and_then(|inp| inp.asked.clone());
            let handed_clean = Handed {
                asked: last_asked.clone(),
                session: Some("s".into()),
                transcript: Some(log.clone()),
                transcript_scan: Some(scan.clone()),
                ..Handed::default()
            };
            let handed_unread = Handed {
                asked: last_asked.clone(),
                session: Some("s".into()),
                unread: unread_set.then(|| "SessionEnd: interrupted".into()),
                transcript: Some(log.clone()),
                transcript_scan: Some(scan.clone()),
                ..Handed::default()
            };
            let handed_far_clean = Handed {
                asked: last_asked.clone(),
                session: Some("s".into()),
                transcript: Some(far_log.clone()),
                transcript_scan: Some(scan.clone()),
                ..Handed::default()
            };
            let handed_far_unread = Handed {
                asked: last_asked,
                session: Some("s".into()),
                unread: unread_set.then(|| "SessionEnd: interrupted".into()),
                transcript: Some(far_log.clone()),
                transcript_scan: Some(scan.clone()),
                ..Handed::default()
            };

            let walk = walk_turn_inputs(&mark, &log, &scan, None, None);
            let walk_far = walk_turn_inputs(&mark_far, &far_log, &scan, None, None);
            let tie_clean = mark.tie(&handed_clean, Some("r1"));
            let tie_unread = mark.tie(&handed_unread, Some("r1"));
            let tie_far_clean = mark_far.tie(&handed_far_clean, Some("r1"));
            let tie_far_unread = mark_far.tie(&handed_far_unread, Some("r1"));
            // Row 4 law (d): far equals local across every placed, unplaced, and unread shape,
            // never cross-matches local, and never builds a local disk Stretch.
            proptest::prop_assert_eq!(&walk_far, &walk);
            proptest::prop_assert_eq!(tie_far_clean, tie_clean);
            proptest::prop_assert_eq!(tie_far_unread, tie_unread);
            proptest::prop_assert!(far_log.local_stretch(LogRange::new(0, scan.bytes)).is_none());
            proptest::prop_assert!(mark_far.begins_in(&log).is_none());
            proptest::prop_assert!(mark.begins_in(&far_log).is_none());
            // Finding 1 law: unread NEVER changes tie when the log was read.
            proptest::prop_assert_eq!(tie_clean, tie_unread);
            proptest::prop_assert_eq!(tie_far_clean, tie_far_unread);

            if !has_opening_place {
                // Design 02:51 2b: without an opening place, tie NEVER returns CutsOpen.
                proptest::prop_assert_ne!(tie_clean, EndTie::CutsOpen);
                if expected_first_refused {
                    proptest::prop_assert_eq!(walk, TurnWalk::NoPlace);
                } else {
                    let TurnWalk::FoundWithoutPlace(found) = walk else {
                        proptest::prop_assert!(
                            false,
                            "expected FoundWithoutPlace, got {walk:?}"
                        );
                        unreachable!();
                    };
                    proptest::prop_assert_eq!(found.own_inputs, expected_own);
                    proptest::prop_assert_eq!(found.cut.is_some(), expected_cut.is_some());
                    if let Some(ci) = expected_cut {
                        let cut = found.cut.as_ref().unwrap();
                        proptest::prop_assert_eq!(
                            &cut.by,
                            &AskDigest::of(scan.inputs[ci].asked.as_deref().unwrap())
                        );
                        proptest::prop_assert_eq!(
                            cut.at,
                            CutMoment::At(scan.inputs[ci].timestamp_ms.unwrap() - 1)
                        );
                        proptest::prop_assert_eq!(
                            found.range,
                            LogRange::new(scan.inputs[first].end, scan.inputs[ci].row)
                        );
                    } else {
                        proptest::prop_assert_eq!(
                            found.range,
                            LogRange::new(scan.inputs[first].end, scan.bytes)
                        );
                    }
                }
                return Ok(());
            }

            let TurnWalk::ByPlace(PlacedWalk::AtPlace {
                own_inputs,
                contradicted,
                cut,
                range,
                ..
            }) = walk
            else {
                proptest::prop_assert!(false, "expected PlacedWalk::AtPlace, got {walk:?}");
                unreachable!();
            };
            proptest::prop_assert_eq!(&own_inputs, &expected_own);
            proptest::prop_assert_eq!(contradicted.is_some(), expected_first_refused);
            proptest::prop_assert_eq!(cut.is_some(), expected_cut.is_some());
            if let Some(ci) = expected_cut {
                let c = cut.as_ref().unwrap();
                proptest::prop_assert_eq!(
                    &c.by,
                    &AskDigest::of(scan.inputs[ci].asked.as_deref().unwrap())
                );
                proptest::prop_assert_eq!(
                    c.at,
                    CutMoment::At(scan.inputs[ci].timestamp_ms.unwrap() - 1)
                );
            }
            let expected_range = if expected_first_refused {
                LogRange::new(begins, scan.inputs[first].row)
            } else if let Some(ci) = expected_cut {
                LogRange::new(scan.inputs[first].end, scan.inputs[ci].row)
            } else {
                LogRange::new(scan.inputs[first].end, scan.bytes)
            };
            proptest::prop_assert_eq!(range, expected_range);

            if expected_cut.is_some() {
                proptest::prop_assert_eq!(tie_clean, EndTie::CutsOpen);
            } else if expected_first_refused {
                proptest::prop_assert_eq!(tie_clean, EndTie::OwnTurnOnly);
            } else {
                proptest::prop_assert_eq!(tie_clean, EndTie::CompletesOpen);
            }

            // Design 05:10 d4 (F3): an explicit event ask not among the turn's own inputs NEVER
            // completes the turn.
            let handed_unrelated = Handed {
                asked: Some("unrelated ask".into()),
                session: Some("s".into()),
                transcript: Some(log),
                transcript_scan: Some(scan.clone()),
                ..Handed::default()
            };
            let handed_far_unrelated = Handed {
                asked: Some("unrelated ask".into()),
                session: Some("s".into()),
                transcript: Some(far_log),
                transcript_scan: Some(scan),
                ..Handed::default()
            };
            let tie_unrelated = mark.tie(&handed_unrelated, Some("r1"));
            let tie_far_unrelated = mark_far.tie(&handed_far_unrelated, Some("r1"));
            proptest::prop_assert_eq!(tie_far_unrelated, tie_unrelated);
            proptest::prop_assert_ne!(tie_unrelated, EndTie::CompletesOpen);
            if expected_cut.is_none() {
                proptest::prop_assert_eq!(tie_unrelated, EndTie::OwnTurnOnly);
            }
        }
    }

    proptest::proptest! {
        /// Law for F2 & F3 (updated to Design 05:10 d1-d4):
        /// - A placed `went_on` targeting an input is judged by its place even when preceded by
        ///   unplaced `went_on` entries: a contradicting input at its own input cuts (d3), while
        ///   matching placed entries never cut.
        /// - An explicit `event_asked` that is not among the turn's own inputs in the log NEVER
        ///   completes the turn (d4/F3), even when `open.asks` or `open.went_on` is
        ///   `BoundAsk::Promptless`.
        #[test]
        fn mixed_placed_unplaced_goes_on_and_event_asked_against_own_inputs_hold(
            unplaced_before in 0usize..3usize,
            placed_count in 1usize..4usize,
            last_placed_contradicts in proptest::bool::ANY,
            promptless_opening in proptest::bool::ANY,
            promptless_goes_on in proptest::bool::ANY,
            unrelated_event_ask in proptest::bool::ANY,
        ) {
            let path = "/tmp/walk-f2-f3.jsonl";
            let open_ask = "paint the fence";
            let resume_ask = "go on";
            let wrong_ask = "sweep the hall";
            let late_ask = "mend the gate";

            let mut inputs = vec![TranscriptInput {
                row: 0,
                end: 20,
                asked: Some(open_ask.into()),
                image_only: false,
                timestamp_ms: Some(1_000),
            }];
            let mut went_on: Vec<WentOn> = (0..unplaced_before)
                .map(|_| WentOn {
                    ask: BoundAsk::Promptless,
                    log: None,
                })
                .collect();

            let mut pos = 100u64;
            for k in 0..placed_count {
                let is_last = k + 1 == placed_count;
                let text = if is_last && last_placed_contradicts {
                    wrong_ask
                } else {
                    resume_ask
                };
                inputs.push(TranscriptInput {
                    row: pos,
                    end: pos + 20,
                    asked: Some(text.into()),
                    image_only: false,
                    timestamp_ms: Some(2_000 + (k as u64) * 1_000),
                });
                went_on.push(WentOn {
                    ask: if is_last && last_placed_contradicts {
                        BoundAsk::of(resume_ask)
                    } else if promptless_goes_on {
                        BoundAsk::Promptless
                    } else {
                        BoundAsk::of(resume_ask)
                    },
                    log: Some(Transcript::marked(&format!("{pos} {path}")).unwrap()),
                });
                pos += 100;
            }
            let scan = TranscriptScan {
                from: 0,
                bytes: pos,
                inputs,
                work_rows: Vec::new(),
            };
            let log = Transcript::marked(&format!("{} {path}", scan.bytes)).unwrap();
            let mark = OpenMark {
                session: "s".into(),
                place: None,
                room: Some("r1".into()),
                turn: Some("t1".into()),
                asks: Some(if promptless_opening {
                    BoundAsk::Promptless
                } else {
                    BoundAsk::of(open_ask)
                }),
                took: Vec::new(),
                log: Some(Transcript::marked(&format!("0 {path}")).unwrap()),
                cut: None,
                booked: BTreeSet::new(),
                went_on,
            };
            let event_asked = if unrelated_event_ask {
                Some(late_ask.to_owned())
            } else {
                Some(open_ask.to_owned())
            };
            let handed = Handed {
                asked: event_asked,
                session: Some("s".into()),
                transcript: Some(log),
                transcript_scan: Some(scan),
                ..Handed::default()
            };
            let tie = mark.tie(&handed, Some("r1"));
            if last_placed_contradicts {
                proptest::prop_assert_eq!(tie, EndTie::CutsOpen);
            } else if unrelated_event_ask {
                proptest::prop_assert_eq!(tie, EndTie::OwnTurnOnly);
            } else {
                proptest::prop_assert_eq!(tie, EndTie::CompletesOpen);
            }
        }

        /// Row 5 law: a carried far stretch starting at or before the opening mark's place agrees
        /// with walking the whole log (same tie, cut range, cut moment, and first input row); a
        /// stretch starting strictly after the mark's place has no place (falls back to Rule C,
        /// never cuts, yields no cut range or first input).
        #[test]
        fn walk_turn_inputs_stretch_agrees_with_whole_log_and_rejects_after_place(
            begins_offset in 40u64..120u64,
            opening_matches in proptest::bool::ANY,
            goes_on_specs in proptest::collection::vec(
                (proptest::bool::ANY, 0u8..4u8, 0usize..6usize),
                0..=3,
            ),
            mid_asks in proptest::collection::vec(0u8..3u8, 0..=2),
            tail_unclaimed in 0usize..=2usize,
            stretch_at_exact_begins in proptest::bool::ANY,
            after_delta in 1u64..40u64,
        ) {
            let far_name = "stretch-law.jsonl";
            let open_ask = "mend the gate";
            let wrong_ask = "paint the fence";
            let word_for = |kind: u8| match kind {
                0 => "go on",
                1 => "next",
                _ => wrong_ask,
            };

            let begins = 100 + begins_offset;
            let mut inputs = vec![
                TranscriptInput {
                    row: 0,
                    end: 20,
                    asked: Some("earlier".into()),
                    image_only: false,
                    timestamp_ms: Some(500),
                },
                TranscriptInput {
                    row: begins,
                    end: begins + 20,
                    asked: Some(if opening_matches { open_ask } else { wrong_ask }.into()),
                    image_only: false,
                    timestamp_ms: Some(1_000),
                },
            ];
            for (k, &ask_kind) in mid_asks.iter().enumerate() {
                let row = begins + 100 * (k as u64 + 1);
                inputs.push(TranscriptInput {
                    row,
                    end: row + 20,
                    asked: Some(word_for(ask_kind).into()),
                    image_only: false,
                    timestamp_ms: Some(2_000 + (k as u64) * 1_000),
                });
            }
            for k in 0..tail_unclaimed {
                let idx_after = mid_asks.len() + k;
                let row = begins + 100 * (idx_after as u64 + 1);
                inputs.push(TranscriptInput {
                    row,
                    end: row + 20,
                    asked: Some(wrong_ask.into()),
                    image_only: false,
                    timestamp_ms: Some(2_000 + (idx_after as u64) * 1_000),
                });
            }
            let work_rows: Vec<(u64, Option<u64>)> = inputs
                .iter()
                .map(|inp| (inp.end, inp.timestamp_ms.map(|t| t + 500)))
                .collect();
            let scan_bytes = inputs.last().unwrap().end + 100;
            let whole = TranscriptScan {
                from: 0,
                bytes: scan_bytes,
                inputs: inputs.clone(),
                work_rows: work_rows.clone(),
            };
            let far_log = Transcript::far(far_name, scan_bytes).unwrap();

            let mut prev_place = 0u64;
            let mut went_on = Vec::with_capacity(goes_on_specs.len());
            for &(is_placed, ask_kind, slot_seed) in &goes_on_specs {
                let ask = match ask_kind {
                    0 => BoundAsk::Promptless,
                    1 => BoundAsk::of("go on"),
                    2 => BoundAsk::of("next"),
                    _ => BoundAsk::of("wrong"),
                };
                let w_log = if is_placed {
                    let slot = slot_seed % inputs.len();
                    let place = inputs[slot].row.max(prev_place);
                    prev_place = place;
                    Some(Transcript::far(far_name, place).unwrap())
                } else {
                    None
                };
                went_on.push(WentOn { ask, log: w_log });
            }

            let open = OpenMark {
                session: "s-far".into(),
                place: None,
                room: Some("r1".into()),
                turn: Some("t1".into()),
                asks: Some(BoundAsk::of(open_ask)),
                took: Vec::new(),
                log: Some(Transcript::far(far_name, begins).unwrap()),
                cut: None,
                booked: BTreeSet::new(),
                went_on,
            };
            let last_asked = inputs.last().and_then(|i| i.asked.clone());
            let handed = Handed {
                asked: last_asked.clone(),
                session: Some("s-far".into()),
                transcript: Some(far_log.clone()),
                ..Handed::default()
            };

            let whole_walk = walk_turn_inputs(&open, &far_log, &whole, None, last_asked.as_deref());

            // 1. Stretch starting at or before `begins` agrees identically with walking the whole log.
            let stretch_from = if stretch_at_exact_begins { begins } else { begins - 20 };
            let stretch = TranscriptScan {
                from: stretch_from,
                bytes: scan_bytes,
                inputs: inputs
                    .iter()
                    .filter(|i| i.row >= stretch_from)
                    .cloned()
                    .collect(),
                work_rows: work_rows
                    .iter()
                    .copied()
                    .filter(|&(r, _)| r >= stretch_from)
                    .collect(),
            };
            let stretch_walk =
                walk_turn_inputs(&open, &far_log, &stretch, None, last_asked.as_deref());
            proptest::prop_assert_eq!(
                stretch_walk.end_tie(&open, &handed),
                whole_walk.end_tie(&open, &handed)
            );
            proptest::prop_assert_eq!(
                stretch_walk.first_input_row(&stretch),
                whole_walk.first_input_row(&whole)
            );
            proptest::prop_assert_eq!(stretch_walk.into_cut_range(), whole_walk.into_cut_range());

            // 2. Stretch starting strictly after `begins` yields `NoPlace`: Rule C tie, never cuts.
            let after_from = (begins + after_delta).min(scan_bytes);
            if after_from > begins {
                let after = TranscriptScan {
                    from: after_from,
                    bytes: scan_bytes,
                    inputs: inputs
                        .iter()
                        .filter(|i| i.row >= after_from)
                        .cloned()
                        .collect(),
                    work_rows: work_rows
                        .iter()
                        .copied()
                        .filter(|&(r, _)| r >= after_from)
                        .collect(),
                };
                let after_walk =
                    walk_turn_inputs(&open, &far_log, &after, None, last_asked.as_deref());
                proptest::prop_assert_eq!(after_walk.clone(), TurnWalk::NoPlace);
                let expected_tie = if words_allow_plain(&open, &handed) {
                    EndTie::CompletesOpen
                } else {
                    EndTie::OwnTurnOnly
                };
                proptest::prop_assert_eq!(after_walk.end_tie(&open, &handed), expected_tie);
                proptest::prop_assert_eq!(after_walk.first_input_row(&after), None);
                proptest::prop_assert_eq!(after_walk.into_cut_range(), None);
            }
        }
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(512))]

        /// F2 property law: across every log shape — including `BeforePlace` (asks standing only
        /// before `from`, asks in `[from, begins)`, and trailing assistant work), `AtPlace`,
        /// `NoInputs` at byte 0, non-ask-only prefixes, no opening place, and stretches past
        /// `begins` — a carried stretch never returns `NoInputs` when `from > 0`, agrees with its
        /// whole log on every placed shape with asks (and on `from == 0`), fails closed to
        /// `BeforePlace` on non-ask-only prefixes and to `false` on unmatched `may_book_without_turn`,
        /// and yields `NoPlace` when it starts after `begins` or has no opening place.
        #[test]
        fn a_stretch_and_its_whole_log_are_judged_alike_in_every_shape(
            begins_nonzero in proptest::bool::ANY,
            begins_offset in 40u64..120u64,
            before_count in 0usize..=2usize,
            after_asks in proptest::collection::vec(0u8..3u8, 0..=3),
            has_opening_place in proptest::bool::ANY,
            promptless_opening in proptest::bool::ANY,
            opening_matches in proptest::bool::ANY,
            goes_on_specs in proptest::collection::vec(
                (proptest::bool::ANY, 0u8..4u8, 0usize..6usize),
                0..=3,
            ),
            event_asked_kind in 0u8..4u8,
            stretch_kind in 0u8..4u8,
            (trailing_work, cut_has_ts) in (proptest::bool::ANY, proptest::bool::ANY),
            after_delta in 1u64..40u64,
        ) {
            let far_name = "stretch-all-shapes.jsonl";
            let open_ask = "mend the gate";
            let wrong_ask = "paint the fence";
            let word_for = |kind: u8| match kind {
                0 => "go on",
                1 => "next",
                _ => wrong_ask,
            };

            let begins = if begins_nonzero { 100 + begins_offset } else { 0 };
            let mut inputs = Vec::new();
            if begins_nonzero {
                if before_count >= 1 {
                    inputs.push(TranscriptInput {
                        row: 0,
                        end: 20,
                        asked: Some("earlier".into()),
                        image_only: false,
                        timestamp_ms: Some(400),
                    });
                }
                if before_count >= 2 {
                    inputs.push(TranscriptInput {
                        row: 60,
                        end: 80,
                        asked: Some(if opening_matches { open_ask } else { "earlier" }.into()),
                        image_only: false,
                        timestamp_ms: Some(700),
                    });
                }
            }
            for (k, &ask_kind) in after_asks.iter().enumerate() {
                let row = begins + (k as u64) * 100;
                let asked = if k == 0 {
                    if opening_matches { open_ask } else { wrong_ask }
                } else {
                    word_for(ask_kind)
                };
                inputs.push(TranscriptInput {
                    row,
                    end: row + 20,
                    asked: Some(asked.into()),
                    image_only: false,
                    timestamp_ms: (k == 0 || cut_has_ts).then_some(1_000 + (k as u64) * 1_000),
                });
            }
            let mut work_rows: Vec<(u64, Option<u64>)> = inputs
                .iter()
                .enumerate()
                .map(|(i, inp)| (inp.end, Some(500 + (i as u64) * 1_000)))
                .collect();
            if trailing_work && after_asks.is_empty() {
                work_rows.push((begins + 20, Some(1_500)));
            }
            let scan_bytes = inputs.last().map_or(begins, |i| i.end).max(begins) + 100;
            let whole = TranscriptScan {
                from: 0,
                bytes: scan_bytes,
                inputs: inputs.clone(),
                work_rows: work_rows.clone(),
            };
            let far_log = Transcript::far(far_name, scan_bytes).unwrap();

            let mut prev_place = 0u64;
            let mut went_on = Vec::with_capacity(goes_on_specs.len());
            for &(is_placed, ask_kind, slot_seed) in &goes_on_specs {
                let ask = match ask_kind {
                    0 => BoundAsk::Promptless,
                    1 => BoundAsk::of("go on"),
                    2 => BoundAsk::of("next"),
                    _ => BoundAsk::of("wrong"),
                };
                let w_log = if is_placed {
                    let place = if inputs.is_empty() {
                        begins.max(prev_place)
                    } else {
                        let slot = slot_seed % inputs.len();
                        inputs[slot].row.max(prev_place)
                    };
                    prev_place = place;
                    Some(Transcript::far(far_name, place).unwrap())
                } else {
                    None
                };
                went_on.push(WentOn { ask, log: w_log });
            }

            let open = OpenMark {
                session: "s-shapes".into(),
                place: None,
                room: Some("r1".into()),
                turn: Some("t1".into()),
                asks: Some(if promptless_opening {
                    BoundAsk::Promptless
                } else {
                    BoundAsk::of(open_ask)
                }),
                took: Vec::new(),
                log: has_opening_place.then(|| Transcript::far(far_name, begins).unwrap()),
                cut: None,
                booked: BTreeSet::new(),
                went_on,
            };
            let event_asked = match event_asked_kind {
                0 => None,
                1 => Some(open_ask.to_owned()),
                2 => Some(wrong_ask.to_owned()),
                _ => Some("earlier".to_owned()),
            };
            let stretch_from = if !begins_nonzero {
                0
            } else {
                match stretch_kind {
                    0 => 0,
                    1 => 40,
                    2 => 100,
                    _ => begins,
                }
            };
            let stretch = TranscriptScan {
                from: stretch_from,
                bytes: scan_bytes,
                inputs: inputs
                    .iter()
                    .filter(|i| i.row >= stretch_from)
                    .cloned()
                    .collect(),
                work_rows: work_rows
                    .iter()
                    .copied()
                    .filter(|&(r, _)| r >= stretch_from)
                    .collect(),
            };
            let handed_whole = Handed {
                asked: event_asked.clone(),
                session: Some("s-shapes".into()),
                transcript: Some(far_log.clone()),
                transcript_scan: Some(whole.clone()),
                ..Handed::default()
            };
            let handed_stretch = Handed {
                asked: event_asked.clone(),
                session: Some("s-shapes".into()),
                transcript: Some(far_log.clone()),
                transcript_scan: Some(stretch.clone()),
                ..Handed::default()
            };

            let whole_walk =
                walk_turn_inputs(&open, &far_log, &whole, None, event_asked.as_deref());
            let stretch_walk =
                walk_turn_inputs(&open, &far_log, &stretch, None, event_asked.as_deref());

            if stretch_from > 0 {
                proptest::prop_assert!(
                    !matches!(stretch_walk, TurnWalk::ByPlace(PlacedWalk::NoInputs { .. })),
                    "stretch starting at from={} > 0 must never return NoInputs: {stretch_walk:?}",
                    stretch_from
                );
            }

            if has_opening_place {
                if !whole.inputs.is_empty() || stretch_from == 0 {
                    proptest::prop_assert_eq!(
                        stretch_walk.end_tie(&open, &handed_stretch),
                        whole_walk.end_tie(&open, &handed_whole)
                    );
                    proptest::prop_assert_eq!(
                        stretch_walk.first_input_row(&stretch),
                        whole_walk.first_input_row(&whole)
                    );
                    proptest::prop_assert_eq!(
                        stretch_walk.clone().into_cut_range(),
                        whole_walk.clone().into_cut_range()
                    );
                    if let (
                        TurnWalk::ByPlace(PlacedWalk::AtPlace {
                            cut: s_cut,
                            contradicted_at: s_ca,
                            range: s_range,
                            ..
                        }),
                        TurnWalk::ByPlace(PlacedWalk::AtPlace {
                            cut: w_cut,
                            contradicted_at: w_ca,
                            range: w_range,
                            ..
                        }),
                    ) = (&stretch_walk, &whole_walk)
                    {
                        proptest::prop_assert_eq!(s_cut, w_cut);
                        proptest::prop_assert_eq!(s_ca, w_ca);
                        proptest::prop_assert_eq!(s_range, w_range);
                    }
                    proptest::prop_assert_eq!(
                        may_book_without_turn(Some(&open), &handed_stretch, Some("r1")),
                        may_book_without_turn(Some(&open), &handed_whole, Some("r1"))
                    );
                    if after_asks.is_empty() && !whole.inputs.is_empty() {
                        proptest::prop_assert_eq!(
                            stretch_walk.clone(),
                            TurnWalk::ByPlace(PlacedWalk::BeforePlace {
                                range: LogRange::new(begins, scan_bytes),
                            })
                        );
                        proptest::prop_assert_eq!(
                            stretch_walk.end_tie(&open, &handed_stretch),
                            EndTie::OwnTurnOnly
                        );
                        proptest::prop_assert!(!may_book_without_turn(
                            Some(&open),
                            &handed_stretch,
                            Some("r1")
                        ));
                        if !may_book_without_turn(None, &handed_whole, Some("r1")) {
                            proptest::prop_assert!(!may_book_without_turn(
                                None,
                                &handed_stretch,
                                Some("r1")
                            ));
                        }
                    } else if !after_asks.is_empty() {
                        proptest::prop_assert_eq!(
                            may_book_without_turn(None, &handed_stretch, Some("r1")),
                            may_book_without_turn(None, &handed_whole, Some("r1"))
                        );
                    }
                } else {
                    // Non-ask-only prefix before `stretch_from > 0` with zero asks in the stretch:
                    // fails closed to `BeforePlace` (never `NoInputs`).
                    proptest::prop_assert_eq!(
                        stretch_walk.clone(),
                        TurnWalk::ByPlace(PlacedWalk::BeforePlace {
                            range: LogRange::new(begins, scan_bytes),
                        })
                    );
                    proptest::prop_assert_eq!(
                        stretch_walk.end_tie(&open, &handed_stretch),
                        EndTie::OwnTurnOnly
                    );
                    proptest::prop_assert!(!may_book_without_turn(
                        Some(&open),
                        &handed_stretch,
                        Some("r1")
                    ));
                    proptest::prop_assert_eq!(
                        stretch_walk.first_input_row(&stretch),
                        whole_walk.first_input_row(&whole)
                    );
                    proptest::prop_assert_eq!(
                        stretch_walk.into_cut_range(),
                        whole_walk.into_cut_range()
                    );
                }

                // Stretch starting strictly after `begins` always yields `NoPlace`.
                let after_from = (begins + after_delta).min(scan_bytes);
                if after_from > begins {
                    let after = TranscriptScan {
                        from: after_from,
                        bytes: scan_bytes,
                        inputs: inputs
                            .iter()
                            .filter(|i| i.row >= after_from)
                            .cloned()
                            .collect(),
                        work_rows: work_rows
                            .iter()
                            .copied()
                            .filter(|&(r, _)| r >= after_from)
                            .collect(),
                    };
                    let after_walk =
                        walk_turn_inputs(&open, &far_log, &after, None, event_asked.as_deref());
                    proptest::prop_assert_eq!(after_walk.clone(), TurnWalk::NoPlace);
                    let expected_tie = if words_allow_plain(&open, &handed_stretch) {
                        EndTie::CompletesOpen
                    } else {
                        EndTie::OwnTurnOnly
                    };
                    proptest::prop_assert_eq!(
                        after_walk.end_tie(&open, &handed_stretch),
                        expected_tie
                    );
                    proptest::prop_assert_eq!(after_walk.first_input_row(&after), None);
                    proptest::prop_assert_eq!(after_walk.into_cut_range(), None);
                }
            } else if stretch_from == 0 {
                proptest::prop_assert_eq!(stretch_walk, whole_walk);
            } else {
                // No opening place with `from > 0`: cannot scan backward, so `NoPlace`.
                proptest::prop_assert_eq!(stretch_walk.clone(), TurnWalk::NoPlace);
                let expected_tie = if words_allow_plain(&open, &handed_stretch) {
                    EndTie::CompletesOpen
                } else {
                    EndTie::OwnTurnOnly
                };
                proptest::prop_assert_eq!(
                    stretch_walk.end_tie(&open, &handed_stretch),
                    expected_tie
                );
                proptest::prop_assert_eq!(stretch_walk.first_input_row(&stretch), None);
                proptest::prop_assert_eq!(stretch_walk.into_cut_range(), None);
            }
        }
    }
}
