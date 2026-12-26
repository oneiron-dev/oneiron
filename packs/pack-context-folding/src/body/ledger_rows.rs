//! One run's ledger, kept as rows: a pending mark is a row of `fold.pending`, a landed fold a row of `fold.stub`.
//! Each names the turns of its span as its sources, so it is given only to a reader of all of them and an erase of
//! one takes it. The ledger's rules are the ported `fold_ledger`'s; this file reads and writes its rows.

use super::{Call, output, unreadable};
use crate::fold_ledger::{
    FoldLedger, FoldMark, FoldRecord, FoldRefusal, FoldUnfold, FoldedOutput, MAX_LEDGER_ENTRIES,
    fold_handle,
};
use crate::forms::{
    EpochRef, FoldDescription, FoldLine, FoldList, FoldRef, ListArgs, MarkArgs, Marked, StubArgs,
    StubPut, UnfoldArgs, Unfolded, Unmarked,
};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use serde::{Deserialize, Serialize};

/// A pending mark of one run, with the turns it names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PendingRow {
    pub run: Id,
    pub mark: FoldMark,
    pub sources: Vec<RowKey>,
}

/// One landed fold of one run: its record, the steps after which its original was appended again, the turns it
/// stands for, and the epoch it belongs to (a fold written by a summary).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct StubRow {
    pub run: Id,
    pub record: FoldRecord,
    pub unfolds: Vec<u64>,
    pub sources: Vec<RowKey>,
    pub epoch: Option<StubEpoch>,
    /// The ask whose fold landed this epoch: a replay of a work's try knows its own landing by it and by its exact
    /// sources, never by a span alone. Added at the end of the stored form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<RowKey>,
}

/// The epoch a stub belongs to, as the stub stores it: its key, number and span, and no version (a row's version
/// is what a view gives with the row: [`epoch_as_read`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct StubEpoch {
    pub key: RowKey,
    pub number: u64,
    pub from: u64,
    pub through: u64,
}

/// A run's durable monotonic fold handle high-water mark: ids and a counter, no word of content;
/// a row of `fold.run_state` outside the run's prefix, written from nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HandleHighWater {
    pub run: Id,
    pub last: u64,
}

/// The key of a run's monotonic fold handle high-water mark.
pub(crate) fn handle_key(run: Id) -> RowKey {
    RowKey::new(
        kinds::RUN_STATE,
        [b"handles/".as_slice(), &run.to_stored()].concat(),
    )
}

/// Reads the stored high-water mark for `run`, if any.
fn read_handle_high_water(call: &Call<'_>, run: Id) -> (Option<Row>, u64) {
    let row = call.view.get(&handle_key(run));
    let last = row
        .as_ref()
        .filter(|row| row.kind == kinds::RUN_STATE)
        .and_then(|row| row.read_in_form::<HandleHighWater>().ok())
        .filter(|hw| hw.run == run)
        .map_or(0, |hw| hw.last);
    (row, last)
}

/// Advances the run's durable high-water handle counter to at least `last`.
pub(crate) fn advance_handle_high_water(
    call: &Call<'_>,
    run: Id,
    last: u64,
) -> Result<Batch, Refusal> {
    let (existing, stored) = read_handle_high_water(call, run);
    let next = stored.max(last);
    if existing.is_some() && next == stored {
        return Ok(Batch::new());
    }
    let place = existing.as_ref().map_or(call.cx.place, |row| row.place);
    let key = handle_key(run);
    let draft = Draft::in_form(
        key.clone(),
        kinds::RUN_STATE,
        place,
        &HandleHighWater { run, last: next },
    )
    .map_err(|_| unreadable("the run's handle high-water mark"))?;
    let batch = call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::RUN_STATE),
        &call.writer(),
        draft,
        &[],
    )?;
    Ok(batch.expect(
        key,
        existing.map_or(Expected::Absent, |row| Expected::Version(row.version())),
    ))
}

/// A run's rows as the call's view gives them at the call's place.
pub(crate) struct RunRows {
    pub marks: Vec<(RowKey, PendingRow)>,
    pub stubs: Vec<(RowKey, StubRow)>,
    pub last_handle: u64,
}

