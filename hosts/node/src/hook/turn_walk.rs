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
//! 2d). With no place at the opening, the tie is Rule C (plain case only; never cuts) while the
//! turn's own words are found backward by its typed opening ask as one branch of this same
//! function (Design 02:51 2b-2c).

use super::closing::{CutMoment, CutStretch, Stretch, Transcript};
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
    /// Exact byte length of the scanned transcript.
    pub(super) bytes: u64,
    /// User ask rows in chronological order.
    pub(super) inputs: Vec<TranscriptInput>,
    /// Work rows (assistant output or tool results): `(row_start_byte, timestamp_ms)`.
    pub(super) work_rows: Vec<(u64, Option<u64>)>,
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
    NoInputs { stretch: Stretch },
    /// Every user ask row in the log stands strictly before `begins` (late end of an earlier turn):
    /// `tie` is `OwnTurnOnly`; a closing stretch keeps any work at or after `begins`.
    BeforePlace { stretch: Stretch },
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
        /// Bounded transcript stretch of this turn's own work (stops before `cut` and before any
        /// `contradicted` input).
        stretch: Stretch,
    },
}

/// The turn's words found backward by its typed opening ask when the opening mark had no place
/// (Design 02:51 2c). It FINDS; it never ties, cuts, or completes an end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FoundTurn {
    pub(super) own_inputs: Vec<usize>,
    pub(super) event_contradicted: bool,
    pub(super) cut: Option<CutPoint>,
    pub(super) stretch: Stretch,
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

