//! `fold.surf`: a page of a run's own history, its closed steps and its folds in the order they stand, from any place in
//! it and past every fold.
//!
//! It is read through the view the Gate narrowed for whoever calls today, as `fold.window` is: a run of another fork is
//! open as far as its rows are, and a row that is not shown is left out with no word and no count of it. A run with
//! nothing to show and a run that never was read the same. It writes nothing, so the prefix of no request changes: what
//! it answers is appended where the call stands.

use super::ledger_rows::run_stubs_with_meta;
use super::seat_sources::{StepHalf, parse_step_key, read_closed_step};
use super::window::output_handle;
use super::{Call, output};
use crate::fold_ledger::fold_handle;
use crate::forms::{SurfArgs, SurfAt, SurfFold, SurfItem, SurfPage, SurfStep, SurfWay};
use crate::loop_step;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;

const PAGE: u32 = 20;
const PAGE_MAX: u32 = 100;
/// The most bytes of a step's first line, and of a fold's stub: a page points at the history and is not the history.
const LINE_BYTES: usize = 240;
const STUB_BYTES: usize = 1_000;

/// A fold stands right before the first step it folds.
fn order(at: &SurfAt) -> (u64, bool, u64) {
    (at.step, at.fold.is_none(), at.fold.unwrap_or(0))
}

fn cut(text: &str, most: usize) -> String {
    text[..text.floor_char_boundary(most)].to_owned()
}

pub(super) fn surf(call: &Call<'_>, args: SurfArgs) -> Result<Answer, Refusal> {
    let run = args.run;
    let folds: Vec<_> = run_stubs_with_meta(call, run)
        .into_iter()
        .map(|(key, meta, row)| {
            let steps: Vec<u64> = row
                .sources
                .iter()
                .filter_map(|key| step_of(run, key))
                .collect();
            let at = SurfAt {
                step: steps.iter().min().copied().unwrap_or(0),
                fold: Some(row.record.fold),
            };
            (at, steps, key, meta, row)
        })
        .collect();
    let mut places: Vec<SurfAt> = folds.iter().map(|(at, ..)| *at).collect();
    let steps = [run.to_stored().as_slice(), b"/step/"].concat();
    for (key, _) in call.view.scan(&loop_step::STEP, &steps) {
        let key = RowKey::new(loop_step::STEP, key);
        places.extend(step_of(run, &key).map(|step| SurfAt { step, fold: None }));
    }
    places.sort_by_key(order);
    if let Some(from) = &args.cursor {
        places.retain(|at| match args.way {
            SurfWay::Back => order(at) < order(from),
            SurfWay::On => order(at) > order(from),
        });
    }
    if args.way == SurfWay::Back {
        places.reverse();
    }

    let size = args.size.unwrap_or(PAGE).clamp(1, PAGE_MAX) as usize;
    let mut items = Vec::new();
    let mut next = None;
    for at in places {
        let item = match at.fold {
            None => step_line(call, run, at.step, |step| {
                let folded = folds.iter().filter(|(_, steps, ..)| steps.contains(&step));
                folded.map(|(.., row)| row.record.fold).collect()
            }),
            Some(fold) => {
                let found = folds.iter().find(|(at, ..)| at.fold == Some(fold));
                found.map(|(_, steps, key, meta, row)| {
                    let mut record = row.record.clone();
                    if let Some(epoch) = &row.epoch {
                        let id = Id::from_stored(&epoch.key.key);
                        record.summary = id.and_then(|id| {
                            call.core.memory().read_document(call.view, EntityId(id))
                        });
                    }
                    let stands = record.summary.is_some() || record.kind.is_some();
                    SurfItem::Fold(SurfFold {
                        fold,
                        handle: fold_handle(fold),
                        key: key.clone(),
                        version: meta.version,
                        steps: steps.clone(),
                        kind: record.kind,
                        text: stands.then(|| cut(&record.stub(), STUB_BYTES)),
                    })
                })
            }
        };
        let Some(item) = item else { continue };
        // One more that is shown stands past a full page: only then is there a place to read on from.
        if items.len() == size {
            next = items.last().map(SurfItem::at);
            break;
        }
        items.push(item);
    }
    Ok(Answer {
        output: output(&SurfPage { run, items, next }),
        ..Answer::default()
    })
}

fn step_of(run: Id, key: &RowKey) -> Option<u64> {
    parse_step_key(key)
        .filter(|(of, _, half)| *of == run && *half == StepHalf::Closed)
        .map(|(_, step, _)| step)
}

fn step_line(
    call: &Call<'_>,
    run: Id,
    step: u64,
    folds: impl Fn(u64) -> Vec<u64>,
) -> Option<SurfItem> {
    let key = [
        run.to_stored().as_slice(),
        b"/step/",
        &step.to_be_bytes(),
        b"/1",
    ]
    .concat();
    let shown = read_closed_step(call, run, &RowKey::new(loop_step::STEP, key))?;
    if shown.band == level::SEALED {
        return None;
    }
    let console = &shown.projection.console;
    let reply = shown.projection.reply;
    let said = reply.as_ref().and_then(|reply| {
        let said = [&reply.speech, &reply.program].into_iter().flatten();
        let mut lines = said.flat_map(|text| text.lines());
        lines.find(|line| !line.trim().is_empty())
    });
    Some(SurfItem::Step(SurfStep {
        step,
        key: shown.key,
        version: shown.version,
        line: said.map(|line| cut(line.trim(), LINE_BYTES)),
        model: reply.as_ref().map(|reply| reply.model.clone()),
        console: (!console.is_empty()).then(|| (output_handle(step), console.len() as u64)),
        end: shown.projection.end,
        folds: folds(step),
    }))
}