impl RunRows {
    /// The ported ledger over these rows.
    pub fn ledger(&self) -> FoldLedger {
        let last = self
            .marks
            .iter()
            .map(|(_, row)| row.mark.fold)
            .chain(self.stubs.iter().map(|(_, row)| row.record.fold))
            .chain([self.last_handle])
            .max()
            .unwrap_or(0);
        FoldLedger {
            last,
            marks: self.marks.iter().map(|(_, row)| row.mark.clone()).collect(),
            compact: None,
            folds: self
                .stubs
                .iter()
                .map(|(_, row)| row.record.clone())
                .collect(),
            unfolds: self
                .stubs
                .iter()
                .flat_map(|(_, row)| {
                    row.unfolds.iter().map(|at| FoldUnfold {
                        fold: row.record.fold,
                        at: *at,
                    })
                })
                .collect(),
        }
    }

    /// The last turn the standing epoch covers: the compacted prefix.
    pub fn prefix_end(&self) -> Option<u64> {
        self.stubs
            .iter()
            .filter_map(|(_, row)| row.epoch.as_ref().map(|epoch| epoch.through))
            .max()
    }

    fn stub(&self, fold: u64) -> Option<&(RowKey, StubRow)> {
        self.stubs.iter().find(|(_, row)| row.record.fold == fold)
    }

    fn mark(&self, fold: u64) -> Option<&(RowKey, PendingRow)> {
        self.marks.iter().find(|(_, row)| row.mark.fold == fold)
    }
}

pub(crate) fn prefix(run: Id) -> Vec<u8> {
    let mut prefix = run.to_stored().to_vec();
    prefix.push(b'/');
    prefix
}

/// A new row of a run: keyed by the run, then by the act that writes it (a key is never used twice, so a key an
/// erase shut is never asked again).
pub(crate) fn new_key(table: Name, run: Id, act: Id) -> RowKey {
    RowKey::new(table, [prefix(run), act.to_stored().to_vec()].concat())
}

/// Live metadata captured from a standing row in `call.view`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RowMeta {
    pub version: Id,
    pub stamped_at: Moment,
    pub place: Place,
}

