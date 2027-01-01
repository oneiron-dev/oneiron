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
    use std::path::Path;

    use proc_macro2::{Delimiter, TokenStream, TokenTree};
    use proptest::{bool::ANY, collection::vec as sequence, prelude::ProptestConfig};

    /// Ignore docs, comments and test-only items. Keep literals separate so a
    /// string cannot satisfy a required call, or hide a copied harness parser.
    #[derive(Default)]
    struct Source {
        functions: Vec<(String, String)>,
        literals: Vec<String>,
    }

    impl Source {
        fn scan(&mut self, tokens: TokenStream) -> String {
            let mut code = String::new();
            let mut function = None;
            let mut tokens = tokens.into_iter().peekable();
            while let Some(token) = tokens.next() {
                match token {
                    TokenTree::Punct(p) if p.as_char() == '#' => {
                        if matches!(tokens.peek(), Some(TokenTree::Punct(p)) if p.as_char() == '!')
                        {
                            tokens.next();
                        }
                        let Some(TokenTree::Group(attribute)) = tokens.peek() else {
                            continue;
                        };
                        if attribute.delimiter() != Delimiter::Bracket {
                            continue;
                        }
                        let attribute = attribute.stream();
                        tokens.next();
                        if attribute.to_string().replace(' ', "") == "cfg(test)" {
                            for item in tokens.by_ref() {
                                match item {
                                    TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => {
                                        break;
                                    }
                                    TokenTree::Punct(p) if p.as_char() == ';' => break,
                                    _ => {}
                                }
                            }
                        } else if !matches!(attribute.clone().into_iter().next(), Some(TokenTree::Ident(id)) if id == "doc")
                        {
                            code.push_str(&self.scan(attribute));
                        }
                    }
                    TokenTree::Group(group) => {
                        let body = self.scan(group.stream());
                        if group.delimiter() == Delimiter::Brace
                            && let Some((name, start)) = function.take()
                        {
                            self.functions
                                .push((name, format!("{} {body}", &code[start..])));
                        }
                        code.push(if group.delimiter() == Delimiter::Parenthesis {
                            '('
                        } else {
                            ' '
                        });
                        code.push_str(&body);
                        code.push(' ');
                    }
                    TokenTree::Literal(s) => self.literals.push(s.to_string()),
                    TokenTree::Ident(id) => {
                        if id == "fn"
                            && let Some(TokenTree::Ident(name)) = tokens.peek()
                        {
                            function = Some((name.to_string(), code.len()));
                        }
                        if code.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                            code.push(' ');
                        }
                        code.push_str(&id.to_string());
                    }
                    TokenTree::Punct(p) => {
                        if p.as_char() == ';' {
                            function = None;
                        }
                        code.push(p.as_char());
                    }
                }
            }
            code
        }
    }

    #[test]
    fn the_source_guard_distinguishes_code_from_test_items_and_quoted_examples() {
        let mut file = Source::default();
        let code = file.scan(
            r##"
            //! walk_turn_inputs
            #[cfg ( test )] #[allow(unused)] fn helper() { walk_turn_inputs(); }
            mod inner {
                /* walk_turn_inputs */
                fn 読む() { let _ = r#"walk_turn_inputs"#; crate::read(); }
            }
        "##
            .parse()
            .unwrap(),
        );
        assert!(!code.contains("walk_turn_inputs"));
        assert_eq!(file.functions.len(), 1);
        assert_eq!(file.functions[0].0, "読む");
        assert!(file.functions[0].1.contains("crate::read("));
        assert_eq!(file.literals.len(), 1);
    }

    fn sources(mut inspect: impl FnMut(&str, &str, Source)) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut pending = vec![root.join("hook.rs"), root.join("hook")];
        while let Some(path) = pending.pop() {
            if path.is_dir() {
                pending.extend(std::fs::read_dir(path).unwrap().map(|e| e.unwrap().path()));
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .replace('\\', "/");
                if rel.ends_with("/tests.rs") || rel == "hook/turn_walk.rs" {
                    continue;
                }
                let mut source = Source::default();
                let code = source.scan(std::fs::read_to_string(path).unwrap().parse().unwrap());
                inspect(&rel, &code, source);
            }
        }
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
        sources(|rel, code, source| {
            for dup in FORBIDDEN_DUPLICATES {
                assert!(!code.contains(dup), "{rel} reintroduces {dup}");
            }
            for (name, body) in source.functions {
                let Some(hit) = WATCHED_TOKENS.iter().find(|word| body.contains(**word)) else {
                    continue;
                };
                let Some((_, _, required)) = ALLOWED_SITES
                    .iter()
                    .find(|(path, site, _)| *path == rel && *site == name)
                else {
                    panic!("{rel}::{name} handles {hit} outside the transcript walker");
                };
                for call in *required {
                    assert!(body.contains(call), "{rel}::{name} must call {call}");
                }
                if rel == "hook/exchange.rs" && name == "read_lines" {
                    for forbidden in ["AskDigest", "went_on", "consume_went_on"] {
                        assert!(
                            !body.contains(forbidden),
                            "read_lines cannot decide {forbidden}"
                        );
                    }
                }
                seen.insert((rel.to_owned(), name));
            }
        });
        for (path, name, _) in ALLOWED_SITES {
            assert!(
                seen.contains(&(path.to_string(), name.to_string())),
                "missing {path}::{name}"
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
        let command = "<command-name>/mend</command-name>";
        let unknown = "<other-wrapper>/mend</other-wrapper>";
        let prose = "please explain <command-name>/mend</command-name>";
        let mut contents = vec![
            json!(format!(
                "<command-message>mend</command-message>\n{command}\n<command-args>the gate</command-args>"
            )),
            json!(command),
            json!(format!("{command}\n<command-args>   </command-args>")),
            json!([{"type":"text", "text":command},
                   {"type":"text", "text":"<command-args>the latch</command-args>"}]),
            json!(unknown),
            json!(prose),
        ];
        contents.extend([
            "<task-notification><task-id>t1</task-id><status>completed</status></task-notification>",
            "<task-notification>ran <command-name>/mend</command-name> earlier</task-notification>",
            "[Request interrupted by user for tool use]",
            "<system-reminder>follow the rules</system-reminder>",
            "<local-command-stdout>ok</local-command-stdout>",
            "<bash-stdout>done</bash-stdout>",
            "<user-prompt-submit-hook>note</user-prompt-submit-hook>",
            "Caveat: The messages below were generated locally.",
        ].map(serde_json::Value::from));
        let mut rows: Vec<_> = contents
            .into_iter()
            .map(|content| (content, None))
            .collect();
        for (field, value) in [
            ("isMeta", json!(true)),
            ("isCompactSummary", json!(true)),
            ("isVisibleInTranscriptOnly", json!(true)),
            ("origin", json!({"kind": "task-notification"})),
        ] {
            rows.push((json!(field), Some((field, value))));
        }

        let mut jsonl = String::new();
        for (i, (content, flag)) in rows.into_iter().enumerate() {
            let mut row = json!({
                "type":"user", "uuid": format!("u-{i}"), "sessionId":"s-agree",
                "message": {"role":"user", "content":content},
            });
            if let Some((field, value)) = flag {
                row[field] = value;
            }
            jsonl.push_str(&row.to_string());
            jsonl.push('\n');
        }
        let scan = exchange::scan_transcript_bytes(jsonl.as_bytes()).unwrap();
        let hook: Vec<_> = scan
            .inputs
            .iter()
            .filter_map(|i| i.asked.as_deref())
            .collect();
        assert_eq!(
            hook,
            [
                "/mend the gate",
                "/mend",
                "/mend",
                "/mend the latch",
                unknown,
                prose
            ]
        );
        let imported = decode_claude_code_log(
            &jsonl,
            &HistoryFile {
                stem: "s-agree".into(),
                parent: None,
            },
            MAX_RECORD_BYTES,
        );
        let asks: Vec<_> = imported
            .iter()
            .flat_map(|c| &c.messages)
            .filter(|m| m.role == HistoryRole::User)
            .map(|m| m.text.as_str())
            .collect();
        // Bare slash commands are hook prompts but contribute no imported message.
        assert_eq!(asks, ["/mend the gate", "/mend the latch", unknown, prose]);
        assert_eq!(claude_code::wrapped_command(command), Some(("/mend", None)));

        sources(|rel, code, source| {
            if rel == "hook/exchange.rs" {
                assert!(code.contains("claude_code::user_ask_text"));
                assert!(code.contains("claude_code::host_wrote_user_map"));
            }
            for tag in [
                "<command-name>",
                "<command-args>",
                "<task-notification",
                "[Request interrupted by user",
            ] {
                assert!(
                    !source.literals.iter().any(|s| s.contains(tag)),
                    "{rel} copied {tag}"
                );
            }
        });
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

    const ASK: &str = "mend the gate";
    const WRONG: &str = "paint the fence";
    const MORE: [&str; 3] = ["go on", "next", WRONG];

    fn local(bytes: u64) -> Transcript {
        Transcript::marked(&format!("{bytes} /tmp/turn.jsonl")).unwrap()
    }

    fn far(bytes: u64) -> Transcript {
        let log = Transcript::far("turn.jsonl", bytes).unwrap();
        Transcript::marked(&log.line()).unwrap()
    }

    fn mark(ask: &str, log: Option<Transcript>, went_on: Vec<WentOn>) -> OpenMark {
        let mut mark = OpenMark::parse("s\n12345\nroom r1\nturn t1\n").unwrap();
        mark.asks = Some(BoundAsk::of(ask));
        mark.log = log;
        mark.went_on = went_on;
        mark
    }

    fn event(log: &Transcript, scan: &TranscriptScan, asked: Option<&str>) -> Handed {
        Handed {
            session: Some("s".into()),
            asked: asked.map(str::to_owned),
            transcript: Some(log.clone()),
            transcript_scan: Some(scan.clone()),
            ..Handed::default()
        }
    }

    fn input(row: u64, text: &str, timestamp_ms: Option<u64>) -> TranscriptInput {
        TranscriptInput {
            row,
            end: row + 20,
            asked: Some(text.into()),
            image_only: false,
            timestamp_ms,
        }
    }

    fn conversation(
        start: u64,
        before: bool,
        matching: bool,
        mid: &[usize],
        tail: usize,
    ) -> TranscriptScan {
        let mut inputs = Vec::new();
        if before {
            inputs.push(input(0, "earlier", Some(500)));
        }
        let opening = if matching { ASK } else { WRONG };
        let words = std::iter::once(opening)
            .chain(mid.iter().map(|&n| MORE[n]))
            .chain(std::iter::repeat_n(WRONG, tail));
        for (i, prompt) in words.enumerate() {
            inputs.push(input(
                start + 100 * i as u64,
                prompt,
                Some(1000 * (1 + i as u64)),
            ));
        }
        let work_rows = inputs
            .iter()
            .map(|i| (i.end, i.timestamp_ms.map(|t| t + 500)))
            .collect();
        TranscriptScan {
            from: 0,
            bytes: inputs.last().unwrap().end + 100,
            inputs,
            work_rows,
        }
    }

    fn continuations(
        specs: &[(bool, usize, usize)],
        mut position: impl FnMut(usize) -> Transcript,
    ) -> Vec<WentOn> {
        specs
            .iter()
            .map(|&(placed, kind, seed)| WentOn {
                ask: BoundAsk::of(["", "go on", "next", "wrong"][kind]),
                log: placed.then(|| position(seed)),
            })
            .collect()
    }

    // Assign each mark its own row independently of the walker's state flags.
    // Unplaced marks can claim only the next free row between adjacent places.
    fn ownership(inputs: &[TranscriptInput], first: usize, marks: &[WentOn]) -> (bool, usize) {
        let mut claimed = BTreeSet::from([first]);
        let mut refused = BTreeSet::new();
        let place = |m: &WentOn| m.log.as_ref().map(Transcript::bytes);
        for (i, mark) in marks.iter().enumerate() {
            let row = match place(mark) {
                Some(at) => inputs.partition_point(|input| input.row < at).max(first),
                None => {
                    let next = claimed.last().unwrap() + 1;
                    let Some(input) = inputs.get(next) else {
                        continue;
                    };
                    let before = marks[..i].iter().rev().find_map(place);
                    let after = marks[i + 1..].iter().find_map(place);
                    if before.is_some_and(|b| input.row < b)
                        || after.is_some_and(|a| input.row >= a)
                    {
                        continue;
                    }
                    next
                }
            };
            let Some(input) = inputs.get(row) else {
                continue;
            };
            claimed.insert(row);
            if mark.ask != BoundAsk::Promptless
                && mark.ask != BoundAsk::of(input.asked.as_deref().unwrap())
            {
                refused.insert(row);
            }
        }
        let end = (first + 1..inputs.len()).find(|i| !claimed.contains(i) || refused.contains(i));
        (refused.contains(&first), end.unwrap_or(inputs.len()))
    }

    fn check_ownership(whole: &TranscriptScan, first: usize, opening: bool, mark: &OpenMark) {
        let log = local(whole.bytes);
        let remote = far(whole.bytes);
        let mut copy = mark.clone();
        copy.log = copy.log.map(|l| far(l.bytes()));
        for next in &mut copy.went_on {
            next.log = next.log.take().map(|l| far(l.bytes()));
        }
        let walk = walk_turn_inputs(mark, &log, whole, None, None);
        assert_eq!(walk, walk_turn_inputs(&copy, &remote, whole, None, None));
        assert!(
            remote
                .local_stretch(LogRange::new(0, whole.bytes))
                .is_none()
        );
        assert!(copy.begins_in(&log).is_none() && mark.begins_in(&remote).is_none());

        let inputs = &whole.inputs;
        let asked = inputs.last().unwrap().asked.as_deref();
        let tie = mark.tie(&event(&log, whole, asked), Some("r1"));
        let unrelated = Some("unrelated ask");
        let other = mark.tie(&event(&log, whole, unrelated), Some("r1"));
        for (open, log) in [(mark, &log), (&copy, &remote)] {
            let mut end = event(log, whole, asked);
            assert_eq!(open.tie(&end, Some("r1")), tie);
            end.unread = Some("SessionEnd: interrupted".into());
            assert_eq!(open.tie(&end, Some("r1")), tie);
            assert_eq!(open.tie(&event(log, whole, unrelated), Some("r1")), other);
        }
        let (refused, end) = ownership(inputs, first, &mark.went_on);
        let refused = refused || !opening;
        let expected_cut = inputs.get(end).map(|row| CutPoint {
            by: AskDigest::of(row.asked.as_deref().unwrap()),
            at: CutMoment::At(row.timestamp_ms.unwrap() - 1),
        });
        let expected_range = if refused {
            LogRange::new(inputs[first].row, inputs[first].row)
        } else {
            LogRange::new(
                inputs[first].end,
                inputs.get(end).map_or(whole.bytes, |row| row.row),
            )
        };
        let (own, cut, range) = match (mark.log.is_some(), walk) {
            (
                true,
                TurnWalk::ByPlace(PlacedWalk::AtPlace {
                    own_inputs,
                    contradicted,
                    cut,
                    range,
                    ..
                }),
            ) => {
                assert_eq!(contradicted, refused.then_some(first));
                let expected = if end < inputs.len() {
                    EndTie::CutsOpen
                } else if refused {
                    EndTie::OwnTurnOnly
                } else {
                    EndTie::CompletesOpen
                };
                assert_eq!(tie, expected);
                assert_eq!(
                    other,
                    if cut.is_some() {
                        EndTie::CutsOpen
                    } else {
                        EndTie::OwnTurnOnly
                    }
                );
                (own_inputs, cut, range)
            }
            (false, walk) => {
                assert_ne!(tie, EndTie::CutsOpen);
                if refused {
                    assert_eq!(walk, TurnWalk::NoPlace);
                    return;
                }
                let TurnWalk::FoundWithoutPlace(found) = walk else {
                    panic!("not found: {walk:?}")
                };
                (found.own_inputs, found.cut, found.range)
            }
            (_, walk) => panic!("missing placed opening: {walk:?}"),
        };
        assert_eq!(own, (first..end).collect::<Vec<_>>());
        assert_eq!(cut, expected_cut);
        assert_eq!(range, expected_range);
    }

    fn suffix(whole: &TranscriptScan, from: u64) -> TranscriptScan {
        TranscriptScan {
            from,
            bytes: whole.bytes,
            inputs: whole
                .inputs
                .iter()
                .filter(|row| row.row >= from)
                .cloned()
                .collect(),
            work_rows: whole
                .work_rows
                .iter()
                .copied()
                .filter(|&(r, _)| r >= from)
                .collect(),
        }
    }

    fn check_stretch(
        whole: &TranscriptScan,
        start: u64,
        from: u64,
        delta: u64,
        open: &OpenMark,
        asked: Option<&str>,
    ) {
        let log = far(whole.bytes);
        let stretch = suffix(whole, from);
        let event_whole = event(&log, whole, asked);
        let event_part = event(&log, &stretch, asked);
        let walk = |scan| walk_turn_inputs(open, &log, scan, None, asked);
        let full = walk(whole);
        let part = walk(&stretch);
        let no_place = |scan| {
            let result = walk(scan);
            assert_eq!(result, TurnWalk::NoPlace);
            let expected = if words_allow_plain(open, &event_part) {
                EndTie::CompletesOpen
            } else {
                EndTie::OwnTurnOnly
            };
            assert_eq!(result.end_tie(open, &event_part), expected);
            assert_eq!(result.first_input_row(scan), None);
            assert_eq!(result.into_cut_range(), None);
        };
        if from > 0 {
            assert!(!matches!(
                part,
                TurnWalk::ByPlace(PlacedWalk::NoInputs { .. })
            ));
        }
        if open.log.is_none() {
            if from == 0 {
                assert_eq!(part, full);
            } else {
                no_place(&stretch);
            }
            return;
        }
        no_place(&suffix(whole, start + delta));
        assert_eq!(part.first_input_row(&stretch), full.first_input_row(whole));
        assert_eq!(part.clone().into_cut_range(), full.clone().into_cut_range());

        let book = |mark, event| may_book_without_turn(mark, event, Some("r1"));
        let tie = part.end_tie(open, &event_part);
        if !whole.inputs.is_empty() || from == 0 {
            assert_eq!(tie, full.end_tie(open, &event_whole));
            assert_eq!(
                book(Some(open), &event_part),
                book(Some(open), &event_whole)
            );
            let details = |walk: &TurnWalk| match walk {
                TurnWalk::ByPlace(PlacedWalk::AtPlace {
                    cut,
                    contradicted_at,
                    range,
                    ..
                }) => Some((cut.clone(), *contradicted_at, *range)),
                _ => None,
            };
            assert_eq!(details(&part), details(&full));
        }
        let before = whole.inputs.iter().all(|i| i.row < start);
        if before && (!whole.inputs.is_empty() || from > 0) {
            assert_eq!(
                part,
                TurnWalk::ByPlace(PlacedWalk::BeforePlace {
                    range: LogRange::new(start, whole.bytes),
                })
            );
            assert_eq!(tie, EndTie::OwnTurnOnly);
            assert!(!book(Some(open), &event_part));
            if !book(None, &event_whole) {
                assert!(!book(None, &event_part));
            }
        } else if !before {
            assert_eq!(book(None, &event_part), book(None, &event_whole));
        }
    }

    fn far_open(
        scan: &TranscriptScan,
        start: u64,
        opening: Option<Transcript>,
        ask: &str,
        specs: &[(bool, usize, usize)],
    ) -> OpenMark {
        let mut previous = 0;
        let more = continuations(specs, |seed| {
            let row = scan
                .inputs
                .get(seed % scan.inputs.len().max(1))
                .map_or(start, |i| i.row);
            previous = previous.max(row);
            far(previous)
        });
        mark(ask, opening, more)
    }

    proptest::proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        #[test]
        fn walk_turn_inputs_law_holds_across_placed_unplaced_and_unread_shapes(
            offset in 10u64..100, before in ANY, placed in ANY, matching in ANY,
            specs in sequence((ANY, 0usize..4, 0usize..8, ANY), 0..=3),
            mid in sequence(0usize..3, 0..=3), tail in 0usize..=2,
        ) {
            let first = usize::from(before);
            let start = offset + first as u64 * 100;
            let scan = conversation(start, before, matching, &mid, tail);
            let mut slots: Vec<_> = specs
                .iter()
                .filter(|s| s.0)
                .map(|s| s.2 % (first + 2 + mid.len()))
                .collect();
            slots.sort_unstable();
            let mut slots = slots.into_iter();
            let mut previous = 0;
            let specs: Vec<_> = specs
                .into_iter()
                .map(|(placed, kind, _, between)| (placed, kind, usize::from(between)))
                .collect();
            let more = continuations(&specs, |between| {
                let i = slots.next().unwrap();
                let row = scan.inputs.get(i).map_or(scan.bytes - 50, |input| {
                    if between != 0 && i > 0 {
                        input.row - 40
                    } else {
                        input.row
                    }
                });
                previous = previous.max(row);
                local(previous)
            });
            let open = mark(ASK, placed.then(|| local(start)), more);
            check_ownership(&scan, first, matching, &open);
        }

        #[test]
        fn mixed_placed_unplaced_goes_on_and_event_asked_against_own_inputs_hold(
            unplaced in 0usize..3, placed in 1usize..4, conflict in ANY, bare in ANY,
            unnamed in ANY, unrelated in ANY,
        ) {
            let mut inputs = vec![input(0, ASK, Some(1000))];
            let mut more = vec![
                WentOn {
                    ask: BoundAsk::Promptless,
                    log: None
                };
                unplaced
            ];
            for n in 1..=placed {
                let row = n as u64 * 100;
                let wrong = conflict && n == placed;
                inputs.push(input(
                    row,
                    if wrong { WRONG } else { MORE[0] },
                    Some(1000 + row * 10),
                ));
                more.push(WentOn {
                    ask: BoundAsk::of(if unnamed && !wrong { "" } else { MORE[0] }),
                    log: Some(local(row)),
                });
            }
            let scan = TranscriptScan {
                bytes: (placed + 1) as u64 * 100,
                inputs,
                ..Default::default()
            };
            let open = mark(if bare { "" } else { ASK }, Some(local(0)), more);
            let end = event(
                &local(scan.bytes),
                &scan,
                Some(if unrelated { "another ask" } else { ASK }),
            );
            let expected = if conflict {
                EndTie::CutsOpen
            } else if unrelated {
                EndTie::OwnTurnOnly
            } else {
                EndTie::CompletesOpen
            };
            assert_eq!(open.tie(&end, Some("r1")), expected);
        }

        #[test]
        fn walk_turn_inputs_stretch_agrees_with_whole_log_and_rejects_after_place(
            offset in 40u64..120, matching in ANY,
            specs in sequence((ANY, 0usize..4, 0usize..6), 0..=3),
            mid in sequence(0usize..3, 0..=2), tail in 0usize..=2,
            exact in ANY, delta in 1u64..40,
        ) {
            let start = 100 + offset;
            let whole = conversation(start, true, matching, &mid, tail);
            let open = far_open(&whole, start, Some(far(start)), ASK, &specs);
            let asked = whole.inputs.last().unwrap().asked.as_deref();
            check_stretch(
                &whole,
                start,
                if exact { start } else { start - 20 },
                delta,
                &open,
                asked,
            );
        }

        #[test]
        fn a_stretch_and_its_whole_log_are_judged_alike_in_every_shape(
            nonzero in ANY, offset in 40u64..120, before in 0usize..=2,
            after in sequence(0usize..3, 0..=3), placed in ANY, bare in ANY, matching in ANY,
            specs in sequence((ANY, 0usize..4, 0usize..6), 0..=3),
            event_kind in 0usize..4, stretch in 0usize..4,
            (trailing, dated) in (ANY, ANY), delta in 1u64..40,
        ) {
            let start = if nonzero { 100 + offset } else { 0 };
            let mut inputs = Vec::new();
            if nonzero && before > 0 {
                inputs.push(input(0, "earlier", Some(400)));
            }
            if nonzero && before == 2 {
                inputs.push(input(60, if matching { ASK } else { "earlier" }, Some(700)));
            }
            for (i, &kind) in after.iter().enumerate() {
                let text = if i > 0 {
                    MORE[kind]
                } else if matching {
                    ASK
                } else {
                    WRONG
                };
                let stamp = (i == 0 || dated).then_some(1000 * (1 + i as u64));
                inputs.push(input(start + 100 * i as u64, text, stamp));
            }
            let mut work_rows: Vec<_> = inputs
                .iter()
                .enumerate()
                .map(|(i, row)| (row.end, Some(500 + 1000 * i as u64)))
                .collect();
            if trailing && after.is_empty() {
                work_rows.push((start + 20, Some(1500)));
            }
            let bytes = inputs.last().map_or(start, |i| i.end).max(start) + 100;
            let whole = TranscriptScan {
                from: 0,
                bytes,
                inputs,
                work_rows,
            };
            let ask = if bare { "" } else { ASK };
            let open = far_open(&whole, start, placed.then(|| far(start)), ask, &specs);
            let asked = [None, Some(ASK), Some(WRONG), Some("earlier")][event_kind];
            let from = if nonzero {
                [0, 40, 100, start][stretch]
            } else {
                0
            };
            check_stretch(&whole, start, from, delta, &open, asked);
        }
    }
}