/// The first input at or after a placed `--goes-on` mark's recorded byte offset in `log`; none if
/// `w_log` names another path, is longer than `log`, or no input stands at or after it yet.
fn placed_target(
    w_log: &Transcript,
    log: &Transcript,
    inputs: &[TranscriptInput],
) -> Option<usize> {
    if w_log.path() != log.path() || w_log.bytes() > log.bytes() {
        return None;
    }
    inputs.iter().position(|inp| inp.row >= w_log.bytes())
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

/// Walks inputs after `first` against `went_on`, returning `(own_inputs, first_contradicted, cut)`.
///
/// One rule in one spot for both `walk_placed` and `walk_without_place` (Design 02:05 b, 02:51 2d):
/// - Every placed goes-on (`w.log = Some(_)`) is judged by its place (`placed_target`):
///   - Placed entries targeting `<= first` are skipped for later inputs (and refuse under Rule B
///     when targeting `first` with contradicting words).
///   - Any `idx > first` claimed by one or more placed entries (`placed_target == Some(idx)`) is
///     judged by ALL of them (never shadowed by an earlier unplaced entry), retiring earlier
///     entries up through the last placed entry targeting `idx`.
/// - An unplaced goes-on (`w.log = None`) takes, in chronological order, the inputs after `first`
///   that no placed goes-on claims.
/// When `stop_on_placed_contradiction` is true (no-opening-place walk), a contradicted placed entry
/// at `idx > first` cuts there.
/// Evaluates all placed `went_on` entries claiming `idx`: returns `(last_placed_pos, any_bad)`
/// when at least one placed entry has `placed_target == Some(idx)`.
fn placed_claim_at(
    went_on: &[super::resumed::WentOn],
    targets: &[Option<usize>],
    inputs: &[TranscriptInput],
    idx: usize,
) -> Option<(usize, bool)> {
    let mut claim: Option<(usize, bool)> = None;
    for (j, (w, &target)) in went_on.iter().zip(targets).enumerate() {
        if target == Some(idx) {
            let bad = ask_contradicts(&w.ask, &inputs[idx]);
            claim = Some((j, claim.is_some_and(|(_, prev)| prev) || bad));
        }
    }
    claim
}

/// Skips placed `went_on` entries targeting `<= first`, returning `(next_cursor, first_contradicted)`.
fn skip_placed_at_or_before(
    went_on: &[super::resumed::WentOn],
    targets: &[Option<usize>],
    inputs: &[TranscriptInput],
    first: usize,
) -> (usize, Option<usize>) {
    let cursor = targets
        .iter()
        .rposition(|t| t.is_some_and(|target| target <= first))
        .map_or(0, |j| j + 1);
    let contradicted = placed_claim_at(went_on, targets, inputs, first)
        .filter(|(_, bad)| *bad)
        .map(|_| first);
    (cursor, contradicted)
}

/// Advances past placed `went_on` entries whose target lies strictly before `idx` and returns the
/// next chronologically eligible unplaced entry's index, if any.
fn next_unplaced_index(
    went_on: &[super::resumed::WentOn],
    targets: &[Option<usize>],
    cursor: usize,
    idx: usize,
) -> Option<usize> {
    let pos = cursor
        + went_on[cursor..]
            .iter()
            .zip(&targets[cursor..])
            .take_while(|(w, t)| w.log.is_some() && t.is_some_and(|target| target < idx))
            .count();
    went_on.get(pos).filter(|w| w.log.is_none()).map(|_| pos)
}

fn walk_continuations(
    went_on: &[super::resumed::WentOn],
    log: &Transcript,
    inputs: &[TranscriptInput],
    first: usize,
    stop_on_placed_contradiction: bool,
) -> (Vec<usize>, Option<usize>, Option<usize>) {
    let targets: Vec<Option<usize>> = went_on
        .iter()
        .map(|w| {
            w.log
                .as_ref()
                .and_then(|w_log| placed_target(w_log, log, inputs))
        })
        .collect();
    let (mut w_cursor, mut contradicted) =
        skip_placed_at_or_before(went_on, &targets, inputs, first);
    let mut own_inputs = vec![first];
    let mut cut_idx = None;

    for idx in (first + 1)..inputs.len() {
        if let Some((last_j, any_bad)) = placed_claim_at(went_on, &targets, inputs, idx) {
            w_cursor = w_cursor.max(last_j + 1);
            if any_bad && stop_on_placed_contradiction {
                cut_idx = Some(idx);
                break;
            }
            if any_bad {
                contradicted.get_or_insert(idx);
            }
            own_inputs.push(idx);
            continue;
        }
        let Some(pos) = next_unplaced_index(went_on, &targets, w_cursor, idx) else {
            cut_idx = Some(idx);
            break;
        };
        if ask_contradicts(&went_on[pos].ask, &inputs[idx]) {
            cut_idx = Some(idx);
            break;
        }
        w_cursor = pos + 1;
        own_inputs.push(idx);
    }
    (own_inputs, contradicted, cut_idx)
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
    if inputs.is_empty() {
        return PlacedWalk::NoInputs {
            stretch: Stretch::new(log.path(), begins, scan.bytes),
        };
    }
    let Some(first) = inputs.iter().position(|inp| inp.row >= begins) else {
        return PlacedWalk::BeforePlace {
            stretch: Stretch::new(log.path(), begins, scan.bytes),
        };
    };

    // Rule B in ONE spot for every shape (plain and went-on alike).
    let mut contradicted: Option<usize> = open
        .asks
        .as_ref()
        .is_some_and(|b| ask_contradicts(b, &inputs[first]))
        .then_some(first);

    let (own_inputs, wo_contradicted, cut_idx) =
        walk_continuations(&open.went_on, log, inputs, first, false);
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
        Some(ci) if !event_contradicted => {
            let from = inputs[first].end;
            let until = inputs[ci].row.max(from);
            let own_before: Vec<usize> = own_inputs.iter().copied().filter(|&i| i < ci).collect();
            let at = cut_moment_at(scan, ci, &own_before, from, until);
            (from, until, Some(at))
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
        stretch: Stretch::new(log.path(), from, until),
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
        walk_continuations(&open.went_on, log, &scan.inputs, first, true);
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
        stretch: Stretch::new(log.path(), from, until),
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
        TurnWalk::ByPlace(walk_placed(open, log, scan, begins, event_asked))
    } else {
        walk_without_place(open, log, scan, next_ask, event_asked)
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
    if let Some(scan) = handed.transcript_scan.as_ref()
        && let Some(last) = scan.inputs.last()
        && let Some(asked) = typed_event_ask(handed.asked.as_deref())
    {
        let expected = BoundAsk::of(&asked);
        if ask_contradicts(&expected, last) {
            return false;
        }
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

    /// Converts this walk into the bounded [`CutStretch`] used by cut reconciliation and `died`
    /// transcript recovery.
    pub(super) fn into_cut_stretch(self) -> Option<CutStretch> {
        match self {
            Self::ByPlace(PlacedWalk::NoInputs { stretch })
            | Self::ByPlace(PlacedWalk::BeforePlace { stretch }) => Some(CutStretch {
                stretch,
                cut_at: CutMoment::NotInLog,
            }),
            Self::ByPlace(PlacedWalk::AtPlace {
                stretch,
                cut,
                contradicted_at,
                ..
            }) => Some(CutStretch {
                stretch,
                cut_at: contradicted_at
                    .or_else(|| cut.map(|c| c.at))
                    .unwrap_or(CutMoment::NotInLog),
            }),
            Self::FoundWithoutPlace(found) => Some(CutStretch {
                stretch: found.stretch,
                cut_at: found.cut.map_or(CutMoment::NotInLog, |c| c.at),
            }),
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
        /// Law of `walk_turn_inputs`:
        /// - With a valid opening place, `unread` NEVER alters `end_tie` (Design 02:05 d).
        /// - When all inputs stand before `begins`, `end_tie` is always `OwnTurnOnly` (BeforePlace).
        /// - When `inputs[first]` contradicts `open.asks`, `end_tie` NEVER returns `CompletesOpen`
        ///   (even with a promptless or named `went_on`, Finding 3), and the stretch is empty.
        /// - With a placed promptless `went_on`, an extra later input of equal words ALWAYS cuts
        ///   after the resumed input and never drops the resumed work (Finding 2).
        /// - Without an opening place, `end_tie` NEVER returns `CutsOpen` (Design 02:51 2b).
        #[test]
        fn walk_turn_inputs_law_holds_across_placed_unplaced_and_unread_shapes(
            begins in 10u64..200u64,
            has_opening_place in proptest::bool::ANY,
            opening_matches in proptest::bool::ANY,
            went_on_placed in proptest::bool::ANY,
            went_on_promptless in proptest::bool::ANY,
            extra_after in 0usize..3usize,
            unread_set in proptest::bool::ANY,
        ) {
            let path = "/tmp/walk-law.jsonl";
            let open_ask = "mend the gate";
            let wrong_ask = "paint the fence";
            let resume_ask = "go on";

            let first_text = if opening_matches { open_ask } else { wrong_ask };
            let r0_start = begins;
            let r0_end = r0_start + 20;
            let r1_start = r0_end + 30; // resumed ask
            let r1_end = r1_start + 20;
            let mut inputs = vec![
                TranscriptInput {
                    row: r0_start,
                    end: r0_end,
                    asked: Some(first_text.into()),
                    image_only: false,
                    timestamp_ms: Some(1_000),
                },
                TranscriptInput {
                    row: r1_start,
                    end: r1_end,
                    asked: Some(resume_ask.into()),
                    image_only: false,
                    timestamp_ms: Some(2_000),
                },
            ];
            let mut cursor = r1_end + 30;
            for k in 0..extra_after {
                inputs.push(TranscriptInput {
                    row: cursor,
                    end: cursor + 20,
                    asked: Some(resume_ask.into()),
                    image_only: false,
                    timestamp_ms: Some(3_000 + (k as u64) * 1_000),
                });
                cursor += 50;
            }
            let scan = TranscriptScan {
                bytes: cursor,
                inputs,
                work_rows: vec![(r0_end, Some(1_500)), (r1_end, Some(2_500))],
            };
            let log = Transcript::marked(&format!("{} {path}", scan.bytes)).unwrap();
            let went_on = vec![WentOn {
                ask: if went_on_promptless {
                    BoundAsk::Promptless
                } else {
                    BoundAsk::of(resume_ask)
                },
                log: went_on_placed.then(|| Transcript::marked(&format!("{r1_start} {path}")).unwrap()),
            }];
            let mark = OpenMark {
                session: "s".into(),
                place: None,
                room: Some("r1".into()),
                turn: Some("t1".into()),
                asks: Some(BoundAsk::of(open_ask)),
                took: Vec::new(),
                log: has_opening_place.then(|| Transcript::marked(&format!("{begins} {path}")).unwrap()),
                cut: None,
                booked: BTreeSet::new(),
                went_on,
            };
            let handed_clean = Handed {
                asked: Some(resume_ask.into()),
                session: Some("s".into()),
                transcript: Some(log.clone()),
                transcript_scan: Some(scan.clone()),
                ..Handed::default()
            };
            let handed_unread = Handed {
                asked: Some(resume_ask.into()),
                session: Some("s".into()),
                unread: unread_set.then(|| "SessionEnd: interrupted".into()),
                transcript: Some(log.clone()),
                transcript_scan: Some(scan.clone()),
                ..Handed::default()
            };

            let walk = walk_turn_inputs(&mark, &log, &scan, None, None);
            let tie_clean = mark.tie(&handed_clean, Some("r1"));
            let tie_unread = mark.tie(&handed_unread, Some("r1"));
            // Finding 1 law: unread NEVER changes tie when the log was read.
            proptest::prop_assert_eq!(tie_clean, tie_unread);

            if !has_opening_place {
                proptest::prop_assert_ne!(tie_clean, EndTie::CutsOpen);
                return Ok(());
            }

            if !opening_matches {
                // Finding 3 law: contradicting opening NEVER completes, even with went_on.
                proptest::prop_assert_ne!(tie_clean, EndTie::CompletesOpen);
                if extra_after == 0 {
                    proptest::prop_assert_eq!(tie_clean, EndTie::OwnTurnOnly);
                }
                let cut_stretch = walk.into_cut_stretch().unwrap();
                proptest::prop_assert_eq!(
                    cut_stretch.stretch,
                    Stretch::new(path, begins, begins)
                );
            } else if extra_after == 0 {
                proptest::prop_assert_eq!(tie_clean, EndTie::CompletesOpen);
            } else {
                // Finding 2 law: extra later input of equal words ALWAYS cuts after the resumed
                // input, keeping both opening and resumed work in the stretch.
                proptest::prop_assert_eq!(tie_clean, EndTie::CutsOpen);
                let cut_stretch = walk.into_cut_stretch().unwrap();
                proptest::prop_assert_eq!(
                    cut_stretch.stretch,
                    Stretch::new(path, r0_end, r1_end + 30)
                );
                proptest::prop_assert_eq!(cut_stretch.cut_at, CutMoment::At(2_999));
            }
        }

        /// Law for F2 & F3:
        /// - A placed `went_on` targeting an input is judged by its place even when preceded by
        ///   unplaced `went_on` entries (contradiction refuses; matching placed entries never cut).
        /// - An explicit `event_asked` that is not among the turn's own inputs in the log NEVER
        ///   completes the turn, even when `open.asks` or `open.went_on` is `BoundAsk::Promptless`.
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
            if last_placed_contradicts || unrelated_event_ask {
                proptest::prop_assert_eq!(tie, EndTie::OwnTurnOnly);
            } else {
                proptest::prop_assert_eq!(tie, EndTie::CompletesOpen);
            }
        }
    }
}