fn rows_of_with_meta<T: Serialize + for<'de> Deserialize<'de>>(
    call: &Call<'_>,
    table: &Name,
    run: Id,
) -> Vec<(RowKey, RowMeta, T)> {
    let inside = |row: &Row| row.place.is_inside(&call.cx.place);
    let mut rows: Vec<(RowKey, RowMeta, T)> = call
        .view
        .scan(table, &prefix(run))
        .into_iter()
        .filter(|(_, row)| inside(row) && &row.kind == table)
        .filter_map(|(key, row)| {
            let meta = RowMeta {
                version: row.version(),
                stamped_at: row.stamp.when,
                place: row.place,
            };
            row.read_in_form::<T>()
                .ok()
                .map(|value| (RowKey::new(table.clone(), key), meta, value))
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

fn rows_of<T: Serialize + for<'de> Deserialize<'de>>(
    call: &Call<'_>,
    table: &Name,
    run: Id,
) -> Vec<(RowKey, T)> {
    rows_of_with_meta(call, table, run)
        .into_iter()
        .map(|(key, _, value)| (key, value))
        .collect()
}

pub(crate) fn run_stubs_with_meta(call: &Call<'_>, run: Id) -> Vec<(RowKey, RowMeta, StubRow)> {
    let mut stubs: Vec<(RowKey, RowMeta, StubRow)> = rows_of_with_meta(call, &kinds::STUB, run);
    stubs.retain(|(_, _, row)| row.run == run);
    stubs.sort_by_key(|(_, _, row)| row.record.fold);
    stubs
}

pub(crate) fn run_rows(call: &Call<'_>, run: Id) -> RunRows {
    let mut marks: Vec<(RowKey, PendingRow)> = rows_of(call, &kinds::PENDING, run);
    let mut stubs: Vec<(RowKey, StubRow)> = rows_of(call, &kinds::STUB, run);
    marks.retain(|(_, row)| row.run == run);
    stubs.retain(|(_, row)| row.run == run);
    marks.sort_by_key(|(_, row)| row.mark.fold);
    stubs.sort_by_key(|(_, row)| row.record.fold);
    let (_, last_handle) = read_handle_high_water(call, run);
    RunRows {
        marks,
        stubs,
        last_handle,
    }
}

fn refused(refusal: FoldRefusal) -> Refusal {
    let word = match refusal {
        FoldRefusal::EmptySpan { .. }
        | FoldRefusal::NotRunYet { .. }
        | FoldRefusal::AlreadyCompacted { .. }
        | FoldRefusal::Overlap { .. } => words::OVERLAP,
        FoldRefusal::LedgerFull => words::INPUT_UNREADABLE,
        FoldRefusal::PendingMark { .. } | FoldRefusal::NoSuchFold { .. } => words::NO_SUCH_FOLD,
    };
    Refusal::new(word, refusal.to_string())
}

/// The turns `from..=through` of the log: the sources of a span. A span past the log names a turn it does not hold.
pub(crate) fn span_sources(
    turns: &[RowKey],
    from: u64,
    through: u64,
) -> Result<Vec<RowKey>, Refusal> {
    let (first, last) = (usize::try_from(from).ok(), usize::try_from(through).ok());
    match (first, last) {
        (Some(first), Some(last)) if first <= last && last < turns.len() => {
            Ok(turns[first..=last].to_vec())
        }
        _ => Err(Refusal::new(
            words::OVERLAP,
            format!(
                "t{from}–t{through} names a turn past the log's {} turns",
                turns.len()
            ),
        )),
    }
}

/// A row of the run put at `place`: the call's place for a new row, the row's own place when it is written again.
fn put_row<T: Serialize>(
    call: &Call<'_>,
    run: Id,
    place: Place,
    key: RowKey,
    kind: &Name,
    value: &T,
    sources: &[RowKey],
) -> Result<Batch, Refusal> {
    let lineage_sources = super::seat_sources::memory_sources_for_lineage(call, run, sources)?;
    let draft = Draft::in_form(key, kind.clone(), place, value)
        .map_err(|_| unreadable("a row of the run"))?;
    call.core.memory().put_table_row(
        call.view,
        call.kind(kind),
        &call.writer(),
        draft,
        &lineage_sources,
    )
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: output(value),
        batch,
        ..Answer::default()
    })
}

/// `fold.mark`: the agent's mark of a span or a kind of its own run's log.
pub(crate) fn mark(call: &Call<'_>, args: MarkArgs) -> Result<Answer, Refusal> {
    super::seat_sources::validate_turns_keys(args.run, &args.turns)?;
    let rows = run_rows(call, args.run);
    let mut ledger = rows.ledger();
    let marked = ledger
        .mark(
            args.from,
            args.through,
            args.note,
            args.kind,
            args.step,
            rows.prefix_end(),
        )
        .map_err(refused)?;
    let sources = span_sources(&args.turns, marked.from, marked.through)?;
    if sources
        .iter()
        .any(|k| k.table == core_pack_api::rows::conversation::TABLE_MESSAGE)
    {
        let vector = super::seat_sources::inspect_vector(call, args.run, &args.turns)?;
        if !vector.span_has_complete_talk_turns(marked.from, marked.through) {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "a mark cannot cover half a Talk turn",
            ));
        }
    }
    // The mark's note is written from its span: a SEALED turn there refuses it `fold.span_sealed` before the put.
    if ledger.marks.last().is_some_and(|mark| mark.note.is_some()) {
        super::band_of_rows(call, &sources)?;
    }
    let mark = ledger.marks.last().cloned().expect("the mark just made");
    let batch = put_row(
        call,
        args.run,
        call.cx.place,
        new_key(kinds::PENDING, args.run, call.cx.act),
        &kinds::PENDING,
        &PendingRow {
            run: args.run,
            mark,
            sources: sources.clone(),
        },
        &sources,
    )?
    .and(advance_handle_high_water(call, args.run, marked.fold)?);
    answer(
        &Marked {
            fold: marked.fold,
            from: marked.from,
            through: marked.through,
        },
        batch,
    )
}

/// `fold.unmark`: a pending mark taken back by Memory's delete of the pack's own row, so its lineage row goes with
/// it; once its fold has landed it answers `fold.already_started`.
pub(crate) fn unmark(call: &Call<'_>, args: FoldRef) -> Result<Answer, Refusal> {
    let rows = run_rows(call, args.run);
    if let Some((key, row)) = rows.mark(args.fold) {
        let high_water = rows.ledger().last.max(args.fold);
        let batch = call
            .core
            .memory()
            .delete_own_kind(call.view, &call.writer(), key)?
            .and(advance_handle_high_water(call, args.run, high_water)?);
        return answer(
            &Unmarked {
                fold: args.fold,
                from: row.mark.from,
                through: row.mark.through,
            },
            batch,
        );
    }
    if rows.stub(args.fold).is_some() {
        return Err(Refusal::new(
            words::ALREADY_STARTED,
            format!(
                "{} has folded; it cannot be taken back",
                fold_handle(args.fold)
            ),
        ));
    }
    Err(refused(FoldRefusal::NoSuchFold { fold: args.fold }))
}

/// `fold.stub.put`: a pending mark by kind folded into a stub that names each folded turn's handles and ids. Typed
/// code, no model. The mark's row goes (Memory's delete, its lineage row with it) and the stub's row comes in one batch.
pub(crate) fn stub_put(call: &Call<'_>, args: StubArgs) -> Result<Answer, Refusal> {
    let rows = run_rows(call, args.run);
    let Some((mark_key, pending)) = rows.mark(args.fold) else {
        return Err(refused(
            rows.stub(args.fold)
                .map_or(FoldRefusal::NoSuchFold { fold: args.fold }, |_| {
                    FoldRefusal::NoSuchFold { fold: args.fold }
                }),
        ));
    };
    let Some(kind) = pending.mark.kind else {
        return Err(Refusal::new(
            words::NO_SUCH_FOLD,
            format!(
                "{} folds whole turns: the work fold.write writes it",
                fold_handle(args.fold)
            ),
        ));
    };
    if !args.turns.is_empty() {
        super::seat_sources::validate_turns_keys(args.run, &args.turns)?;
        if span_sources(&args.turns, pending.mark.from, pending.mark.through)? != pending.sources {
            return Err(Refusal::new(
                words::STALE_REQUEST,
                "the log's turns are not those the mark was made on",
            ));
        }
    }
    let span = pending.mark.from..=pending.mark.through;
    let mut outputs = Vec::with_capacity(args.outputs.len().min(MAX_LEDGER_ENTRIES));
    for turn in args.outputs {
        if !span.contains(&turn.turn)
            || outputs
                .iter()
                .any(|output: &FoldedOutput| output.step == turn.turn)
        {
            return Err(Refusal::new(
                words::OVERLAP,
                format!(
                    "t{} is not a turn of {} once",
                    turn.turn,
                    fold_handle(args.fold)
                ),
            ));
        }
        outputs.push(FoldedOutput {
            step: turn.turn,
            handles: turn.handles,
            ids: turn.ids,
            said: Vec::new(),
        });
    }
    let record = FoldRecord::of_kind(&pending.mark, kind, outputs);
    let key = new_key(kinds::STUB, args.run, call.cx.act);
    let stub = StubRow {
        run: args.run,
        record,
        unfolds: Vec::new(),
        sources: pending.sources.clone(),
        epoch: None,
        ask: None,
    };
    let batch = call
        .core
        .memory()
        .delete_own_kind(call.view, &call.writer(), mark_key)?
        .and(put_row(
            call,
            args.run,
            call.cx.place,
            key.clone(),
            &kinds::STUB,
            &stub,
            &pending.sources,
        )?)
        .and(advance_handle_high_water(
            call,
            args.run,
            rows.ledger().last.max(args.fold),
        )?);
    answer(
        &StubPut {
            fold: args.fold,
            key,
        },
        batch,
    )
}

/// `fold.unfold`: records that the fold's raw turns are appended after this step. The stub stays where the model saw
/// it; no row of the log changes.
pub(crate) fn unfold(call: &Call<'_>, args: UnfoldArgs) -> Result<Answer, Refusal> {
    let rows = run_rows(call, args.run);
    let mut ledger = rows.ledger();
    let (from, through) = ledger.unfold(args.fold, args.step).map_err(refused)?;
    let (key, row) = rows
        .stub(args.fold)
        .expect("a fold the ledger knows has its row");
    let at = args.step.saturating_add(1);
    let mut row = row.clone();
    if !row.unfolds.contains(&at) {
        row.unfolds.push(at);
    }
    let sources = row.sources.clone();
    let place = call
        .view
        .get(key)
        .map_or(call.cx.place, |stored| stored.place);
    let batch = put_row(
        call,
        args.run,
        place,
        key.clone(),
        &kinds::STUB,
        &row,
        &sources,
    )?;
    answer(
        &Unfolded {
            fold: args.fold,
            from,
            through,
            at,
        },
        batch,
    )
}

fn line_of_mark(row: &PendingRow) -> FoldLine {
    FoldLine {
        fold: row.mark.fold,
        from: row.mark.from,
        through: row.mark.through,
        kind: row.mark.kind,
        pending: true,
        stub: None,
        epoch: None,
        unfolded: false,
    }
}

/// The epoch a stub belongs to, by key and by its row's version as the call's view gives it; none if not shown.
pub(crate) fn epoch_as_read(call: &Call<'_>, epoch: &StubEpoch) -> Option<EpochRef> {
    call.view
        .get(&epoch.key)
        .filter(|stored| stored.place.is_inside(&call.cx.place) && stored.kind == kinds::EPOCH)
        .map(|stored| EpochRef {
            key: epoch.key.clone(),
            version: stored.version(),
            number: epoch.number,
            from: epoch.from,
            through: epoch.through,
        })
}

fn line_of_stub(call: &Call<'_>, key: &RowKey, row: &StubRow) -> FoldLine {
    let record = &row.record;
    let epoch = row
        .epoch
        .as_ref()
        .and_then(|epoch| epoch_as_read(call, epoch));
    FoldLine {
        fold: record.fold,
        from: record.from,
        through: record.through,
        kind: record.kind,
        pending: false,
        stub: Some(key.clone()),
        epoch,
        unfolded: !row.unfolds.is_empty(),
    }
}

/// `fold.list`: the run's folds and pending marks the caller is shown, in handle order.
pub(crate) fn list(call: &Call<'_>, args: ListArgs) -> Result<Answer, Refusal> {
    let rows = run_rows(call, args.run);
    let mut folds: Vec<FoldLine> = rows
        .marks
        .iter()
        .map(|(_, row)| line_of_mark(row))
        .chain(
            rows.stubs
                .iter()
                .map(|(key, row)| line_of_stub(call, key, row)),
        )
        .collect();
    folds.sort_by_key(|line| line.fold);
    answer(&FoldList { folds }, Batch::new())
}

/// `fold.describe`: one fold or mark whole, with the rows it stands for.
pub(crate) fn describe(call: &Call<'_>, args: FoldRef) -> Result<Answer, Refusal> {
    let rows = run_rows(call, args.run);
    let description = if let Some((key, row)) = rows.stub(args.fold) {
        let record = &row.record;
        let mut record = record.clone();
        if let Some(epoch) = &row.epoch {
            record.summary = Id::from_stored(&epoch.key.key).and_then(|id| {
                call.core
                    .memory()
                    .read_document(call.view, core_pack_api::rows::memory::EntityId(id))
            });
        }
        let text = record
            .summary
            .as_ref()
            .map(|_| record.stub())
            .or_else(|| record.kind.map(|_| record.stub()));
        FoldDescription {
            line: line_of_stub(call, key, row),
            note: record.note,
            text,
            handles: record.handles,
            ids: record.ids,
            sources: row.sources.clone(),
        }
    } else if let Some((_, row)) = rows.mark(args.fold) {
        FoldDescription {
            line: line_of_mark(row),
            note: row.mark.note.clone(),
            text: None,
            handles: Vec::new(),
            ids: Vec::new(),
            sources: row.sources.clone(),
        }
    } else {
        return Err(refused(FoldRefusal::NoSuchFold { fold: args.fold }));
    };
    answer(&description, Batch::new())
}
